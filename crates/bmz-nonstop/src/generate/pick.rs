//! 曲選びと曲順。
//!
//! 候補を条件（鍵盤モード・ジャンル・レベル）で絞り、位置ごとに「目標の難しさに近く、前の曲に
//! ジャンル・テンポが近く、直近の案や保存済みセットに無い」曲を、ゆらぎをつけて選ぶ。
//! 条件に合う曲が足りないときは、ジャンル → レベルの順に段階的に広げ、広げたことを知らせる。
//! 絞り込みは選ぶ前に済ませるので、ゆらぎは条件を破らない。

use std::collections::HashSet;

use crate::difficulty::LevelRange;
use crate::genre::{Match, genre_cost};
use crate::plan::{MAX_TRACKS, MixTrack};
use crate::song::SongSet;

use super::{
    GenerateError, GenreStrictness, Notice, PoolSong, Request, Scope, difficulty_of_track, reached,
};

/// 上位から選ぶ数。
const TOP_K: usize = 8;
/// 直近の案・保存済みセットの曲に足す費用。
const RECENT_PENALTY: f64 = 0.8;
const SAVED_PENALTY: f64 = 0.35;

pub(super) struct Picked {
    pub tracks: Vec<MixTrack>,
    /// 新しく選んだ（入れ替えた）曲。
    pub replaced: Vec<bool>,
    pub difficulties: Vec<f64>,
}

/// 疑似乱数（splitmix64）。同じ `seed` なら同じ並びになる。
pub(super) struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 0 以上 1 未満。
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1_u64 << 53) as f64
    }
}

/// 前の曲（または次の曲）の、比べるための値。
struct Anchor<'a> {
    genre: &'a str,
    artist: &'a str,
    bpm: f64,
}

struct Penalties {
    recent: HashSet<String>,
    saved: HashSet<String>,
}

impl Penalties {
    fn new(request: &Request, pool: &[PoolSong]) -> Self {
        let keys = |shas: &[String]| -> HashSet<String> {
            let mut out = HashSet::new();
            for sha in shas {
                out.insert(format!("s:{}", sha.to_ascii_lowercase()));
                if let Some(song) = pool.iter().find(|p| p.sha256.eq_ignore_ascii_case(sha)) {
                    out.extend(song.identity().keys());
                }
            }
            out
        };
        Self { recent: keys(&request.recent), saved: keys(&request.saved) }
    }

    fn cost(&self, song: &PoolSong) -> f64 {
        if self.recent.is_empty() && self.saved.is_empty() {
            return 0.0;
        }
        let mut keys = song.identity().keys();
        keys.push(format!("s:{}", song.sha256.to_ascii_lowercase()));
        let mut cost = 0.0;
        if keys.iter().any(|k| self.recent.contains(k)) {
            cost += RECENT_PENALTY;
        }
        if keys.iter().any(|k| self.saved.contains(k)) {
            cost += SAVED_PENALTY;
        }
        cost
    }
}

fn tempo_cost(a: f64, b: f64, tolerance: f64) -> f64 {
    if a <= 0.0 || b <= 0.0 {
        return 0.2;
    }
    let ratio = (a / b).ln().abs() / (1.0 + tolerance.max(0.001)).ln();
    if ratio <= 1.0 { 0.1 * ratio } else { (0.1 + (ratio - 1.0) * 0.05).min(0.8) }
}

pub(super) fn choose(
    base: &crate::plan::MixPlan,
    request: &Request,
    pool: &[PoolSong],
    notices: &mut Vec<Notice>,
) -> Result<Picked, GenerateError> {
    match request.scope {
        Scope::JoinsOnly => {
            if base.tracks.is_empty() {
                return Err(GenerateError::EmptySet);
            }
            Ok(Picked {
                tracks: base.tracks.clone(),
                replaced: vec![false; base.tracks.len()],
                difficulties: base.tracks.iter().map(|t| difficulty_of_track(t, pool)).collect(),
            })
        }
        Scope::OrderAndJoins => reorder(base, request, pool),
        Scope::Range { from, to } => replace_range(base, request, pool, from, to, notices),
        Scope::Everything => everything(base, request, pool, notices),
    }
}

// ---- 条件による絞り込み ----

#[derive(Clone, Copy)]
struct Step {
    genre: Match,
    widen: i32,
}

