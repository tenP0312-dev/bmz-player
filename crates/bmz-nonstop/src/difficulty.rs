//! おまかせ生成の難易度の軸。
//!
//! 通常の譜面（☆1–☆12）と発狂（★1–★25）を 1 本の軸に並べる: ☆n は `n`、★n は `12 + n`。
//! ☆12 は ★1 のすぐ下にある。譜面の位置は、読み込んでいる難易度表を最優先に決め、表に
//! 無い譜面は平均密度と最大密度から推定する。`#PLAYLEVEL` は最後の手段（発狂譜面は 12 と
//! 99 のどちらも書くため、あてにならない）。

use std::collections::HashMap;

use crate::analysis::TrackAnalysis;

/// 通常の譜面の最高レベル。★n は `NORMAL_MAX + n` に置く。
pub const NORMAL_MAX: i32 = 12;
/// 発狂の最高レベル（これより上の ★★ は上側を開けて扱う）。
pub const INSANE_MAX: i32 = 25;
/// 密度の推定で使う、最も高い軸の値。
const ESTIMATE_CEILING: f64 = (NORMAL_MAX + INSANE_MAX + 10) as f64;
/// 長さが分からない（短すぎる）譜面は密度で推定せず `#PLAYLEVEL` を使う。
const MIN_ESTIMATE_LENGTH_MS: i64 = 10_000;
/// 最大密度が平均の何倍あるのが普通か。
const TYPICAL_PEAK_RATIO: f64 = 1.7;

/// 平均ノーツ数/秒 → 軸。☆/★の典型的な譜面から取った大まかな対応。
const DENSITY_KNOTS: [(f64, f64); 12] = [
    (1.5, 1.0),
    (3.0, 3.0),
    (5.0, 6.0),
    (7.0, 9.0),
    (8.5, 11.0),
    (9.5, 12.0),
    (10.5, 13.0),
    (12.5, 17.0),
    (15.0, 22.0),
    (17.5, 27.0),
    (20.5, 32.0),
    (24.0, 37.0),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scale {
    /// ☆1–☆12。
    Normal,
    /// ★1–★25。
    Insane,
}

impl Scale {
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Normal => "☆",
            Self::Insane => "★",
        }
    }

    pub const fn max_level(self) -> i32 {
        match self {
            Self::Normal => NORMAL_MAX,
            Self::Insane => INSANE_MAX,
        }
    }

    /// この表記のレベル `n` の、軸での位置。
    pub fn axis(self, n: i32) -> f64 {
        match self {
            Self::Normal => n as f64,
            Self::Insane => (NORMAL_MAX + n) as f64,
        }
    }

    /// `n` から始まる範囲の下限（軸）。一番下の段（☆1 / ★1）は下へ開ける
    /// （☆0・★0・★? を含める）。
    fn lower(self, n: i32) -> f64 {
        if n <= 1 {
            return match self {
                Self::Normal => f64::NEG_INFINITY,
                Self::Insane => NORMAL_MAX as f64 + 0.01,
            };
        }
        self.axis(n) - 0.5
    }

    /// `n` で終わる範囲の上限（軸）。★25 は上へ開ける（★★ の譜面を含める）。
    fn upper(self, n: i32) -> f64 {
        match self {
            Self::Insane if n >= INSANE_MAX => f64::INFINITY,
            // ☆12 は ★1 の下で終わる
            Self::Normal => (NORMAL_MAX as f64).min(self.axis(n) + 0.49),
            Self::Insane => self.axis(n) + 0.49,
        }
    }
}

/// 軸の値の表示（`☆5` / `★3`）。
pub fn label(axis: f64) -> String {
    if axis.is_nan() {
        return "?".to_string();
    }
    let rounded = axis.round() as i64;
    if axis <= NORMAL_MAX as f64 + 0.5 {
        format!("☆{}", rounded.max(0))
    } else {
        format!("★{}", (rounded - NORMAL_MAX as i64).max(0))
    }
}

/// 範囲の端（レベルの表記つき）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelBound {
    pub scale: Scale,
    pub level: i32,
}

