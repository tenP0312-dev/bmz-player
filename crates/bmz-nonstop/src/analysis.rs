//! おまかせ生成が使う、譜面1本の事実（ノーツの位置・密度・小節線・テンポ・ロングノーツ）。
//!
//! 譜面そのものから取る（音声のモデルは使わない）。編集画面の概観（[`crate::overview`]）は
//! 描画用の区切りを持つが、こちらは生成が「どこで曲を切るか・どれだけ難しいか」を決める
//! ための値だけを持つ。読み込み済みの `PlayableChart` から作る。

use bmz_chart::model::{NoteKind, PlayableChart, TimingEventKind};

use crate::compile::content_end_ms;

const US_PER_MS: i64 = 1000;
/// 最大密度を数える窓（ms）。
pub const PEAK_WINDOW_MS: i64 = 1000;
/// 平均密度の分母にする最短の長さ（ms）。短い譜面の平均が跳ね上がらないようにする。
const MIN_DENSITY_SPAN_MS: i64 = 1000;
/// BPM の同一視（この差までは同じテンポ）。
const BPM_EPS: f64 = 0.01;

#[derive(Debug, Clone, PartialEq)]
pub struct TrackAnalysis {
    /// 音・ノーツ・BGA のどれかがある最後の時刻（ms）。
    pub length_ms: i64,
    /// 最初の叩くノーツ（ms）。ノーツが無いときは 0。
    pub first_note_ms: i64,
    /// 最後の叩くノーツ（ロングノーツの終点を含む、ms）。ノーツが無いときは 0。
    pub last_note_ms: i64,
    /// 叩くノーツの数（ロングノーツは始点で 1）。
    pub total_notes: usize,
    /// 最初のノーツの時点のテンポ。
    pub start_bpm: f64,
    /// 最後のノーツの時点のテンポ。
    pub end_bpm: f64,
    /// 一番長く鳴っていたテンポ。
    pub main_bpm: f64,
    /// テンポが一定で、STOP も無い。
    pub steady_tempo: bool,
    pub has_stops: bool,
    /// 小節線の時刻（ms、昇順）。
    pub bars: Vec<i64>,
    /// 叩くノーツの時刻（ms、昇順。ロングノーツは始点）。
    note_times: Vec<i64>,
    /// 叩くノーツの時刻（終点を含む、昇順）。「最後のノーツ」を引くのに使う。
    heard_times: Vec<i64>,
    /// 叩くロングノーツ（ダミーを除く）。始点の昇順。
    long_spans: Vec<(i64, i64)>,
}

impl TrackAnalysis {
    pub fn of(chart: &PlayableChart) -> Self {
        let length_ms = content_end_ms(chart).max(0);
        let mut note_times = Vec::new();
        let mut heard_times = Vec::new();
        for note in chart.lane_notes.iter().flatten() {
            let ms = note.time.0.div_euclid(US_PER_MS);
            match note.kind {
                NoteKind::Tap | NoteKind::LongStart => {
                    note_times.push(ms);
                    heard_times.push(ms);
                }
                NoteKind::LongEnd => heard_times.push(ms),
                _ => {}
            }
        }
        note_times.sort_unstable();
        heard_times.sort_unstable();
        let starts = chart.long_note_starts();
        let mut long_spans: Vec<(i64, i64)> = chart
            .long_notes
            .iter()
            .filter(|pair| !starts.is_dummy(pair))
            .map(|pair| {
                (pair.start_time.0.div_euclid(US_PER_MS), pair.end_time.0.div_euclid(US_PER_MS))
            })
            .collect();
        long_spans.sort_unstable();
        let mut bars: Vec<i64> =
            chart.bar_lines.iter().map(|bar| bar.time.0.div_euclid(US_PER_MS)).collect();
        bars.sort_unstable();
        bars.dedup();

        let first_note_ms = heard_times.first().copied().unwrap_or(0);
        let last_note_ms = heard_times.last().copied().unwrap_or(0);
        let tempo = Tempo::of(chart, length_ms);
        Self {
            length_ms,
            first_note_ms,
            last_note_ms,
            total_notes: note_times.len(),
            start_bpm: tempo.bpm_at(first_note_ms),
            end_bpm: tempo.bpm_at(last_note_ms),
            main_bpm: tempo.main(),
            steady_tempo: tempo.steady(),
            has_stops: tempo.has_stops,
            bars,
            note_times,
            heard_times,
            long_spans,
        }
    }

