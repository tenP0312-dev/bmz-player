//! ナントカマニアの判定幅・相手の選び方・長いノーツ。

use super::*;
use crate::judge::window::nantoka_mania_judge_windows;

fn engine(key_mode: RuleKeyMode) -> JudgeEngine {
    JudgeEngine::new_with_window_set_algorithm_and_keymode(
        nantoka_mania_judge_windows(),
        RuleMode::NantokaMania,
        JudgeAlgorithm::Duration,
        key_mode,
    )
}

fn taps(lane: Lane, times: &[i64]) -> PlayableChart {
    let mut chart = chart_with_lane_tap(lane, TimeUs(times[0]));
    chart.lane_notes[lane.index()] = times
        .iter()
        .enumerate()
        .map(|(index, &time)| NoteEvent {
            id: NoteId(index as u32 + 1),
            lane,
            kind: NoteKind::Tap,
            tick: Default::default(),
            sub_tick: 0,
            time: TimeUs(time),
            sound: None,
            layered_sounds: Vec::new(),
            damage: None,
        })
        .collect();
    chart.total_notes = times.len() as u32;
    chart.end_time = TimeUs(*times.last().unwrap());
    chart
}

fn long(lane: Lane, mode: LongNoteMode, start: i64, end: i64) -> PlayableChart {
    let mut chart = chart_with_lane_long_start(lane, TimeUs(start), TimeUs(end));
    chart.metadata.long_note_mode = mode;
    chart.total_notes = 1;
    chart.end_time = TimeUs(end);
    chart
}

fn judges(outcome: &JudgeOutcome) -> Vec<(Option<u32>, Judge)> {
    outcome.events.iter().map(|e| (e.note_id.map(|id| id.0), e.judge)).collect()
}

/// `delta`（入力 − ノーツ）で 1 回だけ押したときの判定。
fn press_delta(lane: Lane, note_time: i64, delta: i64) -> Option<Judge> {
    let chart = taps(lane, &[note_time]);
    let mut engine = engine(RuleKeyMode::K7);
    let outcome = engine.process_input(&chart, press_lane_at(lane, TimeUs(note_time + delta)));
    outcome.events.first().map(|e| e.judge)
}

#[test]
fn window_edges_are_the_same_for_every_note_time() {
    use Judge::{Bad, EmptyPoor, Good, Great, PGreat};
    let keys: &[(i64, Option<Judge>)] = &[
        (0, Some(PGreat)),
        (-16_667, Some(PGreat)),
        (16_667, Some(PGreat)),
        (-16_668, Some(Great)),
        (16_668, Some(Great)),
        (-33_333, Some(Great)),
        (33_333, Some(Great)),
        (-33_334, Some(Good)),
        (33_334, Some(Good)),
        (-116_667, Some(Good)),
        (116_667, Some(Good)),
        (-116_668, Some(Bad)),
        (116_668, Some(Bad)),
        (-283_333, Some(Bad)),
        (-283_334, Some(EmptyPoor)),
        (-350_000, Some(EmptyPoor)),
        (-350_001, None),
        (250_000, Some(Bad)),
        (250_001, None),
    ];
    let scratch: &[(i64, Option<Judge>)] = &[
        (-16_667, Some(PGreat)),
        (16_668, Some(Great)),
        (-66_667, Some(Great)),
        (66_668, Some(Good)),
        (-150_000, Some(Good)),
        (150_000, Some(Good)),
        (-150_001, Some(Bad)),
        (150_001, Some(Bad)),
        (-316_667, Some(Bad)),
        (-316_668, Some(EmptyPoor)),
        (-350_001, None),
        (250_000, Some(Bad)),
        (250_001, None),
    ];
    // 16.667 ms の刻みからずれた時刻でも、幅は変わらない。
    for note_time in (0..40).map(|i| 5_000_000 + i * 1_001) {
        for &(delta, expected) in keys {
            assert_eq!(press_delta(Lane::Key1, note_time, delta), expected, "{note_time} {delta}");
        }
        for &(delta, expected) in scratch {
            let judge = press_delta(Lane::Scratch, note_time, delta);
            assert_eq!(judge, expected, "scratch {note_time} {delta}");
        }
    }
}