impl LevelBound {
    pub fn new(scale: Scale, level: i32) -> Self {
        Self { scale, level: level.clamp(1, scale.max_level()) }
    }
}

/// レベル範囲（両端を含む）。☆と★をまたげる。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelRange {
    pub low: LevelBound,
    pub high: LevelBound,
}

impl LevelRange {
    /// `low` が `high` より上のときは入れ替える。
    pub fn new(a: LevelBound, b: LevelBound) -> Self {
        if a.scale.axis(a.level) <= b.scale.axis(b.level) {
            Self { low: a, high: b }
        } else {
            Self { low: b, high: a }
        }
    }

    pub fn contains(&self, axis: f64) -> bool {
        if axis.is_nan() {
            return false;
        }
        axis >= self.low.scale.lower(self.low.level)
            && axis <= self.high.scale.upper(self.high.level)
    }

    /// 範囲の中心（軸）。難しさの流れの基準に使う。両端が開いているときは端の位置で数える。
    pub fn center(&self) -> f64 {
        (self.low.scale.axis(self.low.level) + self.high.scale.axis(self.high.level)) / 2.0
    }

    /// 範囲の幅（軸）。
    pub fn span(&self) -> f64 {
        self.high.scale.axis(self.high.level) - self.low.scale.axis(self.low.level)
    }

    /// 範囲を `by` 段だけ広げる（足りないときの段階的な緩和）。軸の端は丸める。
    pub fn widened(&self, by: i32) -> Self {
        let low_axis = (self.low.scale.axis(self.low.level) as i32 - by).max(1);
        let high_axis =
            (self.high.scale.axis(self.high.level) as i32 + by).min(NORMAL_MAX + INSANE_MAX);
        Self { low: bound_of(low_axis), high: bound_of(high_axis) }
    }
}

fn bound_of(axis: i32) -> LevelBound {
    if axis <= NORMAL_MAX {
        LevelBound { scale: Scale::Normal, level: axis.max(1) }
    } else {
        LevelBound { scale: Scale::Insane, level: (axis - NORMAL_MAX).clamp(1, INSANE_MAX) }
    }
}

/// 難易度表のフォルダ名（`★12`・`☆5`・`▼3`・`★★2`）と表の記号から、軸の位置を求める。
/// ☆/★ 系の表でないときは `None`。記号はフォルダ名に無ければ表の記号を使う。
pub fn from_table(folder_name: &str, table_symbol: &str) -> Option<f64> {
    let mut symbol = symbol_of(folder_name);
    if symbol.is_empty() {
        symbol = symbol_of(table_symbol);
    }
    let insane = symbol.contains('★') || symbol.contains('▼');
    let normal = !insane && (symbol.contains('☆') || symbol.contains('▽'));
    if !insane && !normal {
        return None;
    }
    let Some(number) = first_number(folder_name) else {
        // ★? など、レベルの付かないフォルダ
        return insane.then_some(NORMAL_MAX as f64 + 0.5);
    };
    if normal {
        return Some(number.min(NORMAL_MAX) as f64);
    }
    if symbol.matches('★').count() >= 2 {
        // overjoy の ★★n は発狂表の上に続く
        return Some((NORMAL_MAX + INSANE_MAX + number) as f64);
    }
    Some(if number == 0 { NORMAL_MAX as f64 + 0.5 } else { (NORMAL_MAX + number) as f64 })
}

fn symbol_of(text: &str) -> String {
    let mut symbol = String::new();
    for c in text.chars() {
        if matches!(c, '★' | '☆' | '▼' | '▽') {
            symbol.push(c);
        } else if c.is_ascii_digit() {
            break;
        }
    }
    symbol
}

