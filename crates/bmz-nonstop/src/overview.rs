//! 編集画面で使う、譜面の概観。
//!
//! 使う区間を決める帯（音の多さ・ノーツ密度・小節線・ロングノーツ）と、小節への吸着、
//! 譜面交代位置を選べない範囲（ロングノーツの途中）を、読み込み済みの `PlayableChart` から作る。
//! 描画は持たない（`bmz-player` の編集画面が描く）。

use bmz_chart::model::{NoteKind, PlayableChart};

use crate::compile::content_end_ms;
use crate::plan::{Layout, MixPlan};

const US_PER_MS: i64 = 1000;
/// 小節線をこの小節ごとに濃く描く。
pub const STRONG_BAR_EVERY: u32 = 8;
/// 概観の最小の区切り幅（ms）。これより細かくしない。
pub const MIN_BIN_MS: i64 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarMark {
    pub ms: i64,
    pub measure: u32,
    /// 8 小節ごと（濃く描く）。
    pub strong: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LongSpan {
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartOverview {
    /// 音・ノーツ・BGA のどれかがある最後の時刻（ms）。
    pub length_ms: i64,
    pub bin_ms: i64,
    /// 区切りごとの音の数（背景音とキー音）。
    pub sound_bins: Vec<u32>,
    /// 区切りごとの叩くノーツ数。
    pub note_bins: Vec<u32>,
    pub bars: Vec<BarMark>,
    /// 叩くロングノーツ（ダミーは含めない）。
    pub long_notes: Vec<LongSpan>,
    /// 叩くノーツの時刻（昇順）。区間のノーツ数・密度を引くのに使う。
    note_times: Vec<i64>,
}

impl ChartOverview {
    /// `bin_ms` は 50ms 以上に丸める。
    pub fn build(chart: &PlayableChart, bin_ms: i64) -> Self {
        let bin_ms = bin_ms.max(MIN_BIN_MS);
        let length_ms = content_end_ms(chart).max(0);
        let bins = (length_ms / bin_ms) as usize + 1;
        let mut sound_bins = vec![0_u32; bins];
        let mut note_bins = vec![0_u32; bins];
        let bump = |bins: &mut Vec<u32>, ms: i64, n: u32| {
            let index = (ms.max(0) / bin_ms) as usize;
            if let Some(slot) = bins.get_mut(index) {
                *slot += n;
            }
        };
        for event in &chart.bgm_events {
            bump(&mut sound_bins, event.time.0.div_euclid(US_PER_MS), 1);
        }
        let mut note_times = Vec::new();
        for note in chart.lane_notes.iter().flatten() {
            let ms = note.time.0.div_euclid(US_PER_MS);
            if matches!(note.kind, NoteKind::Tap | NoteKind::LongStart | NoteKind::LongEnd) {
                let sounds = note.sounds().count() as u32;
                if sounds > 0 {
                    bump(&mut sound_bins, ms, sounds);
                }
            }
            if matches!(note.kind, NoteKind::Tap | NoteKind::LongStart) {
                bump(&mut note_bins, ms, 1);
                note_times.push(ms);
            }
        }
        note_times.sort_unstable();
        let starts = chart.long_note_starts();
        let mut long_notes: Vec<LongSpan> = chart
            .long_notes
            .iter()
            .filter(|pair| !starts.is_dummy(pair))
            .map(|pair| LongSpan {
                start_ms: pair.start_time.0.div_euclid(US_PER_MS),
                end_ms: pair.end_time.0.div_euclid(US_PER_MS),
            })
            .collect();
        long_notes.sort_by_key(|span| (span.start_ms, span.end_ms));
        let mut bars: Vec<BarMark> = chart
            .bar_lines
            .iter()
            .map(|bar| BarMark {
                ms: bar.time.0.div_euclid(US_PER_MS),
                measure: bar.measure,
                strong: bar.measure % STRONG_BAR_EVERY == 0,
            })
            .collect();
        bars.sort_by_key(|bar| bar.ms);
        Self { length_ms, bin_ms, sound_bins, note_bins, bars, long_notes, note_times }
    }

    pub fn total_notes(&self) -> usize {
        self.note_times.len()
    }

    /// `[from_ms, to_ms)` にある叩くノーツ数。
    pub fn notes_between(&self, from_ms: i64, to_ms: i64) -> usize {
        if to_ms <= from_ms {
            return 0;
        }
        let lo = self.note_times.partition_point(|t| *t < from_ms);
        let hi = self.note_times.partition_point(|t| *t < to_ms);
        hi - lo
    }

    /// `[from_ms, to_ms)` の 1 秒あたりのノーツ数。
    pub fn density_per_sec(&self, from_ms: i64, to_ms: i64) -> f64 {
        let span = to_ms - from_ms;
        if span <= 0 {
            0.0
        } else {
            self.notes_between(from_ms, to_ms) as f64 * 1000.0 / span as f64
        }
    }

    pub fn max_sound_bin(&self) -> u32 {
        self.sound_bins.iter().copied().max().unwrap_or(0)
    }

    pub fn max_note_bin(&self) -> u32 {
        self.note_bins.iter().copied().max().unwrap_or(0)
    }

    /// `ms` に最も近い小節線の時刻。小節線が無いときは `ms` のまま。
    pub fn snap_to_bar(&self, ms: i64) -> i64 {
        let after = self.bars.partition_point(|bar| bar.ms < ms);
        let below = after.checked_sub(1).and_then(|i| self.bars.get(i));
        let above = self.bars.get(after);
        match (below, above) {
            (Some(a), Some(b)) => {
                if ms - a.ms <= b.ms - ms {
                    a.ms
                } else {
                    b.ms
                }
            }
            (Some(a), None) => a.ms,
            (None, Some(b)) => b.ms,
            (None, None) => ms,
        }
    }

    /// 吸着を切り替えられる形の入口。`snap` が偽なら `ms` をそのまま返す。
    pub fn snapped(&self, ms: i64, snap: bool) -> i64 {
        if snap { self.snap_to_bar(ms) } else { ms }
    }
}

/// 譜面交代位置として選べない範囲（次の曲の頭から数えた ms の閉区間）の一覧。
///
/// 重なりの中でロングノーツの途中になる位置は選べない（合成が断る位置と同じ）。
/// 前の曲のロングノーツは始点と終点の間、次の曲のロングノーツは終点を含めて選べない。
/// 範囲は昇順で、重なるものはまとめる。混ぜる以外は交代位置を選ばないので空。
pub fn handoff_blocked(
    plan: &MixPlan,
    layout: &Layout,
    join: usize,
    prev: &ChartOverview,
    next: &ChartOverview,
) -> Vec<(i64, i64)> {
    let Some(transition) = plan.effective_transitions().get(join).cloned() else {
        return Vec::new();
    };
    if transition.kind != crate::plan::TransitionType::Blend {
        return Vec::new();
    }
    let overlap = transition.overlap_ms.clamp(0, crate::plan::MAX_OVERLAP_MS);
    let (Some(&next_start), Some(&prev_offset), Some(&next_offset)) =
        (layout.start.get(join + 1), layout.offset.get(join), layout.offset.get(join + 1))
    else {
        return Vec::new();
    };
    let prev_in = plan.tracks[join].in_ms.max(0);
    let mut ranges = Vec::new();
    for span in &prev.long_notes {
        if span.start_ms < prev_in {
            continue;
        }
        // 位置 H（セット時刻）が start < H < end のとき断られる
        let (s, e) = (span.start_ms + prev_offset, span.end_ms + prev_offset);
        ranges.push((s + 1 - next_start, e - 1 - next_start));
    }
    let next_in = plan.tracks[join + 1].in_ms.max(0);
    for span in &next.long_notes {
        if span.start_ms < next_in {
            continue;
        }
        // start < H <= end
        let (s, e) = (span.start_ms + next_offset, span.end_ms + next_offset);
        ranges.push((s + 1 - next_start, e - next_start));
    }
    merge_ranges(ranges, 0, overlap)
}

fn merge_ranges(mut ranges: Vec<(i64, i64)>, lo: i64, hi: i64) -> Vec<(i64, i64)> {
    ranges.retain(|(a, b)| a <= b && *b >= lo && *a <= hi);
    for range in &mut ranges {
        range.0 = range.0.max(lo);
        range.1 = range.1.min(hi);
    }
    ranges.sort_unstable();
    let mut merged: Vec<(i64, i64)> = Vec::new();
    for (a, b) in ranges {
        match merged.last_mut() {
            Some(last) if a <= last.1 + 1 => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    merged
}

/// 交代位置 `handoff_ms` が、選べない範囲に入っているか。
pub fn is_blocked(blocked: &[(i64, i64)], handoff_ms: i64) -> bool {
    blocked.iter().any(|(a, b)| (*a..=*b).contains(&handoff_ms))
}

/// `from_ms` から `step` 方向（+1 / -1）に最も近い、選べる交代位置。
pub fn nearest_free_handoff(
    blocked: &[(i64, i64)],
    overlap_ms: i64,
    wanted_ms: i64,
) -> Option<i64> {
    let wanted = wanted_ms.clamp(0, overlap_ms);
    if !is_blocked(blocked, wanted) {
        return Some(wanted);
    }
    let range = blocked.iter().find(|(a, b)| (*a..=*b).contains(&wanted))?;
    let below = range.0 - 1;
    let above = range.1 + 1;
    let candidates = [
        (below >= 0 && !is_blocked(blocked, below)).then_some(below),
        (above <= overlap_ms && !is_blocked(blocked, above)).then_some(above),
    ];
    candidates.into_iter().flatten().min_by_key(|c| (c - wanted).abs())
}

#[cfg(test)]
mod tests {
    use bmz_core::lane::Lane;

    use super::*;
    use crate::compile::compile;
    use crate::issue::IssueKind;
    use crate::plan::TransitionType;
    use crate::testutil::{Chart, plan_for};

    fn chart_with_bars() -> Chart {
        let mut c = Chart::new(1, 120.0)
            .tap(Lane::Key1, 500)
            .tap(Lane::Key2, 1500)
            .tap(Lane::Key3, 2600)
            .long(Lane::Key4, 3000, 3500);
        c.bgms = vec![0, 100];
        c.bars = (0..20).map(|i| i * 2000).collect();
        c
    }

    #[test]
    fn bins_count_sounds_and_notes_separately() {
        let overview = ChartOverview::build(&chart_with_bars().build(), 1000);
        assert_eq!(overview.length_ms, 3500);
        // 0..1000: 背景音2 + キー音1、1000..2000: 1、2000..3000: 1、3000..: 1（LN 始点）
        assert_eq!(overview.sound_bins, vec![3, 1, 1, 1]);
        assert_eq!(overview.note_bins, vec![1, 1, 1, 1]);
        assert_eq!(overview.total_notes(), 4);
        assert_eq!(overview.max_note_bin(), 1);
        assert_eq!(overview.max_sound_bin(), 3);
    }

    #[test]
    fn range_counts_and_density() {
        let overview = ChartOverview::build(&chart_with_bars().build(), 1000);
        assert_eq!(overview.notes_between(0, 2000), 2);
        assert_eq!(overview.notes_between(1500, 1501), 1);
        assert_eq!(overview.notes_between(2000, 2000), 0);
        assert_eq!(overview.notes_between(4000, 3000), 0);
        assert!((overview.density_per_sec(0, 4000) - 1.0).abs() < 1e-9);
        assert_eq!(overview.density_per_sec(5, 5), 0.0);
    }

    #[test]
    fn bars_mark_every_eighth_measure_and_snap_to_the_nearest() {
        let overview = ChartOverview::build(&chart_with_bars().build(), 1000);
        let strong: Vec<_> = overview.bars.iter().filter(|b| b.strong).map(|b| b.measure).collect();
        assert_eq!(strong, vec![0, 8, 16]);
        assert_eq!(overview.snap_to_bar(2900), 2000);
        assert_eq!(overview.snap_to_bar(3100), 4000);
        assert_eq!(overview.snap_to_bar(3000), 2000, "ties go to the earlier bar");
        assert_eq!(overview.snap_to_bar(-500), 0);
        assert_eq!(overview.snap_to_bar(99_999), 38_000);
        assert_eq!(overview.snapped(2900, false), 2900);
        assert_eq!(overview.snapped(2900, true), 2000);

        let none = ChartOverview::build(&Chart::new(1, 120.0).tap(Lane::Key1, 100).build(), 1000);
        assert_eq!(none.snap_to_bar(1234), 1234);
    }

    #[test]
    fn long_notes_are_listed_and_dummies_are_not() {
        let overview = ChartOverview::build(&chart_with_bars().build(), 1000);
        assert_eq!(overview.long_notes, vec![LongSpan { start_ms: 3000, end_ms: 3500 }]);
    }

    #[test]
    fn bin_width_has_a_floor() {
        let overview = ChartOverview::build(&chart_with_bars().build(), 1);
        assert_eq!(overview.bin_ms, MIN_BIN_MS);
    }

    fn blend_plan(a: &Chart, b: &Chart) -> MixPlan {
        let mut plan = plan_for(&[a, b]);
        plan.tracks[0].out_ms = Some(10_000);
        plan.transitions[0].kind = TransitionType::Blend;
        plan.transitions[0].overlap_ms = 4000;
        plan.transitions[0].handoff_ms = 2000;
        plan
    }

    #[test]
    fn blocked_handoffs_match_what_the_compiler_refuses() {
        // a の LN は 7000-9000、b の LN は 1000-1500（次の曲の頭から）
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000).long(Lane::Key2, 7000, 9000);
        let b = Chart::new(2, 120.0).long(Lane::Key3, 1000, 1500).tap(Lane::Key1, 4000);
        let mut plan = blend_plan(&a, &b);
        let (ca, cb) = (a.build(), b.build());
        let (oa, ob) = (ChartOverview::build(&ca, 100), ChartOverview::build(&cb, 100));
        let ends = [10_000, content_end_ms(&cb) + 1];
        let layout = plan.layout(&ends);
        // 次の曲は set 6000 から。a の LN は set 7000-9000 → 次の曲の頭から 1001..=2999
        // b の LN は set 7000-7500 → 1001..=1500
        let blocked = handoff_blocked(&plan, &layout, 0, &oa, &ob);
        assert_eq!(blocked, vec![(1001, 2999)]);

        for handoff in 0..=4000_i64 {
            plan.transitions[0].handoff_ms = handoff;
            let refused = compile(&plan, &[a.build(), b.build()]).err().is_some_and(|issues| {
                issues.iter().any(|i| {
                    matches!(
                        i.kind,
                        IssueKind::LongNoteCrossesHandoff | IssueKind::LongNoteCrossesRange
                    )
                })
            });
            assert_eq!(refused, is_blocked(&blocked, handoff), "handoff {handoff}");
        }
    }

    #[test]
    fn blocked_handoffs_are_empty_without_a_blend() {
        let a = Chart::new(1, 120.0).long(Lane::Key2, 7000, 9000);
        let b = Chart::new(2, 120.0).tap(Lane::Key1, 4000);
        let mut plan = blend_plan(&a, &b);
        plan.transitions[0].kind = TransitionType::Cut;
        let (ca, cb) = (a.build(), b.build());
        let layout = plan.layout(&[10_000, 5000]);
        let blocked = handoff_blocked(
            &plan,
            &layout,
            0,
            &ChartOverview::build(&ca, 100),
            &ChartOverview::build(&cb, 100),
        );
        assert!(blocked.is_empty());
        assert!(
            handoff_blocked(
                &plan,
                &layout,
                5,
                &ChartOverview::build(&ca, 100),
                &ChartOverview::build(&cb, 100)
            )
            .is_empty()
        );
    }

    #[test]
    fn the_nearest_free_handoff_steps_out_of_a_blocked_range() {
        let blocked = vec![(1000, 3000)];
        assert_eq!(nearest_free_handoff(&blocked, 4000, 500), Some(500));
        assert_eq!(nearest_free_handoff(&blocked, 4000, 1200), Some(999));
        assert_eq!(nearest_free_handoff(&blocked, 4000, 2800), Some(3001));
        assert_eq!(nearest_free_handoff(&blocked, 4000, 9999), Some(4000));
        // 全部が塞がっているときは選べない
        assert_eq!(nearest_free_handoff(&[(0, 4000)], 4000, 100), None);
    }

    #[test]
    fn merge_joins_touching_ranges_and_clips_to_the_overlap() {
        assert_eq!(
            merge_ranges(vec![(-50, 10), (11, 20), (100, 90), (30, 500)], 0, 100),
            vec![(0, 20), (30, 100)]
        );
    }
}