    /// 最初のノーツから最後のノーツまでの 1 秒あたりのノーツ数。
    pub fn average_density(&self) -> f64 {
        if self.total_notes == 0 {
            return 0.0;
        }
        let span = (self.last_note_ms - self.first_note_ms).max(MIN_DENSITY_SPAN_MS);
        self.total_notes as f64 * 1000.0 / span as f64
    }

    /// 任意の 1 秒（[`PEAK_WINDOW_MS`]）に入る叩くノーツ数の最大。
    pub fn peak_density(&self) -> f64 {
        let mut best = 0_usize;
        let mut lo = 0_usize;
        for hi in 0..self.note_times.len() {
            while self.note_times[hi] - self.note_times[lo] >= PEAK_WINDOW_MS {
                lo += 1;
            }
            best = best.max(hi - lo + 1);
        }
        best as f64 * 1000.0 / PEAK_WINDOW_MS as f64
    }

    /// `[from_ms, to_ms)` の叩くノーツ数。
    pub fn notes_between(&self, from_ms: i64, to_ms: i64) -> usize {
        if to_ms <= from_ms {
            return 0;
        }
        let lo = self.note_times.partition_point(|t| *t < from_ms);
        let hi = self.note_times.partition_point(|t| *t < to_ms);
        hi - lo
    }

    /// `[from_ms, to_ms)` の 1 秒あたりのノーツ数。
    pub fn density_between(&self, from_ms: i64, to_ms: i64) -> f64 {
        let span = to_ms - from_ms;
        if span <= 0 {
            0.0
        } else {
            self.notes_between(from_ms, to_ms) as f64 * 1000.0 / span as f64
        }
    }

    /// `ms` を長さのうちに持つ（始点が `ms` より前で、終点が `ms` 以後）ロングノーツがあるか。
    pub fn long_note_across(&self, ms: i64) -> bool {
        self.long_spans.iter().any(|(s, e)| *s < ms && *e >= ms)
    }

    /// `ms` 以後で最初の小節線。無ければ `None`。
    pub fn bar_at_or_after(&self, ms: i64) -> Option<i64> {
        let at = self.bars.partition_point(|b| *b < ms);
        self.bars.get(at).copied()
    }

    /// `ms` 以前で最後の小節線。無ければ `None`。
    pub fn bar_at_or_before(&self, ms: i64) -> Option<i64> {
        let at = self.bars.partition_point(|b| *b <= ms);
        at.checked_sub(1).and_then(|i| self.bars.get(i)).copied()
    }

    /// `ms` より後の最初の小節線（`ms` ちょうどは含めない）。
    pub fn bar_after(&self, ms: i64) -> Option<i64> {
        let at = self.bars.partition_point(|b| *b <= ms);
        self.bars.get(at).copied()
    }

    /// 最後のノーツ（ロングノーツの終点を含む）の次の小節線。小節線が無ければ最後のノーツの
    /// 少し後（`fallback_ms`）。カット・フェードで前の曲を止める位置。
    pub fn out_point_after_last_note(&self, fallback_ms: i64) -> i64 {
        if self.heard_times.is_empty() {
            return self.length_ms;
        }
        self.bar_after(self.last_note_ms).unwrap_or(self.last_note_ms + fallback_ms)
    }

    /// 最初のノーツがある小節の頭。小節線が無ければ最初のノーツの時刻。カット・フェードで
    /// 次の曲を始める位置。
    pub fn in_point_before_first_note(&self) -> i64 {
        if self.heard_times.is_empty() {
            return 0;
        }
        self.bar_at_or_before(self.first_note_ms).unwrap_or(self.first_note_ms).max(0)
    }

    /// `ms` の前後 `radius_ms` に叩くノーツが 1 つでもあるか（静かな箇所を避けるのに使う）。
    pub fn has_notes_near(&self, ms: i64, radius_ms: i64) -> bool {
        self.notes_between(ms - radius_ms, ms + radius_ms) > 0
    }

    /// テンポを比べるときの代表値（主なテンポ。無ければ最初のノーツの時点）。
    pub fn bpm_hint(&self) -> f64 {
        if self.main_bpm > 0.0 { self.main_bpm } else { self.start_bpm }
    }
}

