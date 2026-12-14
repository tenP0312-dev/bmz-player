//! 「確認が必要な点」の一覧。
//!
//! セットの形の検査（[`MixPlan::validate`]）、持っていない曲、使う区間が譜面の外にある曲、
//! 合成が見つけた問題（ロングノーツが切れる位置など）を、編集画面が並べやすい形に集める。
//! エラーが残る間は通しプレイを始めない。

use bmz_chart::model::PlayableChart;

use crate::compile::{compile, content_end_ms};
use crate::issue::{Issue, IssueKind};
use crate::plan::MixPlan;

/// 曲ごとの譜面の用意の状態。
#[derive(Debug, Clone, Copy)]
pub enum TrackSource<'a> {
    /// ライブラリに無い（または読めなかった）。
    Missing,
    /// まだ読み込んでいない。読み込めるまで、その曲の譜面を見る検査はしない。
    Pending,
    Loaded(&'a PlayableChart),
}

/// 一覧の項目をクリックしたときに開く場所。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// セットの設定。
    Set,
    Track(usize),
    Join(usize),
}

impl Focus {
    pub fn of(issue: &Issue) -> Self {
        match (issue.track, issue.join) {
            (Some(track), _) => Self::Track(track),
            (None, Some(join)) => Self::Join(join),
            (None, None) => Self::Set,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Review {
    /// エラー、警告の順。同じ重さの中では曲・つなぎの並び順。
    pub issues: Vec<Issue>,
    /// 全曲の譜面を読み込んで、合成まで確かめたか。
    pub complete: bool,
}

impl Review {
    pub fn errors(&self) -> impl Iterator<Item = &Issue> {
        self.issues.iter().filter(|i| i.is_error())
    }

    pub fn warnings(&self) -> impl Iterator<Item = &Issue> {
        self.issues.iter().filter(|i| !i.is_error())
    }

    pub fn error_count(&self) -> usize {
        self.errors().count()
    }

    pub fn warning_count(&self) -> usize {
        self.warnings().count()
    }

    /// 通しプレイ・試奏を始めてよいか。エラーが無く、合成まで確かめ終えていること。
    pub fn can_start(&self) -> bool {
        self.complete && self.error_count() == 0
    }

    /// 曲 `track` に関わる項目。
    pub fn for_track(&self, track: usize) -> impl Iterator<Item = &Issue> {
        self.issues.iter().filter(move |i| i.track == Some(track))
    }

    /// つなぎ `join` に関わる項目。
    pub fn for_join(&self, join: usize) -> impl Iterator<Item = &Issue> {
        self.issues.iter().filter(move |i| i.join == Some(join))
    }
}

/// `sources` は曲と同じ順。曲数と合わないときは、足りない曲を `Missing` として扱う。
pub fn review(plan: &MixPlan, sources: &[TrackSource<'_>]) -> Review {
    let mut issues = plan.validate();
    let shape_ok = !issues.iter().any(Issue::is_error);
    let source = |i: usize| sources.get(i).copied().unwrap_or(TrackSource::Missing);

    let mut all_loaded = true;
    for (i, track) in plan.tracks.iter().enumerate() {
        match source(i) {
            TrackSource::Missing => {
                all_loaded = false;
                issues.push(Issue::error(IssueKind::SongMissing).at_track(i));
            }
            TrackSource::Pending => all_loaded = false,
            TrackSource::Loaded(chart) => {
                let end = content_end_ms(chart);
                if track.in_ms >= end && end > 0 {
                    issues.push(
                        Issue::error(IssueKind::RangeOutsideChart {
                            in_ms: track.in_ms,
                            chart_end_ms: end,
                        })
                        .at_track(i),
                    );
                }
            }
        }
    }

    let mut complete = false;
    let no_range_error =
        !issues.iter().any(|i| matches!(i.kind, IssueKind::RangeOutsideChart { .. }));
    if shape_ok && all_loaded && no_range_error && !plan.tracks.is_empty() {
        let charts: Vec<PlayableChart> = (0..plan.tracks.len())
            .filter_map(|i| match source(i) {
                TrackSource::Loaded(chart) => Some(chart.clone()),
                _ => None,
            })
            .collect();
        match compile(plan, &charts) {
            Ok(mix) => {
                issues.extend(mix.warnings);
                complete = true;
            }
            Err(found) => {
                // 形の問題は上で拾い済み。合成が見つけたものだけを足す
                for issue in found {
                    if !issues.contains(&issue) {
                        issues.push(issue);
                    }
                }
                complete = true;
            }
        }
    }

    issues.sort_by_key(|issue| (!issue.is_error(), position(issue)));
    Review { issues, complete }
}

/// 時間軸の並び（セット、曲 0、つなぎ 0、曲 1 …）。
fn position(issue: &Issue) -> i64 {
    match (issue.track, issue.join) {
        (Some(track), _) => track as i64 * 2,
        (None, Some(join)) => join as i64 * 2 + 1,
        (None, None) => -1,
    }
}

#[cfg(test)]
mod tests {
    use bmz_core::lane::Lane;

    use super::*;
    use crate::issue::Severity;
    use crate::plan::TransitionType;
    use crate::testutil::{Chart, plan_for};

    fn blend_pair() -> (Chart, Chart, MixPlan) {
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000).long(Lane::Key2, 7000, 9000);
        let b = Chart::new(2, 120.0).tap(Lane::Key1, 4000);
        let mut plan = plan_for(&[&a, &b]);
        plan.tracks[0].out_ms = Some(10_000);
        plan.transitions[0].overlap_ms = 4000;
        plan.transitions[0].handoff_ms = 3500; // 次の曲は 6000 から。交代は 9500: LN の外
        (a, b, plan)
    }

    #[test]
    fn a_clean_set_can_start() {
        let (a, b, plan) = blend_pair();
        let (ca, cb) = (a.build(), b.build());
        let r = review(&plan, &[TrackSource::Loaded(&ca), TrackSource::Loaded(&cb)]);
        assert!(r.issues.is_empty(), "{:?}", r.issues);
        assert!(r.complete && r.can_start());
    }

    #[test]
    fn a_long_note_cut_by_the_handoff_points_at_the_song() {
        let (a, b, mut plan) = blend_pair();
        plan.transitions[0].handoff_ms = 2000; // 交代は 8000: LN 7000-9000 をまたぐ
        let (ca, cb) = (a.build(), b.build());
        let r = review(&plan, &[TrackSource::Loaded(&ca), TrackSource::Loaded(&cb)]);
        assert!(!r.can_start());
        let issue = r.errors().next().unwrap();
        assert_eq!(issue.kind, IssueKind::LongNoteCrossesHandoff);
        assert_eq!(Focus::of(issue), Focus::Track(0));
        assert_eq!(issue.set_time_ms, Some(7000));
        assert_eq!(r.for_track(0).count(), 1);
        assert_eq!(r.for_track(1).count(), 0);
        assert!(r.complete, "the review is complete even when it found errors");
    }

    #[test]
    fn missing_songs_are_errors_and_pending_ones_block_starting_without_an_error() {
        let (a, _, plan) = blend_pair();
        let ca = a.build();
        let r = review(&plan, &[TrackSource::Loaded(&ca), TrackSource::Missing]);
        assert_eq!(r.error_count(), 1);
        assert_eq!(r.issues[0].kind, IssueKind::SongMissing);
        assert_eq!(Focus::of(&r.issues[0]), Focus::Track(1));
        assert!(!r.can_start() && !r.complete);

        let r = review(&plan, &[TrackSource::Loaded(&ca), TrackSource::Pending]);
        assert_eq!(r.error_count(), 0);
        assert!(!r.complete && !r.can_start(), "not checked yet is not ready");

        // 曲数と合わない一覧は、足りない曲を持っていない曲として扱う
        let r = review(&plan, &[TrackSource::Loaded(&ca)]);
        assert!(r.errors().any(|i| i.kind == IssueKind::SongMissing && i.track == Some(1)));
    }

    #[test]
    fn shape_problems_come_first_and_stop_the_compile() {
        let (a, b, mut plan) = blend_pair();
        plan.tracks[1].gain_db = 99.0;
        plan.transitions[0].handoff_ms = 9_999;
        let (ca, cb) = (a.build(), b.build());
        let r = review(&plan, &[TrackSource::Loaded(&ca), TrackSource::Loaded(&cb)]);
        assert!(!r.complete && !r.can_start());
        let kinds: Vec<_> = r.issues.iter().map(|i| &i.kind).collect();
        assert!(kinds.iter().any(|k| matches!(k, IssueKind::GainOutOfRange { .. })));
        assert!(kinds.iter().any(|k| matches!(k, IssueKind::HandoffOutsideOverlap { .. })));
        // 曲 1 の音量 → つなぎ 0 の並び（曲 1 は位置 2、つなぎ 0 は位置 1）
        assert_eq!(Focus::of(&r.issues[0]), Focus::Join(0));
        assert_eq!(Focus::of(&r.issues[1]), Focus::Track(1));
    }

    #[test]
    fn a_range_that_starts_after_the_chart_ends_is_an_error() {
        let (a, b, mut plan) = blend_pair();
        plan.tracks[1].in_ms = 600_000;
        let (ca, cb) = (a.build(), b.build());
        let r = review(&plan, &[TrackSource::Loaded(&ca), TrackSource::Loaded(&cb)]);
        let issue = r.errors().next().unwrap();
        assert!(matches!(issue.kind, IssueKind::RangeOutsideChart { in_ms: 600_000, .. }));
        assert_eq!(issue.track, Some(1));
        assert!(!r.can_start());
    }

    #[test]
    fn warnings_do_not_block_and_sort_after_errors() {
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000);
        let mut b = Chart::new(2, 120.0).tap(Lane::Key1, 1000);
        b.rank = Some(bmz_chart::model::JudgeRankSpec {
            value: 80,
            kind: bmz_chart::model::JudgeRankKind::DefExRank,
        });
        let mut plan = plan_for(&[&a, &b]);
        plan.judge = crate::plan::JudgeRule::Average;
        plan.transitions[0].kind = TransitionType::Cut;
        let (ca, cb) = (a.build(), b.build());
        let r = review(&plan, &[TrackSource::Loaded(&ca), TrackSource::Loaded(&cb)]);
        assert!(r.warning_count() > 0, "{:?}", r.issues);
        assert!(r.issues.iter().all(|i| i.severity == Severity::Warning));
        assert!(r.can_start());

        let mut with_error = r.clone();
        with_error.issues.push(Issue::error(IssueKind::EmptySet));
        with_error.issues.sort_by_key(|i| (!i.is_error(), position(i)));
        assert!(with_error.issues[0].is_error());
    }

    #[test]
    fn an_empty_set_reports_itself() {
        let plan = MixPlan::new("a", bmz_core::lane::KeyMode::K7);
        let r = review(&plan, &[]);
        assert_eq!(r.issues.len(), 1);
        assert_eq!(r.issues[0].kind, IssueKind::EmptySet);
        assert_eq!(Focus::of(&r.issues[0]), Focus::Set);
        assert!(!r.can_start());
    }
}
