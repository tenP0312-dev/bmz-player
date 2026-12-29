//! ナントカマニアの HCN の格子と、ゲージ。

use bmz_chart::model::{LongNoteMode, NoteKind, PlayableChart};
use bmz_core::lane::KeyMode;

use super::rule_golden::{
    KeysBackend, advance_at, long_pair, note, scenario_chart, session_with_chart,
};
use super::*;

/// Key1 に 1.0 s から 3.0 s の HCN。回復量を小さくするため、後ろの Key2 に通常ノートを 698 個
/// 置いて総判定数を 700 にする（回復は 28 単位）。
fn hcn_chart() -> PlayableChart {
    let mut chart = scenario_chart(KeyMode::K7, None);
    chart.lane_notes = std::array::from_fn(|_| Vec::new());
    chart.lane_notes[Lane::Key1.index()] = vec![
        note(1, Lane::Key1, NoteKind::LongStart, 1_000_000, None),
        note(2, Lane::Key1, NoteKind::LongEnd, 3_000_000, None),
    ];
    chart.lane_notes[Lane::Key2.index()] = (0..698)
        .map(|i| note(10 + i, Lane::Key2, NoteKind::Tap, 20_000_000 + i64::from(i) * 1_000, None))
        .collect();
    chart.long_notes = vec![long_pair(Lane::Key1, LongNoteMode::Hcn, 1, 2, 1_000_000, 3_000_000)];
    chart.total_notes =
        chart.lane_notes.iter().flatten().filter(|note| note.kind.is_scored_head()).count() as u32;
    chart.end_time = TimeUs(21_000_000);
    chart
}

/// `inputs`（時刻, 押す=true）を流し、`step` ごとにも進めて、最後は 3.5 s まで進める。
fn play(inputs: &[(i64, bool)], step: Option<i64>) -> GameSession {
    let (mut session, backend) =
        session_with_chart(RuleMode::NantokaMania, KeyMode::K7, hcn_chart());
    assert_eq!(session.scored_total_notes, 700);
    let mut audio = TestAudio::default();
    let mut times: Vec<i64> = inputs.iter().map(|&(time, _)| time).collect();
    if let Some(step) = step {
        times.extend((0..).map(|i| i * step).take_while(|&t| t < 3_500_000));
    }
    times.push(3_500_000);
    times.sort_unstable();
    times.dedup();
    for time in times {
        push_inputs(&backend, inputs, time);
        advance_at(&mut session, &mut audio, time);
    }
    session
}

fn push_inputs(backend: &KeysBackend, inputs: &[(i64, bool)], time: i64) {
    for &(_, press) in inputs.iter().filter(|(at, _)| *at == time) {
        backend.push("A", if press { InputKind::Press } else { InputKind::Release });
    }
}

fn units(session: &GameSession) -> i32 {
    (session.gauge.current().value * 50.0).round() as i32
}

/// (PGREAT, BAD, 見逃しなどの POOR, 空 POOR)
fn counts(session: &GameSession) -> (u32, u32, u32, u32) {
    let judges = &session.score.judges;
    (
        judges.fast_pgreat + judges.slow_pgreat,
        judges.fast_bad + judges.slow_bad,
        judges.fast_poor + judges.slow_poor,
        judges.fast_empty_poor + judges.slow_empty_poor,
    )
}

#[test]
fn a_held_hcn_recovers_on_the_absolute_grid() {
    // 1.0 s から 3.0 s の前までの格子は k = 8..=22（k = 15 の 2.0 s を含む）の 15 個。
    let session = play(&[(1_000_000, true), (3_000_000, false)], None);
    assert_eq!(counts(&session), (2, 0, 0, 0));
    assert_eq!(units(&session), 1100 + 28 * (2 + 15));
    assert_eq!(session.score.past_notes, 2);
    assert_eq!(session.score.combo, 2);
}

#[test]
fn a_released_hcn_drains_as_empty_poor_and_a_repress_recovers_without_judgement() {
    // 1.5 s で離して終端は POOR。2.0 s（格子の上）で押し直す。
    let inputs = [(1_000_000, true), (1_500_000, false), (2_000_000, true)];
    let session = play(&inputs, None);
    assert_eq!(counts(&session), (1, 0, 1, 3));
    // 回復 4（k = 8..=11）、空 POOR 3（k = 12..=14）、回復 8（k = 15..=22）。
    assert_eq!(units(&session), 1100 + 28 - 300 + 28 * 4 - 100 * 3 + 28 * 8);
    assert_eq!(session.score.past_notes, 2);
}

#[test]
fn an_hcn_with_a_bad_head_drains_once_and_then_follows_the_key() {
    // 始点から 200 ms 遅れ（BAD）。格子の 1.2 s ちょうどは、押していても空 POOR と同じ。
    let session = play(&[(1_200_000, true), (3_000_000, false)], None);
    assert_eq!(counts(&session), (0, 1, 0, 1));
    assert_eq!(units(&session), 1100 - 100 - 100 + 28 * 13);
    assert_eq!(session.score.past_notes, 2, "the tail is processed without a judgement");
}

#[test]
fn a_missed_hcn_head_has_no_tail_judgement_and_keeps_the_grid() {
    let session = play(&[], None);
    // 見逃しは 1.25 s の後。格子は k = 10..=22 の 13 個。
    assert_eq!(counts(&session), (0, 0, 1, 13));
    assert_eq!(units(&session), 100);
    assert_eq!(session.score.past_notes, 2);
}

#[test]
fn the_grid_does_not_depend_on_how_often_the_session_advances() {
    for inputs in [
        &[(1_000_000, true), (1_500_000, false), (2_000_000, true)][..],
        &[(1_200_000, true), (2_100_000, false), (2_500_000, true), (3_000_000, false)][..],
        &[][..],
    ] {
        let sparse = play(inputs, None);
        for step in [1_000, 7_000, 133_333, 133_334] {
            let dense = play(inputs, Some(step));
            assert_eq!(units(&dense), units(&sparse), "{inputs:?} {step}");
            assert_eq!(counts(&dense), counts(&sparse), "{inputs:?} {step}");
        }
    }
}