/// 譜面のテンポの経過（BPM 変化と STOP）。
struct Tempo {
    initial: f64,
    /// `(開始 ms, BPM)` の昇順。
    changes: Vec<(i64, f64)>,
    /// `(BPM, 長さ ms)`。
    spans: Vec<(f64, i64)>,
    has_stops: bool,
}

impl Tempo {
    fn of(chart: &PlayableChart, length_ms: i64) -> Self {
        let initial =
            if chart.metadata.initial_bpm > 0.0 { chart.metadata.initial_bpm } else { 120.0 };
        let mut events: Vec<_> = chart.timing_events.iter().collect();
        events.sort_by_key(|e| (e.time.0, e.tick.0));
        let mut changes: Vec<(i64, f64)> = Vec::new();
        let mut has_stops = false;
        for event in events {
            let ms = event.time.0.div_euclid(US_PER_MS);
            match event.kind {
                TimingEventKind::BpmChange { bpm } if bpm > 0.0 => changes.push((ms, bpm)),
                TimingEventKind::Stop { duration_us } if duration_us > 0 => has_stops = true,
                _ => {}
            }
        }
        let mut spans: Vec<(f64, i64)> = Vec::new();
        let (mut bpm, mut since) = (initial, 0_i64);
        for (ms, next) in &changes {
            spans.push((bpm, (*ms - since).max(0)));
            bpm = *next;
            since = *ms;
        }
        spans.push((bpm, (length_ms - since).max(0)));
        Self { initial, changes, spans, has_stops }
    }

    fn bpm_at(&self, ms: i64) -> f64 {
        let at = self.changes.partition_point(|(t, _)| *t <= ms);
        at.checked_sub(1).map(|i| self.changes[i].1).unwrap_or(self.initial)
    }

    /// 一番長く続いたテンポ（同じ長さなら先のもの）。
    fn main(&self) -> f64 {
        let mut totals: Vec<(f64, i64)> = Vec::new();
        for (bpm, len) in &self.spans {
            match totals.iter_mut().find(|(b, _)| (*b - *bpm).abs() < BPM_EPS) {
                Some(slot) => slot.1 += len,
                None => totals.push((*bpm, *len)),
            }
        }
        let mut best = (self.initial, -1_i64);
        for (bpm, len) in totals {
            if len > best.1 {
                best = (bpm, len);
            }
        }
        best.0
    }

    fn steady(&self) -> bool {
        !self.has_stops && self.changes.iter().all(|(_, bpm)| (*bpm - self.initial).abs() < BPM_EPS)
    }
}

#[cfg(test)]
mod tests {
    use bmz_core::lane::Lane;

    use super::*;
    use crate::testutil::{Chart, Ev};

    fn bars(c: Chart, every: i64, until: i64) -> Chart {
        let mut c = c;
        let mut t = 0;
        while t <= until {
            c.bars.push(t);
            t += every;
        }
        c
    }

    #[test]
    fn counts_notes_and_finds_first_and_last_including_long_end() {
        let chart = Chart::new(1, 120.0)
            .tap(Lane::Key1, 1000)
            .tap(Lane::Key2, 2000)
            .long(Lane::Key3, 3000, 5000)
            .build();
        let a = TrackAnalysis::of(&chart);
        assert_eq!(a.total_notes, 3);
        assert_eq!(a.first_note_ms, 1000);
        assert_eq!(a.last_note_ms, 5000, "終点も最後のノーツに数える");
    }

    #[test]
    fn density_averages_between_first_and_last_note() {
        let mut c = Chart::new(1, 120.0);
        for i in 0..11 {
            c = c.tap(Lane::Key1, 1000 + i * 100);
        }
        let a = TrackAnalysis::of(&c.build());
        // 11 ノーツ / 1.0 秒
        assert!((a.average_density() - 11.0).abs() < 1e-9);
        // 窓は半開区間 [t, t+1000)。1000..=2000 の 11 個のうち 1 秒に入るのは 10 個
        assert!((a.peak_density() - 10.0).abs() < 1e-9);
    }

    #[test]
    fn peak_density_finds_the_busiest_second() {
        let mut c = Chart::new(1, 120.0).tap(Lane::Key1, 0).tap(Lane::Key1, 5000);
        for i in 0..8 {
            c = c.tap(Lane::Key2, 20_000 + i * 50);
        }
        let a = TrackAnalysis::of(&c.build());
        assert!((a.peak_density() - 8.0).abs() < 1e-9);
        assert!(a.peak_density() > a.average_density());
    }

