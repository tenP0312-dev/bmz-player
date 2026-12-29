//! おまかせ生成。曲選び・曲順・使う区間・つなぎを、譜面の情報から決める（AIモデルは使わない）。
//!
//! - `pick`: 候補の絞り込み（ジャンル・レベル。足りないときは段階的に広げる）と、曲順（難しさの流れ・
//!   ジャンルの近さ・テンポの近さ・直近の案と保存済みセットを避ける・ゆらぎ）
//! - `join`: 使う区間（曲の使い方）とつなぎ（テンポが近ければ混ぜる、離れていればフェード・カット）
//!
//! 画面もファイルも持たない。ライブラリから集めた候補（[`PoolSong`]）と、譜面を読む [`ChartProvider`] を
//! 渡すと、新しいセット（[`Generated`]）を返す。結果を使うかどうかは呼び出し側が決める。
//! 同じ `seed` なら同じ案になる。

mod join;
mod pick;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bmz_chart::model::PlayableChart;
use bmz_core::lane::KeyMode;

use crate::analysis::TrackAnalysis;
use crate::difficulty::{LevelRange, from_play_level};
use crate::genre::GenreCondition;
use crate::issue::Issue;
use crate::plan::{Curve, MAX_TRACKS, MixPlan, MixTrack, MixTransition};
use crate::song::SongIdentity;

/// ライブラリから集めた、使える譜面。難易度の軸は呼び出し側が [`crate::difficulty::resolve`] で決めて渡す。
#[derive(Debug, Clone, PartialEq)]
pub struct PoolSong {
    pub sha256: String,
    pub md5: String,
    pub title: String,
    pub subtitle: String,
    pub artist: String,
    pub genre: String,
    pub path: Option<String>,
    /// 譜面のあるフォルダ（同じ曲の判定に使う。分からなければ空で、`path` から求める）。
    pub folder: String,
    pub key_mode: KeyMode,
    /// 主なテンポ。
    pub bpm: f64,
    /// 最初から最後のノーツまでの長さ（ms）。
    pub length_ms: i64,
    pub play_level: i32,
    /// 難易度の軸の位置。
    pub difficulty: f64,
}

impl PoolSong {
    pub fn to_track(&self) -> MixTrack {
        let mut track = MixTrack::new(self.sha256.to_ascii_lowercase());
        track.md5 = self.md5.clone();
        track.title = self.title.clone();
        track.subtitle = self.subtitle.clone();
        track.artist = self.artist.clone();
        track.genre = self.genre.clone();
        track.bpm = self.bpm;
        track.level = self.play_level;
        track.path = self.path.clone();
        track
    }

    pub fn identity(&self) -> SongIdentity {
        if self.folder.is_empty() {
            SongIdentity::new(&self.title, &self.artist, self.path.as_deref())
        } else {
            // フォルダの下のファイルとして扱い、フォルダだけを比べる
            SongIdentity::new(&self.title, &self.artist, Some(&format!("{}/.", self.folder)))
        }
    }

    /// 曲の使い方に合わせた、使う長さの目安。
    pub fn used_length_ms(&self, usage: Usage) -> i64 {
        match usage.segment_ms() {
            Some(segment) => self.length_ms.min(segment),
            None => self.length_ms,
        }
        .max(MIN_USED_MS)
    }
}

/// 長さの目安の下限（ms）。長さが分からない曲でも、曲数の見積もりが暴れないようにする。
const MIN_USED_MS: i64 = 20_000;

/// 譜面を読む入口。読めない譜面は `None`。
pub trait ChartProvider {
    fn chart(&self, sha256: &str) -> Option<Arc<PlayableChart>>;
}

/// 何をおまかせにするか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// 曲・曲順・区間・つなぎ（固定したものは残す）。
    Everything,
    /// 今の曲のまま、曲順とつなぎ（と区間）。
    OrderAndJoins,
    /// 今の曲・曲順のまま、つなぎ（と区間）だけ。
    JoinsOnly,
    /// `from..=to`（0始まり）の曲だけ入れ替える。
    Range { from: usize, to: usize },
}

