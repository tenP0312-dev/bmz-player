//! 判定プラグイン（`fixed_window.wat`）をエンジンにつないだときの動き。

use std::sync::Arc;

use bmz_judge_plugin::{Limits, WasmiRuntime};

use super::*;
use crate::plugin_rule::{PluginRule, PluginRuleError};

const FIXED_WINDOW_WAT: &str =
    include_str!("../../../../../bmz-judge-plugin/tests/plugins/fixed_window.wat");

pub(crate) fn load_wat(wat: &str) -> Result<Arc<PluginRule>, PluginRuleError> {
    let wasm = wat::parse_str(wat).unwrap();
    PluginRule::load("fixed-window", &wasm, "test", &WasmiRuntime::new(Limits::default()))
}

fn plugin_engine() -> JudgeEngine {
    let rule = load_wat(FIXED_WINDOW_WAT).unwrap();
    let mut engine = JudgeEngine::new(windows());
    engine.install_plugin(rule.clone());
    engine.set_window_set(rule.windows());
    engine
}

fn press(lane: Lane, time: i64) -> InputEvent {
    press_lane_at(lane, TimeUs(time))
}

#[test]
fn plugin_windows_come_from_the_table_and_ignore_rank() {
    let rule = load_wat(FIXED_WINDOW_WAT).unwrap();
    let w = rule.windows().note;
    assert_eq!((w.pgreat_us, w.great_us, w.good_us), (20_000, 50_000, 100_000));
    assert_eq!((w.bad_fast_us, w.bad_slow_us), (150_000, 150_000));
    assert_eq!(w.fast_bands, None);

    let mut engine = plugin_engine();
    // `#RANK` の倍率（50%）を渡しても、表の窓のまま。
    engine.set_ranked_window_set(rule.windows(), 50, RuleMode::Beatoraja, KeyMode::K7, 100);
    assert_eq!(engine.window_set.note.pgreat_us, 20_000);
}

#[test]
fn plugin_judges_a_press_by_its_own_windows() {
    let chart = chart_with_tap(TimeUs(1_000_000));
    for (offset, expected) in [
        (0, Judge::PGreat),
        (19_000, Judge::PGreat),
        (-30_000, Judge::Great),
        (80_000, Judge::Good),
        (-140_000, Judge::Bad),
    ] {
        let mut engine = plugin_engine();
        let outcome = engine.process_input(&chart, press(Lane::Key1, 1_000_000 + offset));
        assert_eq!(outcome.events.len(), 1, "{offset}");
        assert_eq!(outcome.events[0].judge, expected, "{offset}");
        assert_eq!(engine.plugin_failure(), None);
    }
}

#[test]
fn plugin_gives_fast_and_slow_from_the_delta() {
    let chart = chart_with_tap(TimeUs(1_000_000));
    let mut engine = plugin_engine();
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_000_000 - 40_000));
    assert_eq!(outcome.events[0].side, TimingSide::Fast);
    assert_eq!(outcome.events[0].delta, TimeUs(-40_000));
}

#[test]
fn plugin_ignores_a_press_outside_its_range() {
    let chart = chart_with_tap(TimeUs(1_000_000));
    let mut engine = plugin_engine();
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_000_000 - 400_000));
    assert!(outcome.events.is_empty());
    // 見送った入力はノーツを消さない。
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    assert_eq!(outcome.events[0].judge, Judge::PGreat);
}

#[test]
fn plugin_misses_a_note_after_the_bad_window() {
    let chart = chart_with_tap(TimeUs(1_000_000));
    let mut engine = plugin_engine();
    assert!(engine.process_misses(&chart, TimeUs(1_149_000)).events.is_empty());
    let outcome = engine.process_misses(&chart, TimeUs(1_151_000));
    assert_eq!(outcome.events.len(), 1);
    assert_eq!(outcome.events[0].judge, Judge::Poor);
}