fn ladder(request: &Request) -> Vec<Step> {
    let start = match request.genre_strictness {
        GenreStrictness::SameOnly => Match::Same,
        GenreStrictness::NearToo => Match::Near,
    };
    let genres: Vec<Match> =
        [Match::Same, Match::Near, Match::Other].into_iter().filter(|g| *g >= start).collect();
    let mut steps: Vec<Step> = genres.iter().map(|g| Step { genre: *g, widen: 0 }).collect();
    let last = *genres.last().unwrap_or(&Match::Other);
    steps.push(Step { genre: last, widen: 2 });
    steps.push(Step { genre: last, widen: 5 });
    steps
}

fn level_of(request: &Request, widen: i32) -> Option<LevelRange> {
    request.level.map(|r| if widen == 0 { r } else { r.widened(widen) })
}

fn eligible<'a>(
    pool: &'a [PoolSong],
    request: &Request,
    key_mode: bmz_core::lane::KeyMode,
    step: Step,
) -> Vec<(&'a PoolSong, Match)> {
    let range = level_of(request, step.widen);
    pool.iter()
        .filter(|c| c.key_mode == key_mode)
        .filter(|c| range.is_none_or(|r| r.contains(c.difficulty)))
        .filter_map(|c| {
            let m = request.genre.classify(&c.genre);
            (m <= step.genre).then_some((c, m))
        })
        .collect()
}

/// 同じ曲を 1 つに数えた、使える曲数。
fn distinct_count(list: &[(&PoolSong, Match)], taken: &SongSet) -> usize {
    let mut seen = taken.clone();
    list.iter().filter(|(c, _)| seen.try_insert(&c.identity())).count()
}

/// 条件に合う候補。足りないときは段階的に広げ、使った段階を知らせる。
fn pick_pool<'a>(
    pool: &'a [PoolSong],
    request: &Request,
    key_mode: bmz_core::lane::KeyMode,
    taken: &SongSet,
    needed: usize,
    notices: &mut Vec<Notice>,
) -> Vec<(&'a PoolSong, Match)> {
    let steps = ladder(request);
    let mut chosen = None;
    for (i, step) in steps.iter().enumerate() {
        let list = eligible(pool, request, key_mode, *step);
        let enough = distinct_count(&list, taken) >= needed;
        if enough || i + 1 == steps.len() {
            chosen = Some((i, *step, list));
            break;
        }
    }
    let (i, step, list) = chosen.expect("the ladder is never empty");
    if i > 0 {
        if step.genre == Match::Near
            && !request.genre.is_empty()
            && ladder(request)[0].genre == Match::Same
        {
            notices.push(Notice::GenreWidenedToNear);
        }
        if step.genre == Match::Other && !request.genre.is_empty() {
            notices.push(Notice::GenreIgnored);
        }
        if step.widen > 0 && request.level.is_some() {
            notices.push(Notice::LevelWidened { by: step.widen });
        }
    }
    list
}

// ---- 難しさの範囲 ----

/// 流れの下端・上端（軸）。レベル範囲が無いときは候補の最小・最大。
fn flow_bounds(request: &Request, list: &[(&PoolSong, Match)]) -> (f64, f64) {
    if let Some(range) = request.level {
        return (range.low.scale.axis(range.low.level), range.high.scale.axis(range.high.level));
    }
    let lo = list.iter().map(|(c, _)| c.difficulty).fold(f64::INFINITY, f64::min);
    let hi = list.iter().map(|(c, _)| c.difficulty).fold(f64::NEG_INFINITY, f64::max);
    if lo.is_finite() && hi.is_finite() { (lo, hi) } else { (0.0, 0.0) }
}

struct Context<'a> {
    request: &'a Request,
    penalties: Penalties,
    /// 基準曲のジャンル（ジャンルの条件が無いとき、近さの目安にする）。
    reference_genre: Option<&'a str>,
}

impl Context<'_> {
    #[allow(clippy::too_many_arguments)]
    fn cost(
        &self,
        song: &PoolSong,
        genre_match: Match,
        target: f64,
        span: f64,
        prev: Option<&Anchor<'_>>,
        next: Option<&Anchor<'_>>,
    ) -> f64 {
        let mut cost = (song.difficulty - target).abs() / span.max(3.0);
        cost += match genre_match {
            Match::Same => 0.0,
            Match::Near => 0.5,
            Match::Other => 1.2,
        };
        for (anchor, weight) in [(prev, 1.0), (next, 0.6)] {
            if let Some(a) = anchor {
                cost += 0.6 * weight * genre_cost(a.genre, &song.genre);
                cost += weight * tempo_cost(a.bpm, song.bpm, self.request.join.blend_tolerance);
                if !a.artist.trim().is_empty() && a.artist.eq_ignore_ascii_case(&song.artist) {
                    cost += 0.4 * weight;
                }
            }
        }
        if self.request.genre.is_empty()
            && let Some(genre) = self.reference_genre
        {
            cost += 0.4 * genre_cost(genre, &song.genre);
        }
        cost + self.penalties.cost(song)
    }
}