/// 難しさの流れ。範囲の下端から上端へ、曲の位置に応じて目標の難しさを決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Flow {
    /// 範囲の真ん中でそろえる。
    #[default]
    Flat,
    /// だんだん難しく。
    Rising,
    /// だんだん易しく。
    Falling,
    /// 真ん中で一番難しく（山）。
    Peak,
    /// 易しい → 難しい → 易しい → 難しい。
    Wave,
}

impl Flow {
    /// 位置 `p`（0..=1）の目標の難しさ。`lo`〜`hi` は軸の値。
    pub fn target(self, p: f64, lo: f64, hi: f64) -> f64 {
        let p = p.clamp(0.0, 1.0);
        let span = (hi - lo).max(0.0);
        let unit = match self {
            Self::Flat => 0.5,
            Self::Rising => p,
            Self::Falling => 1.0 - p,
            Self::Peak => 1.0 - (2.0 * p - 1.0).abs(),
            Self::Wave => 0.5 - 0.5 * (4.0 * std::f64::consts::PI * p).cos(),
        };
        lo + span * unit
    }
}

/// 曲の使い方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Usage {
    /// 各曲を最初から最後まで。
    #[default]
    Full,
    /// 各曲の約2分半。
    Long,
    /// 各曲の約1分15秒。
    Short,
}

impl Usage {
    pub const fn segment_ms(self) -> Option<i64> {
        match self {
            Self::Full => None,
            Self::Long => Some(150_000),
            Self::Short => Some(75_000),
        }
    }
}

/// 「同じジャンルだけ」か「近いジャンルも」か。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GenreStrictness {
    #[default]
    SameOnly,
    NearToo,
}

/// つなぎの決め方。
#[derive(Debug, Clone, PartialEq)]
pub struct JoinSettings {
    pub usage: Usage,
    /// 混ぜる長さ（小節。2〜）。
    pub blend_bars: u32,
    /// 混ぜてよいテンポの差（割合）。
    pub blend_tolerance: f64,
    /// フェードでつなげるテンポの差（割合）。これを超えるとカット。
    pub fade_tolerance: f64,
    pub allow_blend: bool,
    pub allow_fade: bool,
    pub allow_cut: bool,
    pub curve: Curve,
    /// 混ぜるとき、譜面が替わる位置（重なりの何割か。0..=1）。
    pub handoff_position: f64,
}