fn first_number(text: &str) -> Option<i32> {
    let digits: String =
        text.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// 難易度表から引いた、譜面（sha256・md5）ごとの軸の位置。
///
/// 1 つの譜面が複数の表にあるときは、☆/★ の表を ▽/▼ の表より優先し、同じなら先に足した方。
#[derive(Debug, Clone, Default)]
pub struct TablePlaces {
    places: HashMap<String, (f64, u8)>,
}

impl TablePlaces {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// 表の 1 フォルダを足す。`hashes` は sha256 と md5 のどちらでもよい。
    pub fn add_folder<'a>(
        &mut self,
        folder_name: &str,
        table_symbol: &str,
        hashes: impl IntoIterator<Item = &'a str>,
    ) {
        let Some(axis) = from_table(folder_name, table_symbol) else {
            return;
        };
        let mut symbol = symbol_of(folder_name);
        if symbol.is_empty() {
            symbol = symbol_of(table_symbol);
        }
        let rank = if symbol.contains('★') || symbol.contains('☆') { 0 } else { 1 };
        for hash in hashes {
            let key = hash.trim().to_ascii_lowercase();
            if key.is_empty() {
                continue;
            }
            match self.places.get(&key) {
                Some((_, old)) if *old <= rank => {}
                _ => {
                    self.places.insert(key, (axis, rank));
                }
            }
        }
    }

    pub fn lookup(&self, sha256: &str, md5: &str) -> Option<f64> {
        [sha256, md5]
            .into_iter()
            .map(|h| h.trim().to_ascii_lowercase())
            .filter(|h| !h.is_empty())
            .find_map(|h| self.places.get(&h).map(|(axis, _)| *axis))
    }
}

/// 軸の値の出どころ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DifficultySource {
    Table,
    Estimated,
    PlayLevel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Difficulty {
    pub axis: f64,
    pub source: DifficultySource,
}

/// 譜面の難易度。表の位置があれば最優先、無ければ密度から推定し、長さが足りないときだけ
/// `#PLAYLEVEL` を使う。
pub fn resolve(table_axis: Option<f64>, analysis: &TrackAnalysis, play_level: i32) -> Difficulty {
    if let Some(axis) = table_axis {
        return Difficulty { axis, source: DifficultySource::Table };
    }
    let span = analysis.last_note_ms - analysis.first_note_ms;
    if analysis.total_notes == 0 || span < MIN_ESTIMATE_LENGTH_MS {
        return Difficulty {
            axis: from_play_level(play_level),
            source: DifficultySource::PlayLevel,
        };
    }
    Difficulty {
        axis: estimate(analysis.average_density(), analysis.peak_density()),
        source: DifficultySource::Estimated,
    }
}

/// ライブラリに保存された統計（ノーツ数と長さ）からの推定。譜面を読まずに多くの曲を一度に扱うとき用で、
/// 最大密度は分からないので平均密度だけで推定する。表の位置があれば最優先、長さが足りない
/// （10 秒未満）ときだけ `#PLAYLEVEL`。
pub fn resolve_from_stats(
    table_axis: Option<f64>,
    total_notes: u32,
    length_ms: i64,
    play_level: i32,
) -> Difficulty {
    if let Some(axis) = table_axis {
        return Difficulty { axis, source: DifficultySource::Table };
    }
    if total_notes == 0 || length_ms < MIN_ESTIMATE_LENGTH_MS {
        return Difficulty {
            axis: from_play_level(play_level),
            source: DifficultySource::PlayLevel,
        };
    }
    let average = f64::from(total_notes) * 1000.0 / length_ms as f64;
    Difficulty { axis: estimate(average, 0.0), source: DifficultySource::Estimated }
}

/// `#PLAYLEVEL` を軸に置く。13 以上は ★ とみなす。
pub fn from_play_level(level: i32) -> f64 {
    if level <= NORMAL_MAX {
        level.max(0) as f64
    } else {
        (NORMAL_MAX + (level - NORMAL_MAX).min(INSANE_MAX)) as f64
    }
}

/// 平均密度と最大密度（どちらも ノーツ数/秒）からの推定。山のある譜面は平均より難しく、
/// 平らな譜面は少し易しく遊べるので、最大密度を弱く混ぜる。
pub fn estimate(average_density: f64, peak_density: f64) -> f64 {
    let busy = if peak_density > 0.0 {
        0.75 * average_density + 0.25 * (peak_density / TYPICAL_PEAK_RATIO)
    } else {
        average_density
    };
    interpolate(busy)
}