/// 費用の小さい順に上位から、費用の差に応じた重みで 1 つ選ぶ（ゆらぎ）。
fn sample(scored: &mut [(f64, usize)], variety: f64, rng: &mut Rng) -> Option<usize> {
    if scored.is_empty() {
        return None;
    }
    scored.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let top = &scored[..scored.len().min(TOP_K)];
    let temperature = 0.05 + 0.6 * variety.clamp(0.0, 1.0);
    let best = top[0].0;
    let weights: Vec<f64> = top.iter().map(|(c, _)| (-(c - best) / temperature).exp()).collect();
    let total: f64 = weights.iter().sum();
    let mut roll = rng.unit() * total;
    for (w, (_, index)) in weights.iter().zip(top) {
        if roll < *w {
            return Some(*index);
        }
        roll -= w;
    }
    top.last().map(|(_, index)| *index)
}

/// セットの曲の「同じ曲」の目印。ライブラリの候補にあれば、フォルダまで使う。
fn identity_of_track(track: &MixTrack, pool: &[PoolSong]) -> crate::song::SongIdentity {
    pool.iter()
        .find(|p| p.sha256.eq_ignore_ascii_case(&track.sha256))
        .map_or_else(|| crate::song::SongIdentity::from_track(track), PoolSong::identity)
}

fn anchor_of<'a>(track: &'a MixTrack, pool: &'a [PoolSong]) -> Anchor<'a> {
    let bpm = pool
        .iter()
        .find(|p| p.sha256.eq_ignore_ascii_case(&track.sha256))
        .map(|p| p.bpm)
        .unwrap_or(track.bpm);
    Anchor { genre: &track.genre, artist: &track.artist, bpm }
}

// ---- 全部おまかせ ----