#[test]
fn a_press_takes_the_nearest_unjudged_note_and_newer_on_a_tie() {
    // 縦連の中点は新しい方。
    let chart = taps(Lane::Key1, &[1_000_000, 1_200_000]);
    let mut engine_a = engine(RuleKeyMode::K7);
    let outcome = engine_a.process_input(&chart, press_at(TimeUs(1_100_000)));
    assert_eq!(judges(&outcome), [(Some(2), Judge::Good)]);
    // 1 µs だけ古い方へ寄れば古い方。
    let mut engine_b = engine(RuleKeyMode::K7);
    let outcome = engine_b.process_input(&chart, press_at(TimeUs(1_099_999)));
    assert_eq!(judges(&outcome), [(Some(1), Judge::Good)]);
}

#[test]
fn a_press_consumes_one_note_and_only_judged_notes_give_empty_poor() {
    // 早い BAD も消費し、BAD の幅の中のほかのノーツは巻き込まない。
    let chart = taps(Lane::Key1, &[1_000_000, 1_100_000]);
    let mut engine = engine(RuleKeyMode::K7);
    let outcome = engine.process_input(&chart, press_at(TimeUs(800_000)));
    assert_eq!(judges(&outcome), [(Some(1), Judge::Bad)]);
    assert_eq!(engine.core.judged_notes.len(), 1);
    engine.process_input(&chart, release_at(TimeUs(810_000)));
    // 2 つ目が残っているので、次の押下は 2 つ目。
    let outcome = engine.process_input(&chart, press_at(TimeUs(1_090_000)));
    assert_eq!(judges(&outcome), [(Some(2), Judge::PGreat)]);
    engine.process_input(&chart, release_at(TimeUs(1_095_000)));
    // 未判定が無く、判定済みが範囲にある。
    let outcome = engine.process_input(&chart, press_at(TimeUs(1_200_000)));
    assert_eq!(judges(&outcome), [(None, Judge::EmptyPoor)]);
    engine.process_input(&chart, release_at(TimeUs(1_210_000)));
    // 範囲の外は何も起きない。
    assert!(engine.process_input(&chart, press_at(TimeUs(1_350_001))).events.is_empty());
}

#[test]
fn an_unjudged_note_is_preferred_over_a_nearer_judged_note() {
    let chart = taps(Lane::Key1, &[1_000_000, 1_340_000]);
    let mut engine = engine(RuleKeyMode::K7);
    engine.process_input(&chart, press_at(TimeUs(1_000_000)));
    engine.process_input(&chart, release_at(TimeUs(1_001_000)));
    // 判定済みの方が近いが、未判定のノーツ（340 ms 先）を見て空 POOR にする。
    let outcome = engine.process_input(&chart, press_at(TimeUs(1_010_000)));
    assert_eq!(judges(&outcome), [(None, Judge::EmptyPoor)]);
    assert_eq!(engine.core.judged_notes.len(), 1);
}

#[test]
fn a_miss_is_due_just_after_250_ms() {
    let chart = taps(Lane::Key1, &[1_000_000]);
    let mut engine = engine(RuleKeyMode::K7);
    assert!(engine.process_misses(&chart, TimeUs(1_250_000)).events.is_empty());
    let outcome = engine.process_misses(&chart, TimeUs(1_250_001));
    assert_eq!(judges(&outcome), [(Some(1), Judge::Poor)]);
}

#[test]
fn a_cn_with_a_bad_or_missed_head_is_judged_only_once() {
    for head in [Some(-200_000), Some(200_000), None] {
        let chart = long(Lane::Key1, LongNoteMode::Cn, 1_000_000, 2_000_000);
        let mut engine = engine(RuleKeyMode::K7);
        let outcome = match head {
            Some(delta) => engine.process_input(&chart, press_at(TimeUs(1_000_000 + delta))),
            None => engine.process_misses(&chart, TimeUs(1_250_001)),
        };
        let expected = if head.is_some() { Judge::Bad } else { Judge::Poor };
        assert_eq!(judges(&outcome), [(Some(1), expected)], "{head:?}");
        assert_eq!(outcome.unjudged_ends.len(), 1, "{head:?}");
        assert!(engine.core.lanes[Lane::Key1.index()].active_long.is_none());
        assert!(engine.process_input(&chart, release_at(TimeUs(2_000_000))).events.is_empty());
        assert!(engine.process_misses(&chart, TimeUs(3_000_000)).events.is_empty());
        assert!(engine.is_exhausted(&chart));
    }
}