impl Default for JoinSettings {
    fn default() -> Self {
        Self {
            usage: Usage::Full,
            blend_bars: 8,
            blend_tolerance: 0.03,
            fade_tolerance: 0.15,
            allow_blend: true,
            allow_fade: true,
            allow_cut: true,
            curve: Curve::EqualPower,
            handoff_position: 0.5,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Request {
    pub scope: Scope,
    /// 鍵盤モード。セットに曲があるときはセットのものを使う。
    pub key_mode: KeyMode,
    /// 目標の長さ（ms）。
    pub target_ms: i64,
    pub genre: GenreCondition,
    pub genre_strictness: GenreStrictness,
    pub level: Option<LevelRange>,
    pub flow: Flow,
    pub join: JoinSettings,
    /// 最初の曲にする基準曲。
    pub reference: Option<PoolSong>,
    /// 0（ほぼ毎回同じ）〜 1（かなり変わる）。
    pub variety: f64,
    pub seed: u64,
    /// 直近に作った案の譜面（sha256）。少し選ばれにくくする。
    pub recent: Vec<String>,
    /// 保存済みセットの譜面（sha256）。少し選ばれにくくする。
    pub saved: Vec<String>,
}

impl Request {
    pub fn new(scope: Scope, key_mode: KeyMode, target_ms: i64, seed: u64) -> Self {
        Self {
            scope,
            key_mode,
            target_ms,
            genre: GenreCondition::default(),
            genre_strictness: GenreStrictness::SameOnly,
            level: None,
            flow: Flow::Flat,
            join: JoinSettings::default(),
            reference: None,
            variety: 0.5,
            seed,
            recent: Vec::new(),
            saved: Vec::new(),
        }
    }
}

/// 条件を満たせなかったこと・変えたこと（文言は画面側が作る）。
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    /// 同じジャンルだけでは足りず、近いジャンルまで広げた。
    GenreWidenedToNear,
    /// ジャンルの条件を外した。
    GenreIgnored,
    /// レベル範囲を `by` 段広げた。
    LevelWidened { by: i32 },
    /// 条件に合う曲が足りず、目標より短い。
    ShorterThanTarget { actual_ms: i64, target_ms: i64 },
    /// 条件に合う曲が無く、入れ替えられなかった曲（0始まり）。
    SlotKept { index: usize },
    /// 基準曲を使えなかった。
    ReferenceUnusable,
    /// 読み込めない・鍵盤モードが違うなどで外した曲。
    SongDropped { title: String },
    /// 固定した区間・つなぎのため、つなぎ目に問題が残っている。
    JoinNeedsAttention { join: usize },
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum GenerateError {
    #[error("no songs match the conditions")]
    NoSongs,
    #[error("the generation was cancelled")]
    Cancelled,
    #[error("the set is empty")]
    EmptySet,
    #[error("range {from}..={to} is outside the set")]
    BadRange { from: usize, to: usize },
    #[error("a fixed song could not be loaded: {0}")]
    FixedSongUnavailable(String),
}

#[derive(Debug, Clone)]
pub struct Generated {
    pub plan: MixPlan,
    /// 全部おまかせで、今のセットに曲があるとき `true`。別のセットとして作る（保存名は呼び出し側）。
    pub makes_new_set: bool,
    pub notices: Vec<Notice>,
    /// 合成の検査で残った問題（固定した区間・つなぎが原因のことが多い）。
    pub issues: Vec<Issue>,
    /// 曲ごとの難易度の軸（分からないときは NaN）。
    pub difficulties: Vec<f64>,
}

/// 生成する。`base` は今のセット（空でもよい）。`cancel` が立つと `Cancelled`。
pub fn generate(
    base: &MixPlan,
    request: &Request,
    pool: &[PoolSong],
    provider: &dyn ChartProvider,
    cancel: &AtomicBool,
) -> Result<Generated, GenerateError> {
    let check = || {
        if cancel.load(Ordering::Relaxed) { Err(GenerateError::Cancelled) } else { Ok(()) }
    };
    check()?;
    let mut notices = Vec::new();
    let picked = pick::choose(base, request, pool, &mut notices)?;
    check()?;

    let mut plan = base.clone();
    let makes_new_set = request.scope == Scope::Everything && !base.tracks.is_empty();
    if picked.tracks.is_empty() {
        return Err(GenerateError::NoSongs);
    }
    if base.tracks.is_empty() {
        plan.key_mode = request.key_mode;
    }
    let old_tracks = base.tracks.clone();
    let old_joins = base.effective_transitions();
    plan.tracks = picked.tracks;
    plan.transitions = Vec::new();
    plan.normalize_transitions();
    // 固定したつなぎは、両側の曲が同じ並びで残っているとき（と、範囲の外のつなぎ）だけ引き継ぐ
    carry_over_joins(&mut plan, &old_tracks, &old_joins, &picked.replaced);

    // 譜面を読む。読めない曲は外す（固定した曲・つなぎだけのおまかせは外せない）
    let mut charts: Vec<Arc<PlayableChart>> = Vec::new();
    let mut difficulties = picked.difficulties;
    let mut replaced = picked.replaced;
    let mut i = 0;
    while i < plan.tracks.len() {
        check()?;
        let track = &plan.tracks[i];
        let loaded = provider
            .chart(&track.sha256)
            .filter(|chart| chart.metadata.key_modes.source().raw() == plan.key_mode);
        match loaded {
            Some(chart) => {
                charts.push(chart);
                i += 1;
            }
            None => {
                if track.lock_song || request.scope == Scope::JoinsOnly {
                    return Err(GenerateError::FixedSongUnavailable(track.display_title()));
                }
                notices.push(Notice::SongDropped { title: track.display_title() });
                plan.tracks.remove(i);
                difficulties.remove(i);
                replaced.remove(i);
                if !plan.transitions.is_empty() {
                    let at = i.min(plan.transitions.len() - 1);
                    plan.transitions.remove(at);
                }
            }
        }
    }
    if plan.tracks.is_empty() {
        return Err(GenerateError::NoSongs);
    }
    plan.normalize_transitions();
    let analyses: Vec<TrackAnalysis> = charts.iter().map(|c| TrackAnalysis::of(c)).collect();

    let plan_range: Vec<bool> = (0..plan.tracks.len())
        .map(|i| match request.scope {
            Scope::Range { .. } => replaced[i],
            _ => true,
        })
        .collect();
    let plan_join: Vec<bool> = (0..plan.tracks.len().saturating_sub(1))
        .map(|j| match request.scope {
            Scope::Range { .. } => replaced[j] || replaced[j + 1],
            _ => true,
        })
        .collect();
    check()?;
    let bad_joins =
        join::plan(&mut plan, &charts, &analyses, &request.join, &plan_range, &plan_join);
    for join in bad_joins {
        notices.push(Notice::JoinNeedsAttention { join });
    }
    check()?;

    plan.origin = if base.tracks.is_empty() { "auto".to_string() } else { plan.origin.clone() };
    if makes_new_set {
        plan.origin = "auto".to_string();
    }
    plan.normalize_transitions();
    let owned: Vec<PlayableChart> = charts.iter().map(|c| (**c).clone()).collect();
    let issues = match crate::compile::compile(&plan, &owned) {
        Ok(_) => Vec::new(),
        Err(issues) => issues,
    };
    Ok(Generated { plan, makes_new_set, notices, issues, difficulties })
}

/// 固定したつなぎを、新しい並びへ引き継ぐ。
fn carry_over_joins(
    plan: &mut MixPlan,
    old_tracks: &[MixTrack],
    old_joins: &[MixTransition],
    replaced: &[bool],
) {
    for (j, old) in old_joins.iter().enumerate() {
        if !old.locked {
            // 範囲のおまかせで、入れ替えない曲どうしのつなぎは、固定していなくてもそのまま残す
            continue;
        }
        let (a, b) = (&old_tracks[j], &old_tracks[j + 1]);
        let at = plan.tracks.iter().position(|t| t.sha256 == a.sha256);
        if let Some(at) = at
            && at + 1 < plan.tracks.len()
            && plan.tracks[at + 1].sha256 == b.sha256
        {
            plan.transitions[at] = old.clone();
        }
    }
    // 範囲のおまかせ: 入れ替えない曲どうしの並びが変わらないつなぎは、固定の有無によらず残す
    if replaced.iter().any(|r| *r) && plan.tracks.len() == old_tracks.len() {
        for (j, old) in old_joins.iter().enumerate() {
            if !replaced[j] && !replaced[j + 1] {
                plan.transitions[j] = old.clone();
            }
        }
    }
}

/// 長さ（ms）が目標に十分届いているか（曲数の上限に当たったときは届かなくても止める）。
pub(crate) fn reached(total_ms: i64, target_ms: i64, count: usize) -> bool {
    total_ms >= target_ms || count >= MAX_TRACKS
}

/// 候補でない曲（セットにある曲）の難易度。分からなければ `#PLAYLEVEL` から。
pub(crate) fn difficulty_of_track(track: &MixTrack, pool: &[PoolSong]) -> f64 {
    pool.iter()
        .find(|p| p.sha256.eq_ignore_ascii_case(&track.sha256))
        .map(|p| p.difficulty)
        .unwrap_or_else(|| from_play_level(track.level))
}