fn everything(
    base: &crate::plan::MixPlan,
    request: &Request,
    pool: &[PoolSong],
    notices: &mut Vec<Notice>,
) -> Result<Picked, GenerateError> {
    let key_mode = if base.tracks.is_empty() { request.key_mode } else { base.key_mode };
    // 固定した曲は、その位置に残す
    let mut fixed: Vec<Option<MixTrack>> =
        base.tracks.iter().map(|t| t.lock_song.then(|| t.clone())).collect();
    // 基準曲は、先頭が固定されていなければ先頭
    let mut reference_used = None;
    if let Some(reference) = &request.reference {
        if reference.key_mode != key_mode || fixed.first().is_some_and(Option::is_some) {
            notices.push(Notice::ReferenceUnusable);
        } else {
            if fixed.is_empty() {
                fixed.push(None);
            }
            let mut track = reference.to_track();
            // 同じ譜面が既にセットにあれば、その設定（区間・音量・固定）を引き継ぐ
            if let Some(old) = base.tracks.iter().find(|t| t.sha256 == track.sha256) {
                track = old.clone();
            }
            fixed[0] = Some(track);
            reference_used = Some(reference);
        }
    }
    // 末尾の空きは、目標の長さで決まる
    while fixed.last().is_some_and(Option::is_none) {
        fixed.pop();
    }
    let mut taken = SongSet::new();
    let mut used_len: i64 = 0;
    let usage = request.join.usage;
    for track in fixed.iter().flatten() {
        taken.insert(&identity_of_track(track, pool));
        used_len += pool
            .iter()
            .find(|p| p.sha256.eq_ignore_ascii_case(&track.sha256))
            .map(|p| p.used_length_ms(usage))
            .unwrap_or(super::MIN_USED_MS * 3);
    }
    let in_key: Vec<&PoolSong> = pool.iter().filter(|c| c.key_mode == key_mode).collect();
    if in_key.is_empty() && fixed.iter().all(Option::is_none) {
        return Err(GenerateError::NoSongs);
    }
    let average = if in_key.is_empty() {
        super::MIN_USED_MS
    } else {
        in_key.iter().map(|c| c.used_length_ms(usage)).sum::<i64>() / in_key.len() as i64
    };
    let needed_total =
        ((request.target_ms.max(1) + average - 1) / average).clamp(1, MAX_TRACKS as i64) as usize;
    let fixed_count = fixed.iter().flatten().count();
    let needed_new = needed_total.saturating_sub(fixed_count).max(usize::from(fixed.is_empty()));
    let list = pick_pool(pool, request, key_mode, &taken, needed_new, notices);
    let (lo, hi) = flow_bounds(request, &list);
    let ctx = Context {
        request,
        penalties: Penalties::new(request, pool),
        reference_genre: reference_used.map(|r| r.genre.as_str()),
    };
    let mut rng = Rng::new(request.seed);
    let mut used = vec![false; list.len()];
    let mut tracks: Vec<MixTrack> = Vec::new();
    let mut replaced: Vec<bool> = Vec::new();
    let mut difficulties: Vec<f64> = Vec::new();
    let n_est = needed_total.max(fixed.len()).max(1);
    let mut slot = 0;
    loop {
        let fixed_here = fixed.get(slot).cloned().flatten();
        let past_fixed = slot >= fixed.len();
        if past_fixed && reached(used_len, request.target_ms, tracks.len()) {
            break;
        }
        if tracks.len() >= MAX_TRACKS {
            break;
        }
        if let Some(track) = fixed_here {
            difficulties.push(difficulty_of_track(&track, pool));
            tracks.push(track);
            replaced.push(false);
            slot += 1;
            continue;
        }
        let p = if n_est > 1 { slot as f64 / (n_est - 1) as f64 } else { 0.0 };
        let target = request.flow.target(p, lo, hi);
        let prev = tracks.last().map(|t| anchor_of(t, pool));
        let mut scored: Vec<(f64, usize)> = list
            .iter()
            .enumerate()
            .filter(|(i, (c, _))| !used[*i] && !taken.contains(&c.identity()))
            .map(|(i, (c, m))| (ctx.cost(c, *m, target, hi - lo, prev.as_ref(), None), i))
            .collect();
        let Some(index) = sample(&mut scored, request.variety, &mut rng) else {
            if fixed.get(slot..).is_some_and(|rest| rest.iter().any(Option::is_some)) {
                // 空きを詰めて固定した曲へ進む
                slot += 1;
                continue;
            }
            break;
        };
        used[index] = true;
        let (song, _) = list[index];
        taken.insert(&song.identity());
        used_len += song.used_length_ms(usage);
        difficulties.push(song.difficulty);
        tracks.push(song.to_track());
        replaced.push(true);
        slot += 1;
    }
    if tracks.is_empty() {
        return Err(GenerateError::NoSongs);
    }
    if used_len < request.target_ms && tracks.len() < MAX_TRACKS {
        notices
            .push(Notice::ShorterThanTarget { actual_ms: used_len, target_ms: request.target_ms });
    }
    Ok(Picked { tracks, replaced, difficulties })
}

// ---- 曲順だけ ----

fn reorder(
    base: &crate::plan::MixPlan,
    request: &Request,
    pool: &[PoolSong],
) -> Result<Picked, GenerateError> {
    if base.tracks.is_empty() {
        return Err(GenerateError::EmptySet);
    }
    let n = base.tracks.len();
    let mut slots: Vec<Option<usize>> =
        (0..n).map(|i| base.tracks[i].lock_song.then_some(i)).collect();
    let mut remaining: Vec<usize> = (0..n).filter(|i| slots[*i].is_none()).collect();
    let diffs: Vec<f64> = base.tracks.iter().map(|t| difficulty_of_track(t, pool)).collect();
    let (lo, hi) = {
        let lo = diffs.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = diffs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        request
            .level
            .map_or((lo, hi), |r| (r.low.scale.axis(r.low.level), r.high.scale.axis(r.high.level)))
    };
    let ctx = Context { request, penalties: Penalties::new(request, pool), reference_genre: None };
    let mut rng = Rng::new(request.seed);
    for slot in 0..n {
        if slots[slot].is_some() {
            continue;
        }
        let p = if n > 1 { slot as f64 / (n - 1) as f64 } else { 0.0 };
        let target = request.flow.target(p, lo, hi);
        let prev =
            slot.checked_sub(1).and_then(|i| slots[i]).map(|i| anchor_of(&base.tracks[i], pool));
        let mut scored: Vec<(f64, usize)> = remaining
            .iter()
            .map(|&i| {
                let song = song_like(&base.tracks[i], pool, diffs[i]);
                (ctx.cost(&song, Match::Same, target, hi - lo, prev.as_ref(), None), i)
            })
            .collect();
        let chosen = sample(&mut scored, request.variety, &mut rng).expect("a track remains");
        slots[slot] = Some(chosen);
        remaining.retain(|i| *i != chosen);
    }
    let order: Vec<usize> = slots.into_iter().map(|s| s.expect("every slot is filled")).collect();
    Ok(Picked {
        tracks: order.iter().map(|&i| base.tracks[i].clone()).collect(),
        replaced: vec![false; n],
        difficulties: order.iter().map(|&i| diffs[i]).collect(),
    })
}