#[test]
fn plugin_runs_the_same_way_every_time() {
    let chart = chart_with_two_taps(TimeUs(1_000_000), TimeUs(1_500_000));
    let run = || {
        let mut engine = plugin_engine();
        let mut judges = Vec::new();
        for t in [1_010_000, 1_460_000] {
            judges.extend(engine.process_input(&chart, press(Lane::Key1, t)).events);
        }
        judges.extend(engine.process_misses(&chart, TimeUs(3_000_000)).events);
        judges.into_iter().map(|e| (e.judge, e.delta)).collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}

#[test]
fn plugin_failure_is_reported_and_stops_judging() {
    // 無限ループする Press。fuel 切れで失敗する。
    let looping = FIXED_WINDOW_WAT.replace(
        "(if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
        "(if (i32.eq (local.get $kind) (i32.const 2)) (then (loop $l (br $l))))\n    (if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
    );
    assert_ne!(looping, FIXED_WINDOW_WAT);
    let rule = load_wat(&looping).unwrap();
    let mut engine = JudgeEngine::new(windows());
    engine.install_plugin(rule.clone());
    engine.set_window_set(rule.windows());

    let chart = chart_with_tap(TimeUs(1_000_000));
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    assert!(outcome.events.is_empty());
    assert!(engine.plugin_failure().is_some());
    // 失敗の後は、プラグインを呼ばない。
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    assert!(outcome.events.is_empty());
}

#[test]
fn plugins_that_need_unsupported_features_are_refused() {
    // callback_mask に RawInput(2) も立てる。
    let raw = FIXED_WINDOW_WAT.replace(
        "(call $w (i32.const 2) (i32.const 20))",
        "(call $w (i32.const 2) (i32.const 22))",
    );
    assert!(matches!(load_wat(&raw), Err(PluginRuleError::Unsupported(_))));
    // 一定間隔の処理。
    let tick = FIXED_WINDOW_WAT.replace(
        "(call $w (i32.const 54) (i32.const 56))",
        "(call $w (i32.const 54) (i32.const 56)) (call $w (i32.const 58) (i32.const 100000))",
    );
    assert!(matches!(load_wat(&tick), Err(PluginRuleError::Unsupported(_))));
}

#[test]
fn plugin_gauge_and_score_follow_the_table() {
    let rule = load_wat(FIXED_WINDOW_WAT).unwrap();
    let mut gauge = rule.gauge_state();
    assert!((gauge.current().value - 20.0).abs() < 1e-4);
    gauge.apply_judge(Judge::PGreat, 1.0);
    assert!((gauge.current().value - 21.0).abs() < 1e-4);
    gauge.apply_judge(Judge::Poor, 1.0);
    assert!((gauge.current().value - 17.0).abs() < 1e-4);
    assert!((gauge.current().definition.border - 80.0).abs() < 1e-4);

    let mut score = rule.score_state();
    let event = |judge| {
        JudgementEvent::new(
            Some(NoteId(1)),
            Lane::Key1,
            judge,
            TimingSide::Fast,
            TimeUs(-1),
            TimeUs(0),
        )
    };
    score.apply(&event(Judge::PGreat));
    score.apply(&event(Judge::Great));
    assert_eq!((score.combo, score.points), (2, 1_700));
    score.apply(&event(Judge::Bad));
    assert_eq!((score.combo, score.max_combo, score.points), (0, 2, 1_700));
}

/// Press の答えに、コンボ（切る）・ゲージ（+555）・点数（-42）の上書きを足したプラグイン。
pub(crate) fn override_wat() -> String {
    let wat = FIXED_WINDOW_WAT.replace(
        "(i32.store (i32.const 2064) (i32.const 1))     ;; Consume\n    i32.const 0)",
        "(i32.store (i32.const 2064) (i32.const 1))     ;; Consume
    (i32.store (i32.const 2068) (i32.const 3))     ;; combo = Break
    (i32.store (i32.const 2072) (i32.const 555))   ;; gauge_delta
    (i32.store (i32.const 2076) (i32.const 3))     ;; flags = gauge | score
    (i64.store (i32.const 2080) (i64.const -42))   ;; score_delta
    i32.const 0)",
    );
    assert_ne!(wat, FIXED_WINDOW_WAT);
    wat
}