    #[test]
    fn empty_chart_has_zero_density_and_no_panic() {
        let a = TrackAnalysis::of(&Chart::new(1, 150.0).build());
        assert_eq!(a.total_notes, 0);
        assert_eq!(a.average_density(), 0.0);
        assert_eq!(a.peak_density(), 0.0);
        assert_eq!(a.out_point_after_last_note(500), a.length_ms);
        assert_eq!(a.in_point_before_first_note(), 0);
    }

    #[test]
    fn tempo_is_steady_for_a_flat_chart_and_not_with_changes_or_stops() {
        let flat = TrackAnalysis::of(&Chart::new(1, 150.0).tap(Lane::Key1, 1000).build());
        assert!(flat.steady_tempo && !flat.has_stops);
        assert_eq!(flat.main_bpm, 150.0);

        let mut changed = Chart::new(2, 100.0).tap(Lane::Key1, 1000).tap(Lane::Key1, 9000);
        changed.events.push((4000, Ev::Bpm(200.0)));
        let a = TrackAnalysis::of(&changed.build());
        assert!(!a.steady_tempo);
        assert_eq!(a.start_bpm, 100.0);
        assert_eq!(a.end_bpm, 200.0);
        // 100BPM は 0..4000、200BPM は 4000..9000（長さは最後の音まで）
        assert_eq!(a.main_bpm, 200.0);

        let mut stopped = Chart::new(3, 120.0).tap(Lane::Key1, 1000);
        stopped.events.push((500, Ev::Stop(300)));
        let s = TrackAnalysis::of(&stopped.build());
        assert!(s.has_stops && !s.steady_tempo);
    }

    #[test]
    fn long_note_across_is_true_only_strictly_inside_the_span() {
        let a = TrackAnalysis::of(&Chart::new(1, 120.0).long(Lane::Key1, 1000, 2000).build());
        assert!(!a.long_note_across(1000));
        assert!(a.long_note_across(1500));
        assert!(a.long_note_across(2000));
        assert!(!a.long_note_across(2001));
    }

    #[test]
    fn bar_lookups() {
        let a = TrackAnalysis::of(
            &bars(Chart::new(1, 120.0).tap(Lane::Key1, 3100), 2000, 8000).build(),
        );
        assert_eq!(a.bar_at_or_before(3100), Some(2000));
        assert_eq!(a.bar_at_or_after(3100), Some(4000));
        assert_eq!(a.bar_at_or_after(4000), Some(4000));
        assert_eq!(a.bar_after(4000), Some(6000), "ちょうどの小節線は含めない");
        assert_eq!(a.bar_at_or_before(-1), None);
        assert_eq!(a.bar_after(9000), None);
    }

    #[test]
    fn out_and_in_points_follow_the_last_and_first_note() {
        let chart = bars(
            Chart::new(1, 120.0).tap(Lane::Key1, 4100).tap(Lane::Key1, 9000).long(
                Lane::Key2,
                10_000,
                11_500,
            ),
            2000,
            16_000,
        )
        .build();
        let a = TrackAnalysis::of(&chart);
        assert_eq!(a.in_point_before_first_note(), 4000, "最初のノーツがある小節の頭");
        assert_eq!(a.out_point_after_last_note(500), 12_000, "終点の次の小節線");
        // 最後のノーツがちょうど小節線の上にあるときは、その次の小節線
        let on_bar = bars(Chart::new(2, 120.0).tap(Lane::Key1, 4000), 2000, 10_000).build();
        assert_eq!(TrackAnalysis::of(&on_bar).out_point_after_last_note(500), 6000);
        // 小節線が無い譜面は、最後のノーツの少し後
        let none = Chart::new(3, 120.0).tap(Lane::Key1, 4000).build();
        assert_eq!(TrackAnalysis::of(&none).out_point_after_last_note(500), 4500);
    }

    #[test]
    fn density_between_and_notes_between_are_half_open() {
        let c =
            Chart::new(1, 120.0).tap(Lane::Key1, 1000).tap(Lane::Key1, 2000).tap(Lane::Key1, 3000);
        let a = TrackAnalysis::of(&c.build());
        assert_eq!(a.notes_between(1000, 3000), 2);
        assert_eq!(a.notes_between(3000, 1000), 0);
        assert!((a.density_between(0, 4000) - 0.75).abs() < 1e-9);
        assert!(a.has_notes_near(2500, 600));
        assert!(!a.has_notes_near(10_000, 600));
    }
}