/// セットの曲を、比べるための `PoolSong` の形にする。
fn song_like(track: &MixTrack, pool: &[PoolSong], difficulty: f64) -> PoolSong {
    pool.iter().find(|p| p.sha256.eq_ignore_ascii_case(&track.sha256)).cloned().unwrap_or_else(
        || PoolSong {
            sha256: track.sha256.clone(),
            md5: track.md5.clone(),
            title: track.title.clone(),
            subtitle: track.subtitle.clone(),
            artist: track.artist.clone(),
            genre: track.genre.clone(),
            path: track.path.clone(),
            folder: String::new(),
            key_mode: bmz_core::lane::KeyMode::default(),
            bpm: track.bpm,
            length_ms: 0,
            play_level: track.level,
            difficulty,
        },
    )
}

// ---- 範囲の入れ替え ----

fn replace_range(
    base: &crate::plan::MixPlan,
    request: &Request,
    pool: &[PoolSong],
    from: usize,
    to: usize,
    notices: &mut Vec<Notice>,
) -> Result<Picked, GenerateError> {
    let n = base.tracks.len();
    if n == 0 {
        return Err(GenerateError::EmptySet);
    }
    if from > to || to >= n {
        return Err(GenerateError::BadRange { from, to });
    }
    let slots: Vec<usize> = (from..=to).filter(|i| !base.tracks[*i].lock_song).collect();
    let mut tracks = base.tracks.clone();
    let mut replaced = vec![false; n];
    let mut difficulties: Vec<f64> = tracks.iter().map(|t| difficulty_of_track(t, pool)).collect();
    if slots.is_empty() {
        return Ok(Picked { tracks, replaced, difficulties });
    }
    // 入れ替えない曲は残る。入れ替える曲と同じ曲も選ばない
    let mut taken = SongSet::new();
    for (i, t) in base.tracks.iter().enumerate() {
        if !slots.contains(&i) {
            taken.insert(&identity_of_track(t, pool));
        }
    }
    let excluded: HashSet<String> = slots.iter().map(|i| base.tracks[*i].sha256.clone()).collect();
    let pool_without: Vec<PoolSong> = pool
        .iter()
        .filter(|p| !excluded.contains(&p.sha256.to_ascii_lowercase()))
        .cloned()
        .collect();
    let list = pick_pool(&pool_without, request, base.key_mode, &taken, slots.len(), notices);
    let (lo, hi) = flow_bounds(request, &list);
    let ctx = Context { request, penalties: Penalties::new(request, pool), reference_genre: None };
    let mut rng = Rng::new(request.seed);
    let mut used = vec![false; list.len()];
    for &slot in &slots {
        let target = if request.level.is_some() {
            let p = if n > 1 { slot as f64 / (n - 1) as f64 } else { 0.0 };
            request.flow.target(p, lo, hi)
        } else {
            difficulties[slot]
        };
        let prev = slot.checked_sub(1).map(|i| anchor_of(&tracks[i], pool));
        let next = (slot + 1 < n && !slots.contains(&(slot + 1)))
            .then(|| anchor_of(&tracks[slot + 1], pool));
        let mut scored: Vec<(f64, usize)> = list
            .iter()
            .enumerate()
            .filter(|(i, (c, _))| !used[*i] && !taken.contains(&c.identity()))
            .map(|(i, (c, m))| (ctx.cost(c, *m, target, hi - lo, prev.as_ref(), next.as_ref()), i))
            .collect();
        match sample(&mut scored, request.variety, &mut rng) {
            Some(index) => {
                used[index] = true;
                let (song, _) = list[index];
                taken.insert(&song.identity());
                tracks[slot] = song.to_track();
                difficulties[slot] = song.difficulty;
                replaced[slot] = true;
            }
            None => notices.push(Notice::SlotKept { index: slot }),
        }
    }
    Ok(Picked { tracks, replaced, difficulties })
}