#[test]
fn plugin_answer_overrides_are_put_on_the_judgement_event() {
    let rule = load_wat(&override_wat()).unwrap();
    let mut engine = JudgeEngine::new(windows());
    engine.install_plugin(rule.clone());
    engine.set_window_set(rule.windows());
    let chart = chart_with_tap(TimeUs(1_000_000));
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    assert_eq!(engine.plugin_failure(), None);
    let overrides = outcome.events[0].overrides;
    assert_eq!(overrides.gauge_delta, Some(555));
    assert_eq!(overrides.score_delta, Some(-42));
    assert_eq!(overrides.combo, crate::judge::model::ComboOverride::Break);
}

#[test]
fn built_in_events_carry_no_overrides() {
    let chart = chart_with_tap(TimeUs(1_000_000));
    let mut engine = plugin_engine();
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    assert!(outcome.events[0].overrides.is_default());
}

/// Release を GOOD（コンボは切る）、Mine をゲージ -12.34% にするプラグイン。
pub(crate) fn release_mine_wat() -> String {
    let wat = FIXED_WINDOW_WAT
        .replace(
            "(call $w (i32.const 2) (i32.const 20))",
            "(call $w (i32.const 2) (i32.const 156))",
        )
        .replace(
            "(if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
            "(if (i32.eq (local.get $kind) (i32.const 3)) (then
      (i32.store (i32.const 2048) (i32.const 1))
      (i32.store (i32.const 2052) (i32.const 0))
      (i32.store (i32.const 2056) (i32.const 2))   ;; GOOD
      (i32.store (i32.const 2068) (i32.const 3))   ;; combo = Break
      (return (i32.const 0))))
    (if (i32.eq (local.get $kind) (i32.const 7)) (then
      (i32.store (i32.const 2072) (i32.const -1234))
      (i32.store (i32.const 2076) (i32.const 1))
      (return (i32.const 0))))
    (if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
        );
    assert_ne!(wat, FIXED_WINDOW_WAT);
    wat
}

fn release_mine_engine() -> JudgeEngine {
    let rule = load_wat(&release_mine_wat()).unwrap();
    let mut engine = JudgeEngine::new(windows());
    engine.install_plugin(rule.clone());
    engine.set_window_set(rule.windows());
    engine
}

#[test]
fn plugin_judges_the_end_of_a_long_note_on_release() {
    let chart = chart_with_long_start(TimeUs(1_000_000), TimeUs(2_000_000));
    // 早い離しは、終端の時刻まで保留される（beatoraja の決まり）。保留が終わった後の判定を見る。
    let end_events = |engine: &mut JudgeEngine| {
        engine.process_input(&chart, press(Lane::Key1, 1_000_000));
        let mut events =
            engine.process_input(&chart, release_lane_at(Lane::Key1, TimeUs(1_990_000))).events;
        events.extend(engine.process_misses(&chart, TimeUs(2_100_000)).events);
        events
    };
    // 表のとき：終端の 10ms 前に離すと、始点の判定（PG）のまま。
    let events = end_events(&mut plugin_engine());
    assert_eq!(events.last().unwrap().judge, Judge::PGreat);
    assert!(events.last().unwrap().overrides.is_default());

    let mut engine = release_mine_engine();
    let events = end_events(&mut engine);
    assert_eq!(engine.plugin_failure(), None);
    let event = events.last().unwrap();
    assert_ne!(event.judge, Judge::PGreat);
    assert_eq!(event.overrides.combo, crate::judge::model::ComboOverride::Break);
}

#[test]
fn plugin_gives_the_gauge_change_of_a_mine() {
    let chart = chart_with_mine(TimeUs(1_000_000), 8.0);
    let mut engine = release_mine_engine();
    let mut held = [None; LANE_COUNT];
    held[Lane::Key1.index()] = Some(TimeUs(900_000));
    let outcome = engine.process_mine_passes(&chart, TimeUs(1_000_000), &held);
    assert_eq!(engine.plugin_failure(), None);
    assert_eq!(outcome.mine_hits.len(), 1);
    assert_eq!(outcome.mine_hits[0].gauge_delta, Some(-1234));

    // 聞かないとき（表）は、ノーツの damage のまま。
    let mut table = plugin_engine();
    let outcome = table.process_mine_passes(&chart, TimeUs(1_000_000), &held);
    assert_eq!(outcome.mine_hits[0].gauge_delta, None);
    assert_eq!(outcome.mine_hits[0].damage, 8.0);
}