#[test]
fn a_cn_release_is_pgreat_in_good_bad_in_bad_and_poor_before() {
    for (lane, delta, expected) in [
        (Lane::Key1, -116_667, Judge::PGreat),
        (Lane::Key1, -116_668, Judge::Bad),
        (Lane::Key1, -283_333, Judge::Bad),
        (Lane::Key1, -283_334, Judge::Poor),
        (Lane::Key1, 116_667, Judge::PGreat),
        (Lane::Key1, 116_668, Judge::Bad),
        (Lane::Key1, 250_000, Judge::Bad),
        (Lane::Scratch, -150_000, Judge::PGreat),
        (Lane::Scratch, -150_001, Judge::Bad),
        (Lane::Scratch, -316_667, Judge::Bad),
        (Lane::Scratch, -316_668, Judge::Poor),
    ] {
        let chart = long(lane, LongNoteMode::Cn, 1_000_000, 2_000_000);
        let mut engine = engine(RuleKeyMode::K7);
        // GOOD の始点から保持を始める。
        let outcome = engine.process_input(&chart, press_lane_at(lane, TimeUs(1_100_000)));
        assert_eq!(judges(&outcome), [(Some(1), Judge::Good)]);
        let release = release_lane_at(lane, TimeUs(2_000_000 + delta));
        let outcome = engine.process_input(&chart, release);
        assert_eq!(judges(&outcome), [(Some(2), expected)], "{lane:?} {delta}");
    }
}

#[test]
fn a_held_cn_is_poor_250_ms_after_the_end() {
    let chart = long(Lane::Key1, LongNoteMode::Cn, 1_000_000, 2_000_000);
    let mut engine = engine(RuleKeyMode::K7);
    engine.process_input(&chart, press_at(TimeUs(1_000_000)));
    assert!(engine.process_misses(&chart, TimeUs(2_250_000)).events.is_empty());
    let outcome = engine.process_misses(&chart, TimeUs(2_250_001));
    assert_eq!(judges(&outcome), [(Some(2), Judge::Poor)]);
}

#[test]
fn ln_and_hln_follow_the_dx_processing_with_the_new_widths() {
    for mode in [LongNoteMode::Ln, LongNoteMode::Hln] {
        // 始点の遅い側は GOOD まで。
        let chart = long(Lane::Key1, mode, 1_000_000, 2_000_000);
        let mut late = engine(RuleKeyMode::K7);
        let outcome = late.process_input(&chart, press_at(TimeUs(1_116_668)));
        assert!(outcome.events.iter().all(|e| !e.affects_score), "{mode:?}");
        // GOOD 以内の離しは始点の判定を保つ。
        let mut held = engine(RuleKeyMode::K7);
        held.process_input(&chart, press_at(TimeUs(1_000_000)));
        let mut outcome = held.process_input(&chart, release_at(TimeUs(2_000_000 - 116_667)));
        append_outcome(&mut outcome, held.process_misses(&chart, TimeUs(2_300_000)));
        let scored: Vec<_> = outcome.events.iter().filter(|e| e.affects_score).collect();
        assert_eq!(scored.len(), 1, "{mode:?}");
        assert_eq!(scored[0].judge, Judge::PGreat, "{mode:?}");
        // それより早い離しは BAD。
        let mut early = engine(RuleKeyMode::K7);
        early.process_input(&chart, press_at(TimeUs(1_000_000)));
        let mut outcome = early.process_input(&chart, release_at(TimeUs(2_000_000 - 116_668)));
        append_outcome(&mut outcome, early.process_misses(&chart, TimeUs(2_300_000)));
        let scored: Vec<_> = outcome.events.iter().filter(|e| e.affects_score).collect();
        assert_eq!(scored.len(), 1, "{mode:?}");
        assert_eq!(scored[0].judge, Judge::Bad, "{mode:?}");
    }
}

#[test]
fn nine_keys_judge_as_dx_pop() {
    let chart = taps(Lane::Key1, &[1_000_000, 1_100_000]);
    let windows = crate::judge::window::judge_windows_for_keymode_and_rule_mode(
        RuleKeyMode::K9,
        RuleMode::NantokaMania,
    );
    assert_eq!(windows, crate::judge::window::dx_pop_judge_windows());
    let run = |rule| {
        let mut engine = JudgeEngine::new_with_window_set_algorithm_and_keymode(
            windows,
            rule,
            JudgeAlgorithm::Combo,
            RuleKeyMode::K9,
        );
        let mut outcome = engine.process_input(&chart, press_at(TimeUs(830_000)));
        append_outcome(&mut outcome, engine.process_misses(&chart, TimeUs(2_000_000)));
        (judges(&outcome), engine.rule_mode(), engine.uses_nantoka_mania_long_notes())
    };
    let (dx, ..) = run(RuleMode::Dx);
    let (new, mode, long_notes) = run(RuleMode::NantokaMania);
    assert_eq!(new, dx);
    assert_eq!(mode, RuleMode::NantokaMania);
    assert!(!long_notes);
}