fn interpolate(density: f64) -> f64 {
    let knots = &DENSITY_KNOTS;
    let (first_d, first_a) = knots[0];
    if density <= first_d {
        return (first_a * density / first_d).max(0.0);
    }
    for pair in knots.windows(2) {
        let ((d0, a0), (d1, a1)) = (pair[0], pair[1]);
        if density <= d1 {
            return a0 + (density - d0) / (d1 - d0) * (a1 - a0);
        }
    }
    let ((d0, a0), (d1, a1)) = (knots[knots.len() - 2], knots[knots.len() - 1]);
    (a1 + (density - d1) * (a1 - a0) / (d1 - d0)).min(ESTIMATE_CEILING)
}

#[cfg(test)]
mod tests {
    use bmz_core::lane::Lane;

    use super::*;
    use crate::testutil::Chart;

    #[test]
    fn stars_sit_just_above_the_normal_levels_on_one_axis() {
        assert_eq!(Scale::Normal.axis(12), 12.0);
        assert_eq!(Scale::Insane.axis(1), 13.0);
        assert_eq!(Scale::Insane.axis(25), 37.0);
        assert_eq!(label(5.0), "☆5");
        assert_eq!(label(12.0), "☆12");
        assert_eq!(label(13.0), "★1");
        assert_eq!(label(20.4), "★8");
        assert_eq!(label(f64::NAN), "?");
    }

    #[test]
    fn table_folders_map_onto_the_axis() {
        assert_eq!(from_table("☆5", ""), Some(5.0));
        assert_eq!(from_table("☆13", ""), Some(12.0), "☆は 12 で頭打ち");
        assert_eq!(from_table("★12", ""), Some(24.0));
        assert_eq!(from_table("★1", ""), Some(13.0));
        assert_eq!(from_table("★★2", ""), Some(39.0), "★★ は ★25 の上");
        assert_eq!(from_table("★?", ""), Some(12.5));
        assert_eq!(from_table("★0", ""), Some(12.5));
        assert_eq!(from_table("▼3", ""), Some(15.0));
        assert_eq!(from_table("▽4", ""), Some(4.0));
        assert_eq!(from_table("12", "★"), Some(24.0), "記号はフォルダに無ければ表の記号");
        assert_eq!(from_table("12", ""), None, "☆/★ の表でなければ使わない");
        assert_eq!(from_table("Easy", "st"), None);
    }

    #[test]
    fn range_crosses_normal_and_insane_and_opens_its_ends() {
        let r =
            LevelRange::new(LevelBound::new(Scale::Normal, 10), LevelBound::new(Scale::Insane, 3));
        assert!(r.contains(10.0) && r.contains(12.0) && r.contains(13.0) && r.contains(15.0));
        assert!(!r.contains(9.0) && !r.contains(16.0));
        assert!(!r.contains(f64::NAN));
        // 一番下の段は下に開く（☆0 も入る）、★1 の下限は ☆12 を含めない
        let low =
            LevelRange::new(LevelBound::new(Scale::Normal, 1), LevelBound::new(Scale::Normal, 3));
        assert!(low.contains(0.0) && low.contains(3.0) && !low.contains(4.0));
        let star =
            LevelRange::new(LevelBound::new(Scale::Insane, 1), LevelBound::new(Scale::Insane, 5));
        assert!(!star.contains(12.0) && star.contains(12.5), "★? は ★1 の段に入る");
        // ★25 は上へ開く
        let top =
            LevelRange::new(LevelBound::new(Scale::Insane, 20), LevelBound::new(Scale::Insane, 25));
        assert!(top.contains(45.0));
    }

    #[test]
    fn reversed_bounds_are_swapped() {
        let r =
            LevelRange::new(LevelBound::new(Scale::Insane, 3), LevelBound::new(Scale::Normal, 10));
        assert_eq!(r.low.scale, Scale::Normal);
        assert_eq!(r.high.scale, Scale::Insane);
    }

