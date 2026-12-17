//! ノンストップミックスのセット（`MixPlan`）。
//!
//! 手書き・編集画面・おまかせ生成のどれも同じ形を使う。曲ごとの時刻は、その曲の
//! 譜面内の時刻（ms）で持ち、セット全体の時刻は [`MixPlan::layout`] が決める。

use bmz_core::lane::KeyMode;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::issue::{Issue, IssueKind};

pub const FORMAT_VERSION: u32 = 1;
/// 最初の曲が頭から始まらないときの、開始前の助走（ms）。
pub const LEAD_IN_MS: i64 = 2000;
pub const MAX_TRACKS: usize = 64;
pub const MAX_OVERLAP_MS: i64 = 60_000;
pub const DEFAULT_BLEND_MS: i64 = 8000;
pub const DEFAULT_FADE_MS: i64 = 3000;
/// カット・止めてフェードインで、鳴っている音に掛ける短い減衰（ぶつ切れ防止）。
pub const CUT_RELEASE_MS: i64 = 80;
pub const GAIN_DB_MIN: f64 = -48.0;
pub const GAIN_DB_MAX: f64 = 24.0;
pub const TOTAL_SCALE_MAX: f64 = 10.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MixPlan {
    #[serde(default = "current_format_version")]
    pub format_version: u32,
    /// 保存名（ファイル名）にもなる。ASCII の英数字と `_` `-` のみ。
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub key_mode: KeyMode,
    #[serde(default)]
    pub judge: JudgeRule,
    /// セット全体のノーツ数から決めた既定 TOTAL に掛ける倍率。
    #[serde(default = "one")]
    pub total_scale: f64,
    /// BGA・レイヤー・背景画像を読み込まずに遊ぶ。記録は同じセットとして残る。
    #[serde(default)]
    pub no_bga: bool,
    /// `"manual"` または最初の案を作った生成器の名前。
    #[serde(default = "manual_origin")]
    pub origin: String,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
    pub tracks: Vec<MixTrack>,
    /// `transitions[i]` は曲 `i` と `i + 1` をつなぐ。空なら全て既定値。
    #[serde(default)]
    pub transitions: Vec<MixTransition>,
    /// BMS-IR で公開した版・取り込んだ版との結び付き。遊ぶ内容（識別）には含めない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ir: Option<IrLink>,
}

/// BMS-IR のセットとの結び付き（公開した・取り込んだ版）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IrLink {
    /// BMS-IR 側のセット ID。
    pub id: String,
    /// 公開した・取り込んだ版。
    pub revision: u32,
    /// その版の遊ぶ内容の識別（64桁の16進。`IrRecipe::identity`）。編集で内容が変わると
    /// 今の内容の識別と食い違い、スコアは送らない。
    pub identity: String,
    /// 自分が公開したセット（「新しい版を公開」「公開をやめる」ができる）。
    #[serde(default)]
    pub own: bool,
}

fn current_format_version() -> u32 {
    FORMAT_VERSION
}

fn one() -> f64 {
    1.0
}