    #[test]
    fn widened_range_grows_both_ways_and_stays_on_the_axis() {
        let r =
            LevelRange::new(LevelBound::new(Scale::Normal, 10), LevelBound::new(Scale::Normal, 11));
        let w = r.widened(2);
        assert!(w.contains(8.0) && w.contains(13.0) && !w.contains(7.0));
        let edge =
            LevelRange::new(LevelBound::new(Scale::Normal, 1), LevelBound::new(Scale::Insane, 25))
                .widened(5);
        assert_eq!(edge.low, LevelBound { scale: Scale::Normal, level: 1 });
        assert_eq!(edge.high, LevelBound { scale: Scale::Insane, level: 25 });
    }

    #[test]
    fn density_estimate_is_monotonic_and_matches_typical_levels() {
        assert!((interpolate(5.0) - 6.0).abs() < 1e-9);
        assert!((interpolate(10.5) - 13.0).abs() < 1e-9);
        let mut prev = -1.0;
        for d in 0..400 {
            let a = interpolate(d as f64 / 10.0);
            assert!(a >= prev, "密度が上がって軸が下がってはいけない");
            prev = a;
        }
        assert!(interpolate(1000.0) <= ESTIMATE_CEILING);
        assert_eq!(interpolate(0.0), 0.0);
    }

    #[test]
    fn a_spiky_chart_estimates_harder_than_a_flat_one_with_the_same_average() {
        let flat = estimate(8.0, 8.0 * TYPICAL_PEAK_RATIO);
        let spiky = estimate(8.0, 8.0 * 3.0);
        assert!(spiky > flat);
    }

    fn dense_chart(per_sec: i64, secs: i64) -> TrackAnalysis {
        let mut c = Chart::new(1, 150.0);
        for i in 0..per_sec * secs {
            c = c.tap(Lane::Key1, 1000 + i * 1000 / per_sec);
        }
        TrackAnalysis::of(&c.build())
    }

    #[test]
    fn table_place_wins_over_density_and_play_level() {
        let a = dense_chart(5, 30);
        let d = resolve(Some(20.0), &a, 3);
        assert_eq!((d.axis, d.source), (20.0, DifficultySource::Table));
    }

    #[test]
    fn without_a_table_density_decides_and_play_level_is_the_last_resort() {
        let a = dense_chart(5, 30);
        let d = resolve(None, &a, 99);
        assert_eq!(d.source, DifficultySource::Estimated);
        assert!((d.axis - 6.0).abs() < 1.0, "5 ノーツ/秒は ☆5〜6 前後: {}", d.axis);

        let short = dense_chart(5, 3);
        let d = resolve(None, &short, 9);
        assert_eq!((d.axis, d.source), (9.0, DifficultySource::PlayLevel));
        let empty = TrackAnalysis::of(&Chart::new(2, 120.0).build());
        assert_eq!(resolve(None, &empty, 20).axis, 20.0);
        assert_eq!(from_play_level(99), 37.0, "99 は ★25 で頭打ち");
    }

    #[test]
    fn stats_based_resolution_follows_the_same_order() {
        assert_eq!(resolve_from_stats(Some(15.0), 100, 60_000, 3).source, DifficultySource::Table);
        let est = resolve_from_stats(None, 300, 60_000, 3);
        assert_eq!(est.source, DifficultySource::Estimated);
        assert!((est.axis - 6.0).abs() < 0.01, "5 ノーツ/秒は ☆6: {}", est.axis);
        assert_eq!(resolve_from_stats(None, 300, 5_000, 7).axis, 7.0);
        assert_eq!(resolve_from_stats(None, 0, 60_000, 4).source, DifficultySource::PlayLevel);
    }

    #[test]
    fn table_places_prefer_star_tables_over_triangle_tables_and_match_md5() {
        let mut places = TablePlaces::new();
        places.add_folder("▼5", "", ["AAAA", "bbbb"]);
        places.add_folder("★9", "", ["aaaa"]);
        places.add_folder("★3", "", ["aaaa"]);
        places.add_folder("Easy", "st", ["cccc"]);
        assert_eq!(places.lookup("aaaa", ""), Some(21.0), "★ の表が先。同じ種類は先に足した方");
        assert_eq!(
            places.lookup("zzzz", "BBBB"),
            Some(17.0),
            "md5 でも引ける（大文字小文字は問わない）"
        );
        assert_eq!(places.lookup("cccc", ""), None);
        assert!(!places.is_empty());
    }
}