fn manual_origin() -> String {
    "manual".to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JudgeRule {
    VeryEasy,
    Easy,
    #[default]
    Normal,
    Hard,
    VeryHard,
    /// 各曲の判定ランクの平均。
    Average,
    /// 各曲のうち最もきびしい判定ランク。
    Strictest,
}

impl JudgeRule {
    /// BMS `#RANK` の値（0 = VERY HARD … 4 = VERY EASY）。`Average` / `Strictest` は `None`。
    pub const fn fixed_rank(self) -> Option<i32> {
        match self {
            Self::VeryEasy => Some(4),
            Self::Easy => Some(3),
            Self::Normal => Some(2),
            Self::Hard => Some(1),
            Self::VeryHard => Some(0),
            Self::Average | Self::Strictest => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MixTrack {
    /// 譜面の識別。ほかの人のライブラリと突き合わせるのに使う。
    pub sha256: String,
    #[serde(default)]
    pub md5: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub genre: String,
    /// 追加したときの表示 BPM（編集画面用）。
    #[serde(default)]
    pub bpm: f64,
    /// 追加したときのレベル表記（編集画面用）。
    #[serde(default)]
    pub level: i32,
    /// 使う区間の開始（譜面内の時刻 ms）。
    #[serde(default)]
    pub in_ms: i64,
    /// 使う区間の終了（譜面内の時刻 ms）。`null` は譜面の最後まで。
    #[serde(default)]
    pub out_ms: Option<i64>,
    /// 曲ごとの音量補正（dB）。
    #[serde(default)]
    pub gain_db: f64,
    /// 固定した `#RANDOM` の分岐。`null` は譜面の既定の引き方。
    #[serde(default)]
    pub random: Option<Vec<i32>>,
    /// 譜面ファイルの場所（この PC だけの手がかり。共有時は書き出さない）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// おまかせ生成が、この曲をこの位置に保つ。
    #[serde(default)]
    pub lock_song: bool,
    /// おまかせ生成が、使う区間を変えない。
    #[serde(default)]
    pub lock_range: bool,
}

impl MixTrack {
    pub fn new(sha256: impl Into<String>) -> Self {
        Self {
            sha256: sha256.into(),
            md5: String::new(),
            title: String::new(),
            subtitle: String::new(),
            artist: String::new(),
            genre: String::new(),
            bpm: 0.0,
            level: 0,
            in_ms: 0,
            out_ms: None,
            gain_db: 0.0,
            random: None,
            path: None,
            lock_song: false,
            lock_range: false,
        }
    }

    /// 区間の終了。`out_ms` が `null` のときは `chart_end_ms`。開始より前にはならない。
    pub fn resolved_out_ms(&self, chart_end_ms: i64) -> i64 {
        let end = self.out_ms.unwrap_or(chart_end_ms);
        end.max(self.in_ms.max(0))
    }

    pub fn display_title(&self) -> String {
        let full = if self.subtitle.trim().is_empty() {
            self.title.clone()
        } else {
            format!("{} {}", self.title, self.subtitle)
        };
        if full.trim().is_empty() { self.sha256.chars().take(12).collect() } else { full }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionType {
    /// 2曲を重ねて音量を入れ替える。重なりの中の「譜面交代位置」で譜面が替わる。
    #[default]
    Blend,
    /// 前の曲を止めて次の曲をすぐ始める（短い減衰つき）。
    Cut,
    /// 前の曲をフェードアウトしてから次の曲。
    FadeOut,
    /// 前の曲を止めて、次の曲を下から上げる。
    FadeIn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Curve {
    Linear,
    #[default]
    EqualPower,
    /// 前の曲を終盤まで大きく保つ。
    Late,
    /// 次の曲を早めに上げる。
    Early,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MixTransition {
    #[serde(default, rename = "type")]
    pub kind: TransitionType,
    #[serde(default)]
    pub curve: Curve,
    /// 混ぜる: 2曲が重なる長さ。フェード: 減衰・上昇の長さ。カット: 使わない。
    #[serde(default = "default_blend_ms")]
    pub overlap_ms: i64,
    /// 混ぜる: 次の曲の頭から数えた、譜面が替わる位置（重なりの中）。
    #[serde(default = "default_handoff_ms")]
    pub handoff_ms: i64,
    /// カット・フェードアウト・止めてフェードイン: 曲の間に入れる無音（ms）。
    #[serde(default)]
    pub gap_ms: i64,
    /// おまかせ生成が、このつなぎを変えない。
    #[serde(default)]
    pub locked: bool,
}

fn default_blend_ms() -> i64 {
    DEFAULT_BLEND_MS
}

fn default_handoff_ms() -> i64 {
    DEFAULT_BLEND_MS / 2
}

impl Default for MixTransition {
    fn default() -> Self {
        Self {
            kind: TransitionType::Blend,
            curve: Curve::EqualPower,
            overlap_ms: DEFAULT_BLEND_MS,
            handoff_ms: DEFAULT_BLEND_MS / 2,
            gap_ms: 0,
            locked: false,
        }
    }
}

fn clamp_overlap(value: i64) -> i64 {
    value.clamp(0, MAX_OVERLAP_MS)
}

impl MixTransition {
    /// 次の曲を前の曲の上へ引き戻す長さ。負は曲の間の無音。
    pub fn placement_overlap_ms(&self) -> i64 {
        match self.kind {
            TransitionType::Blend => clamp_overlap(self.overlap_ms),
            _ => -self.gap_ms.clamp(0, MAX_OVERLAP_MS),
        }
    }

    /// 前の曲の減衰の長さ。
    pub fn outgoing_fade_ms(&self) -> i64 {
        match self.kind {
            TransitionType::Blend | TransitionType::FadeOut => clamp_overlap(self.overlap_ms),
            TransitionType::Cut | TransitionType::FadeIn => CUT_RELEASE_MS,
        }
    }

    /// 次の曲が自分の頭から上がっていく長さ。
    pub fn incoming_fade_ms(&self) -> i64 {
        match self.kind {
            TransitionType::Blend | TransitionType::FadeIn => clamp_overlap(self.overlap_ms),
            TransitionType::Cut | TransitionType::FadeOut => 0,
        }
    }

    /// 譜面交代位置（次の曲の頭から。重なりの中に収める）。混ぜる以外は 0。
    pub fn effective_handoff_ms(&self) -> i64 {
        if self.kind != TransitionType::Blend {
            return 0;
        }
        self.handoff_ms.clamp(0, clamp_overlap(self.overlap_ms))
    }

    /// 次の曲の音量（`x` は 0..=1 の進み具合）。前の曲は [`Self::outgoing`]。
    pub fn incoming(&self, x: f64) -> f64 {
        let t = x.clamp(0.0, 1.0);
        match self.curve {
            Curve::Linear => t,
            Curve::EqualPower => (t * std::f64::consts::FRAC_PI_2).sin(),
            Curve::Late => t * t,
            Curve::Early => t.sqrt(),
        }
    }

    pub fn outgoing(&self, x: f64) -> f64 {
        let t = x.clamp(0.0, 1.0);
        match self.curve {
            Curve::Linear => 1.0 - t,
            Curve::EqualPower => (t * std::f64::consts::FRAC_PI_2).cos(),
            Curve::Late => (1.0 - t).sqrt(),
            Curve::Early => (1.0 - t) * (1.0 - t),
        }
    }
}

/// セット全体の時間軸（ms）での曲の置き場所。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// 曲の使う部分が始まる時刻。
    pub start: Vec<i64>,
    /// 曲の使う部分が終わる時刻。
    pub end: Vec<i64>,
    /// `セット時刻 = 譜面時刻 + offset`。
    pub offset: Vec<i64>,
    /// 譜面が曲 `i` から `i + 1` に替わる時刻。
    pub handoff: Vec<i64>,
}

impl Layout {
    pub fn total_ms(&self) -> i64 {
        self.end.iter().copied().max().unwrap_or(0)
    }

    /// 曲 `track` が鍵盤を持ち始める時刻。
    pub fn playable_from(&self, track: usize) -> i64 {
        if track == 0 { i64::MIN } else { self.handoff[track - 1] }
    }

    /// 曲 `track` が鍵盤を渡す時刻（この時刻は含まない）。
    pub fn playable_until(&self, track: usize) -> i64 {
        self.handoff.get(track).copied().unwrap_or(i64::MAX)
    }

    /// セット時刻 `set_ms` に鍵盤を持つ曲。
    pub fn owner_at(&self, set_ms: i64) -> usize {
        self.handoff.iter().position(|&h| set_ms < h).unwrap_or(self.handoff.len())
    }
}

impl MixPlan {
    pub fn new(id: impl Into<String>, key_mode: KeyMode) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            id: id.into(),
            name: String::new(),
            description: String::new(),
            author: String::new(),
            key_mode,
            judge: JudgeRule::default(),
            total_scale: 1.0,
            no_bga: false,
            origin: manual_origin(),
            created_at: 0,
            updated_at: 0,
            tracks: Vec::new(),
            transitions: Vec::new(),
            ir: None,
        }
    }

    /// つなぎを「曲数 - 1」に揃える。足りない分は既定値、余りは捨てる。
    pub fn normalize_transitions(&mut self) {
        let wanted = self.tracks.len().saturating_sub(1);
        self.transitions.truncate(wanted);
        while self.transitions.len() < wanted {
            self.transitions.push(MixTransition::default());
        }
    }

    /// 検査後の `transitions`（空なら既定値で補う）。
    pub fn effective_transitions(&self) -> Vec<MixTransition> {
        let wanted = self.tracks.len().saturating_sub(1);
        if self.transitions.len() == wanted {
            self.transitions.clone()
        } else {
            vec![MixTransition::default(); wanted]
        }
    }

    /// 各曲を時間軸に置く。`chart_ends_ms` は `out_ms` が `null` の曲の最後の時刻。
    pub fn layout(&self, chart_ends_ms: &[i64]) -> Layout {
        let n = self.tracks.len();
        let transitions = self.effective_transitions();
        let mut start = vec![0_i64; n];
        let mut end = vec![0_i64; n];
        let mut offset = vec![0_i64; n];
        let mut handoff = vec![0_i64; n.saturating_sub(1)];
        for i in 0..n {
            let track = &self.tracks[i];
            let input = track.in_ms.max(0);
            let output = track.resolved_out_ms(chart_ends_ms.get(i).copied().unwrap_or(input));
            let cursor = if i == 0 {
                if input > 0 { LEAD_IN_MS } else { input }
            } else {
                // つなぎは前の曲の頭より前へは戻れない
                let prev_len = end[i - 1] - start[i - 1];
                end[i - 1] - transitions[i - 1].placement_overlap_ms().min(prev_len.max(0))
            };
            start[i] = cursor;
            offset[i] = cursor - input;
            end[i] = cursor + (output - input).max(0);
            if i > 0 {
                let prev_len = end[i - 1] - start[i - 1];
                let overlap = transitions[i - 1].placement_overlap_ms().min(prev_len.max(0)).max(0);
                handoff[i - 1] = start[i] + overlap.min(transitions[i - 1].effective_handoff_ms());
            }
        }
        Layout { start, end, offset, handoff }
    }

    /// 形の検査（譜面を読まなくても分かる問題）。
    pub fn validate(&self) -> Vec<Issue> {
        let mut issues = Vec::new();
        if !is_valid_id(&self.id) {
            issues.push(Issue::error(IssueKind::InvalidSetId));
        }
        if self.tracks.is_empty() {
            issues.push(Issue::error(IssueKind::EmptySet));
        }
        if self.tracks.len() > MAX_TRACKS {
            issues.push(Issue::error(IssueKind::TooManyTracks {
                count: self.tracks.len(),
                max: MAX_TRACKS,
            }));
        }
        if !(self.total_scale.is_finite() && self.total_scale > 0.0)
            || self.total_scale > TOTAL_SCALE_MAX
        {
            issues.push(Issue::error(IssueKind::TotalScaleOutOfRange { scale: self.total_scale }));
        }
        for (i, track) in self.tracks.iter().enumerate() {
            if !is_hex(&track.sha256, 64) {
                issues.push(Issue::error(IssueKind::InvalidSha256).at_track(i));
            }
            if !track.md5.is_empty() && !is_hex(&track.md5, 32) {
                issues.push(Issue::error(IssueKind::InvalidMd5).at_track(i));
            }
            if track.in_ms < 0 {
                issues.push(
                    Issue::error(IssueKind::NegativeRangeStart { in_ms: track.in_ms }).at_track(i),
                );
            }
            if let Some(out) = track.out_ms
                && out <= track.in_ms
            {
                issues.push(
                    Issue::error(IssueKind::EmptyRange { in_ms: track.in_ms, out_ms: out })
                        .at_track(i),
                );
            }
            if !(track.gain_db.is_finite() && (GAIN_DB_MIN..=GAIN_DB_MAX).contains(&track.gain_db))
            {
                issues.push(
                    Issue::error(IssueKind::GainOutOfRange { gain_db: track.gain_db }).at_track(i),
                );
            }
            if track.random.as_ref().is_some_and(|r| r.iter().any(|v| *v < 0)) {
                issues.push(Issue::error(IssueKind::InvalidRandomBranch).at_track(i));
            }
        }
        let expected = self.tracks.len().saturating_sub(1);
        if !self.transitions.is_empty() && self.transitions.len() != expected {
            issues.push(Issue::error(IssueKind::TransitionCountMismatch {
                expected,
                actual: self.transitions.len(),
            }));
        }
        if self.transitions.len() == expected {
            for (j, t) in self.transitions.iter().enumerate() {
                if !(0..=MAX_OVERLAP_MS).contains(&t.overlap_ms) {
                    issues.push(
                        Issue::error(IssueKind::OverlapOutOfRange {
                            overlap_ms: t.overlap_ms,
                            max_ms: MAX_OVERLAP_MS,
                        })
                        .at_join(j),
                    );
                }
                if !(0..=MAX_OVERLAP_MS).contains(&t.gap_ms) {
                    issues.push(
                        Issue::error(IssueKind::GapOutOfRange {
                            gap_ms: t.gap_ms,
                            max_ms: MAX_OVERLAP_MS,
                        })
                        .at_join(j),
                    );
                }
                if t.kind == TransitionType::Blend && !(0..=t.overlap_ms).contains(&t.handoff_ms) {
                    issues.push(
                        Issue::error(IssueKind::HandoffOutsideOverlap {
                            handoff_ms: t.handoff_ms,
                            overlap_ms: t.overlap_ms,
                        })
                        .at_join(j),
                    );
                }
            }
        }
        issues
    }

    /// 遊ぶ内容が同じなら同じになる識別（64桁の16進）。記録はこの単位で分ける。
    ///
    /// 名前・説明・作者・日時・BGA の有無・編集用のロックは含めない。
    pub fn identity_hash(&self) -> String {
        hex(&self.identity_digest())
    }

    /// 識別のもとになる正規化済みの文章。
    pub(crate) fn identity_text(&self) -> String {
        let transitions = self.effective_transitions();
        let mut text = String::new();
        text.push_str(&format!(
            "bmz-nonstop-mix/{}\nkey_mode={:?}\njudge={:?}\ntotal_scale={}\n",
            FORMAT_VERSION, self.key_mode, self.judge, self.total_scale
        ));
        for track in &self.tracks {
            text.push_str(&format!(
                "track {} in={} out={:?} gain_db={} random={:?}\n",
                track.sha256.to_ascii_lowercase(),
                track.in_ms,
                track.out_ms,
                track.gain_db,
                track.random
            ));
        }
        for t in &transitions {
            text.push_str(&format!(
                "join {:?} {:?} overlap={} handoff={} gap={}\n",
                t.kind, t.curve, t.overlap_ms, t.handoff_ms, t.gap_ms
            ));
        }
        text
    }

    pub(crate) fn identity_digest(&self) -> [u8; 32] {
        Sha256::digest(self.identity_text().as_bytes()).into()
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn sha(n: u8) -> String {
        format!("{n:02x}").repeat(32)
    }

    fn plan(tracks: usize) -> MixPlan {
        let mut plan = MixPlan::new("set-1", KeyMode::K7);
        for i in 0..tracks {
            let mut t = MixTrack::new(sha(i as u8 + 1));
            t.out_ms = Some(30_000);
            plan.tracks.push(t);
        }
        plan.normalize_transitions();
        plan
    }

    #[test]
    fn first_song_from_the_start_has_no_lead_in() {
        let layout = plan(1).layout(&[30_000]);
        assert_eq!(layout.start, vec![0]);
        assert_eq!(layout.offset, vec![0]);
        assert_eq!(layout.end, vec![30_000]);
    }

    #[test]
    fn first_song_from_the_middle_gets_a_lead_in() {
        let mut p = plan(1);
        p.tracks[0].in_ms = 10_000;
        p.tracks[0].out_ms = Some(20_000);
        let layout = p.layout(&[40_000]);
        assert_eq!(layout.start, vec![LEAD_IN_MS]);
        assert_eq!(layout.offset, vec![LEAD_IN_MS - 10_000]);
        assert_eq!(layout.end, vec![LEAD_IN_MS + 10_000]);
    }

    #[test]
    fn blend_overlaps_songs_and_hands_off_inside_the_overlap() {
        let p = plan(2);
        let layout = p.layout(&[30_000, 30_000]);
        // 8 秒重ねる: 次の曲は 22 秒から。譜面交代は次の曲の頭から 4 秒後。
        assert_eq!(layout.start, vec![0, 22_000]);
        assert_eq!(layout.end, vec![30_000, 52_000]);
        assert_eq!(layout.handoff, vec![26_000]);
        assert_eq!(layout.owner_at(25_999), 0);
        assert_eq!(layout.owner_at(26_000), 1);
        assert_eq!(layout.playable_from(1), 26_000);
        assert_eq!(layout.playable_until(0), 26_000);
        assert_eq!(layout.playable_until(1), i64::MAX);
    }

    #[test]
    fn cut_and_fades_hand_off_at_the_next_start_with_optional_gap() {
        for kind in [TransitionType::Cut, TransitionType::FadeOut, TransitionType::FadeIn] {
            let mut p = plan(2);
            p.transitions[0].kind = kind;
            p.transitions[0].gap_ms = 500;
            let layout = p.layout(&[30_000, 30_000]);
            assert_eq!(layout.start[1], 30_500, "{kind:?}");
            assert_eq!(layout.handoff[0], 30_500, "{kind:?}");
        }
    }

    #[test]
    fn overlap_cannot_reach_back_before_the_previous_song() {
        let mut p = plan(2);
        p.tracks[0].out_ms = Some(3_000);
        p.transitions[0].overlap_ms = 8_000;
        let layout = p.layout(&[3_000, 30_000]);
        assert_eq!(layout.start[1], 0);
    }

    #[test]
    fn open_end_uses_the_chart_end() {
        let mut p = plan(1);
        p.tracks[0].out_ms = None;
        assert_eq!(p.layout(&[12_345]).end, vec![12_345]);
    }

    #[test]
    fn curves_cross_over_symmetrically() {
        let t = MixTransition::default();
        assert!((t.incoming(0.0)).abs() < 1e-9);
        assert!((t.incoming(1.0) - 1.0).abs() < 1e-9);
        assert!((t.outgoing(0.0) - 1.0).abs() < 1e-9);
        assert!(t.outgoing(1.0).abs() < 1e-9);
        // 等パワー: 途中でも二乗和が 1
        let x = 0.3;
        assert!((t.incoming(x).powi(2) + t.outgoing(x).powi(2) - 1.0).abs() < 1e-9);
        for curve in [Curve::Linear, Curve::Late, Curve::Early] {
            let t = MixTransition { curve, ..MixTransition::default() };
            assert!(t.incoming(0.0).abs() < 1e-9 && (t.incoming(1.0) - 1.0).abs() < 1e-9);
            assert!((t.outgoing(0.0) - 1.0).abs() < 1e-9 && t.outgoing(1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn validate_reports_each_shape_problem() {
        let mut p = plan(2);
        assert!(p.validate().is_empty());

        p.id = "../evil".into();
        p.total_scale = 0.0;
        p.tracks[0].sha256 = "zz".into();
        p.tracks[0].gain_db = 100.0;
        p.tracks[1].in_ms = 5_000;
        p.tracks[1].out_ms = Some(5_000);
        p.transitions[0].handoff_ms = 9_000;
        let kinds: Vec<_> = p.validate().into_iter().map(|i| i.kind).collect();
        assert!(kinds.contains(&IssueKind::InvalidSetId));
        assert!(kinds.contains(&IssueKind::InvalidSha256));
        assert!(kinds.iter().any(|k| matches!(k, IssueKind::TotalScaleOutOfRange { .. })));
        assert!(kinds.iter().any(|k| matches!(k, IssueKind::GainOutOfRange { .. })));
        assert!(kinds.iter().any(|k| matches!(k, IssueKind::EmptyRange { .. })));
        assert!(kinds.iter().any(|k| matches!(k, IssueKind::HandoffOutsideOverlap { .. })));
    }

    #[test]
    fn validate_rejects_empty_and_mismatched_transitions() {
        let empty = MixPlan::new("a", KeyMode::K7);
        assert!(empty.validate().iter().any(|i| i.kind == IssueKind::EmptySet));

        let mut p = plan(3);
        p.transitions.pop();
        assert!(
            p.validate()
                .iter()
                .any(|i| matches!(i.kind, IssueKind::TransitionCountMismatch { .. }))
        );
        p.transitions.clear();
        assert!(p.validate().is_empty(), "empty transitions mean defaults");
        assert_eq!(p.effective_transitions().len(), 2);
    }

    #[test]
    fn identity_ignores_labels_but_not_playable_content() {
        let a = plan(2);
        let mut b = a.clone();
        b.name = "other".into();
        b.author = "someone".into();
        b.no_bga = true;
        b.updated_at = 99;
        b.transitions[0].locked = true;
        b.tracks[0].title = "x".into();
        b.tracks[0].lock_song = true;
        assert_eq!(a.identity_hash(), b.identity_hash());

        let mut c = a.clone();
        c.transitions[0].overlap_ms = 4_000;
        assert_ne!(a.identity_hash(), c.identity_hash());
        let mut d = a.clone();
        d.tracks[1].in_ms = 1_000;
        assert_ne!(a.identity_hash(), d.identity_hash());
        let mut e = a.clone();
        e.judge = JudgeRule::Hard;
        assert_ne!(a.identity_hash(), e.identity_hash());
        // 空のつなぎは既定値と同じ扱い
        let mut f = a.clone();
        f.transitions.clear();
        assert_eq!(a.identity_hash(), f.identity_hash());
    }
}
