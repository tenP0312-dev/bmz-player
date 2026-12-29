//! 判定プラグイン（`fixed_window.wat`）をエンジンにつないだときの動き。

use std::sync::Arc;

use bmz_judge_plugin::{Limits, WasmiRuntime};

use bmz_core::key_mode::PlayKeyModes;
use bmz_core::lane::KeyMode;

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
    engine.set_ranked_window_set(
        rule.windows(),
        50,
        RuleMode::Beatoraja,
        PlayKeyModes::from_import(KeyMode::K7).rule(),
        100,
    );
    assert_eq!(engine.core.window_set.note.pgreat_us, 20_000);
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
    // Tick(6) を受けるのに、間隔（tick_interval_us）が無い。
    let raw = FIXED_WINDOW_WAT.replace(
        "(call $w (i32.const 2) (i32.const 20))",
        "(call $w (i32.const 2) (i32.const 84))",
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

fn engine_for(wat: &str) -> JudgeEngine {
    let rule = load_wat(wat).unwrap();
    let mut engine = JudgeEngine::new(windows());
    engine.install_plugin(rule.clone());
    engine.set_window_set(rule.windows());
    engine
}

#[test]
fn frame_time_rounds_with_integers() {
    use crate::plugin_rule::frame_time_us;
    use bmz_judge_plugin::Rounding::{Ceil, Floor, Nearest};
    // 60fps：1 刻み = 16666.67µs。刻み n の時刻は n×1_000_000/60（切り捨て）。
    // 1_025_000µs = 61.5 刻み。
    assert_eq!(frame_time_us(1_025_000, 60, 1, Floor), 1_016_666);
    assert_eq!(frame_time_us(1_025_000, 60, 1, Ceil), 1_033_333);
    assert_eq!(frame_time_us(1_025_000, 60, 1, Nearest), 1_033_333);
    assert_eq!(frame_time_us(1_020_000, 60, 1, Nearest), 1_016_666);
    assert_eq!(frame_time_us(1_000_000, 60, 1, Floor), 1_000_000);
    // 負の時刻も床で丸める。
    assert_eq!(frame_time_us(-1, 60, 1, Floor), -16_667);
    assert_eq!(frame_time_us(-1, 60, 1, Ceil), 0);
}

/// 60fps の刻みで判定するプラグイン（丸めは入力側・ノーツ側とも切り捨て）。
fn frame_wat(note_round: i32, input_round: i32) -> String {
    FIXED_WINDOW_WAT.replace(
        "(call $w (i32.const 54) (i32.const 56))",
        &format!(
            "(call $w (i32.const 54) (i32.const 56))
    (call $w (i32.const 3) (i32.const 1)) (call $w (i32.const 4) (i32.const 60))
    (call $w (i32.const 5) (i32.const 1))
    (call $w (i32.const 6) (i32.const {note_round})) (call $w (i32.const 7) (i32.const {input_round}))"
        ),
    )
}

#[test]
fn frame_time_changes_the_delta_the_plugin_sees() {
    let chart = chart_with_tap(TimeUs(1_000_000));
    // 生の差は 25ms（GREAT）。両方を切り捨てると 16.666ms の差になり、PGREAT。
    let mut engine = engine_for(&frame_wat(0, 0));
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_025_000));
    assert_eq!(engine.plugin_failure(), None);
    assert_eq!(outcome.events[0].judge, Judge::PGreat);
    // 入力だけ切り上げる（ノーツ側は切り捨て）と、33.333ms の差になり、GREAT。
    let mut engine = engine_for(&frame_wat(0, 2));
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_025_000));
    assert_eq!(outcome.events[0].judge, Judge::Great);
    // 連続の µs では 25ms のまま GREAT。
    let mut engine = plugin_engine();
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_025_000));
    assert_eq!(outcome.events[0].judge, Judge::Great);
}

/// RawInput（bit1）を受け、押した = 10ms 前の押下、離した = 離しの辺 1 つ、皿の動き = 辺なし、にするプラグイン。
fn raw_input_wat() -> String {
    FIXED_WINDOW_WAT
        .replace("(call $w (i32.const 2) (i32.const 20))", "(call $w (i32.const 2) (i32.const 22))")
        .replace(
            "(if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
            "(if (i32.eq (local.get $kind) (i32.const 1)) (then
      ;; 皿の動き(2)は辺なし。
      (if (i32.eq (i32.load (i32.const 1048)) (i32.const 2)) (then (return (i32.const 0))))
      (i32.store (i32.const 2096) (i32.const 1))                      ;; 辺は 1 つ
      (i32.store (i32.const 2112) (i32.load (i32.const 1028)))        ;; lane
      (i32.store (i32.const 2116) (i32.load (i32.const 1048)))        ;; 0 = 押下 / 1 = 離し
      (i64.store (i32.const 2120)
        (i64.sub (i64.load (i32.const 1032)) (i64.const 10000)))      ;; 10ms 前の時刻
      (return (i32.const 0))))
    (if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
        )
}

#[test]
fn plugin_turns_raw_input_into_press_edges() {
    let chart = chart_with_tap(TimeUs(1_000_000));
    let mut engine = engine_for(&raw_input_wat());
    // 生の押下は 1_040_000（40ms 遅れ）。プラグインが 10ms 前の押下にするので 30ms 差（GREAT）になる。
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_040_000));
    assert_eq!(engine.plugin_failure(), None);
    assert_eq!(outcome.events.len(), 1);
    assert_eq!(outcome.events[0].delta, TimeUs(30_000));
    assert_eq!(outcome.events[0].judge, Judge::Great);
    // RawInput を受けないプラグインのときは、生の入力のまま。
    let outcome = plugin_engine().process_input(&chart, press(Lane::Key1, 1_040_000));
    assert_eq!(outcome.events[0].delta, TimeUs(40_000));
    assert_eq!(outcome.events[0].judge, Judge::Great);
}

#[test]
fn plugin_can_drop_a_scratch_motion() {
    let chart = chart_with_lane_tap(Lane::Scratch, TimeUs(1_000_000));
    let mut engine = engine_for(&raw_input_wat());
    let mut input = press(Lane::Scratch, 1_000_000);
    input.scratch_direction = Some(ScratchDirection::Up);
    let outcome = engine.process_input(&chart, input);
    assert_eq!(engine.plugin_failure(), None);
    assert!(outcome.events.is_empty());
}

#[test]
fn an_input_edge_in_the_future_stops_the_plugin() {
    let future = raw_input_wat().replace("(i64.const 10000)))", "(i64.const -10000)))");
    assert_ne!(future, raw_input_wat());
    let chart = chart_with_tap(TimeUs(1_000_000));
    let mut engine = engine_for(&future);
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    assert!(outcome.events.is_empty());
    assert!(engine.plugin_failure().is_some());
}

/// LongEnd（bit5）を GOOD（コンボは切る）にし、Press で 100ms 後の締め切りを返すプラグイン。
/// Deadline（bit8）では、締め切りの時刻に Key1 の押下の辺を 1 つ返す。
fn long_end_deadline_wat() -> String {
    let wat = FIXED_WINDOW_WAT
        .replace(
            "(call $w (i32.const 2) (i32.const 20))",
            "(call $w (i32.const 2) (i32.const 308))",
        )
        .replace(
            "(if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
            "(if (i32.eq (local.get $kind) (i32.const 5)) (then
      (i32.store (i32.const 2048) (i32.const 1))
      (i32.store (i32.const 2052) (i32.const 0))
      (i32.store (i32.const 2056) (i32.const 2))   ;; GOOD
      (i32.store (i32.const 2068) (i32.const 3))   ;; combo = Break
      (return (i32.const 0))))
    (if (i32.eq (local.get $kind) (i32.const 8)) (then
      (i32.store (i32.const 2096) (i32.const 1))                  ;; 辺は 1 つ
      (i32.store (i32.const 2112) (i32.const 1))                  ;; Key1
      (i32.store (i32.const 2116) (i32.const 0))                  ;; 押下
      (i64.store (i32.const 2120) (i64.load (i32.const 1032)))    ;; 締め切りの時刻
      (return (i32.const 0))))
    (if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
        )
        .replace(
            "(i32.store (i32.const 2064) (i32.const 1))     ;; Consume\n    i32.const 0)",
            "(i32.store (i32.const 2064) (i32.const 1))     ;; Consume
    (i64.store (i32.const 2088) (i64.add (i64.load (i32.const 1032)) (i64.const 100000)))
    i32.const 0)",
        );
    assert_ne!(wat, FIXED_WINDOW_WAT);
    wat
}

#[test]
fn plugin_judges_a_long_note_that_reaches_its_end() {
    let end_events = |engine: &mut JudgeEngine, chart: &PlayableChart, at: i64| {
        engine.process_input(chart, press(Lane::Key1, 1_000_000));
        engine.process_misses(chart, TimeUs(at)).events
    };
    // LN：離さないまま終端を過ぎると、表では始点の判定（PG）。
    let ln = chart_with_long_start(TimeUs(1_000_000), TimeUs(2_000_000));
    let events = end_events(&mut plugin_engine(), &ln, 2_100_000);
    assert_eq!(events.last().unwrap().judge, Judge::PGreat);
    let mut engine = engine_for(&long_end_deadline_wat());
    let events = end_events(&mut engine, &ln, 2_100_000);
    assert_eq!(engine.plugin_failure(), None);
    assert_eq!(events.last().unwrap().judge, Judge::Good);
    assert_eq!(events.last().unwrap().overrides.combo, crate::judge::model::ComboOverride::Break);
    // CN：表では POOR。
    let mut cn = chart_with_long_start(TimeUs(1_000_000), TimeUs(2_000_000));
    cn.metadata.long_note_mode = LongNoteMode::Cn;
    let events = end_events(&mut plugin_engine(), &cn, 2_200_000);
    assert_eq!(events.last().unwrap().judge, Judge::Poor);
    let mut engine = engine_for(&long_end_deadline_wat());
    let events = end_events(&mut engine, &cn, 2_200_000);
    assert_eq!(events.last().unwrap().judge, Judge::Good);
}

#[test]
fn plugin_deadline_wakes_the_host_and_can_return_input_edges() {
    let chart = chart_with_two_taps(TimeUs(1_000_000), TimeUs(1_110_000));
    let mut engine = engine_for(&long_end_deadline_wat());
    assert_eq!(engine.plugin_deadline(), None);
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    assert_eq!(outcome.events.len(), 1);
    assert_eq!(engine.plugin_deadline(), Some(TimeUs(1_100_000)));
    // 締め切り前は何も起きない。
    assert!(engine.process_misses(&chart, TimeUs(1_099_000)).events.is_empty());
    // 締め切りに達すると Deadline が呼ばれ、答えの押下の辺が 2 つ目のノーツを判定する。
    let outcome = engine.process_misses(&chart, TimeUs(1_100_500));
    assert_eq!(engine.plugin_failure(), None);
    assert_eq!(outcome.events.len(), 1);
    assert_eq!(outcome.events[0].judge, Judge::PGreat);
    assert_eq!(outcome.events[0].delta, TimeUs(-10_000));
    // 辺の押下に対する答えが、新しい締め切り（100ms 後）を返した。
    assert_eq!(engine.plugin_deadline(), Some(TimeUs(1_200_000)));
}

/// 100ms ごとの Tick（bit6）で、押している間はゲージ +1%、離している間は -3% を返すプラグイン。
/// HCN の押し直し（Press に押している途中の HCN 候補が来る）には、ゲージ +5% を返す。
fn tick_wat() -> String {
    let wat = FIXED_WINDOW_WAT
        .replace("(call $w (i32.const 2) (i32.const 20))", "(call $w (i32.const 2) (i32.const 84))")
        .replace(
            "(call $w (i32.const 54) (i32.const 56))",
            "(call $w (i32.const 54) (i32.const 56))
    (call $w (i32.const 58) (i32.const 100000))   ;; tick_interval_us
    (call $w (i32.const 60) (i32.const 3))        ;; 押している間・離している間
    (call $w (i32.const 61) (i32.const 1))        ;; hcn_repress_mode",
        )
        .replace(
            "(if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
            "(if (i32.eq (local.get $kind) (i32.const 6)) (then
      (i32.store (i32.const 2076) (i32.const 1))
      (i32.store (i32.const 2072)
        (select (i32.const 100) (i32.const -300)
          (i32.and (i32.load (i32.const 1072)) (i32.const 1))))
      (return (i32.const 0))))
    ;; 押している途中の候補（状態 1）への Press = HCN の押し直し。
    (if (i32.and
          (i32.eq (local.get $kind) (i32.const 2))
          (i32.and (i32.eq (i32.load (i32.const 1076)) (i32.const 1))
                   (i32.eq (i32.load (i32.const 1092)) (i32.const 1))))
      (then
        (i32.store (i32.const 2076) (i32.const 1))
        (i32.store (i32.const 2072) (i32.const 500))
        (return (i32.const 0))))
    (if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
        );
    assert_ne!(wat, FIXED_WINDOW_WAT);
    wat
}

#[test]
fn plugin_ticks_follow_the_interval_and_the_key_state() {
    let chart = chart_with_long_start(TimeUs(1_000_000), TimeUs(1_450_000));
    let mut engine = engine_for(&tick_wat());
    engine.process_misses(&chart, TimeUs(900_000));
    engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    let mut ticks = engine.process_misses(&chart, TimeUs(1_250_000)).hold_ticks;
    engine.process_input(&chart, release_lane_at(Lane::Key1, TimeUs(1_250_000)));
    ticks.extend(engine.process_misses(&chart, TimeUs(1_449_000)).hold_ticks);
    assert_eq!(engine.plugin_failure(), None);
    let got: Vec<(i64, Option<i32>)> = ticks.iter().map(|t| (t.time.0, t.gauge_delta)).collect();
    // 始点から 100ms ごと。離す前は +1%、離した後は -3%。
    assert_eq!(
        got,
        vec![
            (1_100_000, Some(100)),
            (1_200_000, Some(100)),
            (1_300_000, Some(-300)),
            (1_400_000, Some(-300))
        ]
    );
}

#[test]
fn plugin_ticks_do_not_depend_on_how_calls_are_batched() {
    let chart = chart_with_long_start(TimeUs(1_000_000), TimeUs(1_450_000));
    let run = |steps: &[i64]| {
        let mut engine = engine_for(&tick_wat());
        engine.process_misses(&chart, TimeUs(900_000));
        engine.process_input(&chart, press(Lane::Key1, 1_000_000));
        let mut out = Vec::new();
        for &t in steps {
            if t == 1_250_000 {
                engine.process_input(&chart, release_lane_at(Lane::Key1, TimeUs(t)));
            }
            out.extend(engine.process_misses(&chart, TimeUs(t)).hold_ticks);
        }
        out.into_iter().map(|t| (t.time.0, t.gauge_delta)).collect::<Vec<_>>()
    };
    // どちらの分け方でも、押しているかどうかは Tick の時刻の状態で決まる。
    let coarse = run(&[1_250_000, 1_449_000]);
    let fine = run(&[1_050_000, 1_150_000, 1_250_000, 1_350_000, 1_449_000]);
    assert_eq!(coarse, fine);
    assert_eq!(coarse.len(), 4);
}

#[test]
fn plugin_gets_a_press_for_an_hcn_repress() {
    let mut chart = chart_with_long_start(TimeUs(1_000_000), TimeUs(2_000_000));
    chart.metadata.long_note_mode = LongNoteMode::Hcn;
    let mut engine = engine_for(&tick_wat());
    engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    engine.process_input(&chart, release_lane_at(Lane::Key1, TimeUs(1_300_000)));
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_400_000));
    assert_eq!(engine.plugin_failure(), None);
    assert!(outcome.consumed_input);
    assert!(outcome.events.is_empty());
    assert_eq!(outcome.hold_ticks.len(), 1);
    assert_eq!(outcome.hold_ticks[0].gauge_delta, Some(500));
}

// ---- Issue #120：LN 始点の BAD・見逃し・見逃しの時刻・候補の並び ----

/// 始点を BAD にして、ノーツは消すが保持しない（作用 = 4）プラグイン。
fn no_hold_wat() -> String {
    let wat = FIXED_WINDOW_WAT.replace(
        "(i32.store (i32.const 2064) (i32.const 1))     ;; Consume\n    i32.const 0)",
        "(i32.store (i32.const 2064) (i32.const 4))     ;; ConsumeNoHold
    (i32.store (i32.const 2056) (i32.const 3))     ;; BAD
    i32.const 0)",
    );
    assert_ne!(wat, FIXED_WINDOW_WAT);
    wat
}

#[test]
fn plugin_can_consume_a_long_start_without_holding() {
    let ln = chart_with_long_start(TimeUs(1_000_000), TimeUs(2_000_000));
    let run = |wat: &str| {
        let mut engine = engine_for(wat);
        let mut events = engine.process_input(&ln, press(Lane::Key1, 1_000_000)).events;
        let holding = engine.core.lanes[Lane::Key1.index()].active_long.is_some();
        events.extend(
            engine.process_input(&ln, release_lane_at(Lane::Key1, TimeUs(1_500_000))).events,
        );
        events.extend(engine.process_misses(&ln, TimeUs(3_000_000)).events);
        assert_eq!(engine.plugin_failure(), None);
        (events, holding)
    };
    // 今までの Consume は、LN の始点を押している途中にする。終端で最後の判定が出る。
    let (events, holding) = run(FIXED_WINDOW_WAT);
    assert!(holding);
    assert_eq!(events.len(), 2);
    // 保持しない：始点の BAD だけ。終端の判定は出ず、数えるノーツとして進む。
    let (events, holding) = run(&no_hold_wat());
    assert!(!holding);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].judge, Judge::Bad);
    assert!(events[0].affects_score && events[0].advances_score);
}

#[test]
fn a_press_after_an_unheld_long_start_is_judged_normally() {
    // 始点 1.0s（保持しない）のあと、同じレーンの普通のノーツ（3.0s）が普通に判定される。
    let mut chart = chart_with_long_start(TimeUs(1_000_000), TimeUs(2_000_000));
    let tap = chart_with_lane_tap(Lane::Key1, TimeUs(3_000_000)).lane_notes[Lane::Key1.index()][0]
        .clone();
    chart.lane_notes[Lane::Key1.index()].push(bmz_chart::model::NoteEvent { id: NoteId(3), ..tap });
    let mut engine = engine_for(&no_hold_wat());
    engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    // 押しっぱなしのまま、次のノーツの時刻に押し直す。
    let events = engine.process_input(&chart, press(Lane::Key1, 3_000_000)).events;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].note_id, Some(NoteId(3)));
}

/// Miss の答えに「終端の判定を出さない」（flags の bit2）を足したプラグイン。
fn skip_tail_wat() -> String {
    let wat = FIXED_WINDOW_WAT.replace(
        "(i32.store (i32.const 2064) (i32.const 1))   ;; Consume\n      (return (i32.const 0))))",
        "(i32.store (i32.const 2064) (i32.const 1))   ;; Consume
      (i32.store (i32.const 2076) (i32.const 4))   ;; flags = skip_tail
      (return (i32.const 0))))",
    );
    assert_ne!(wat, FIXED_WINDOW_WAT);
    wat
}

#[test]
fn plugin_decides_whether_a_missed_charge_head_also_scores_its_tail() {
    let mut cn = chart_with_long_start(TimeUs(1_000_000), TimeUs(2_000_000));
    cn.metadata.long_note_mode = LongNoteMode::Cn;
    // 今までの動き：始点の POOR と終端の POOR。
    let mut engine = engine_for(FIXED_WINDOW_WAT);
    let events = engine.process_misses(&cn, TimeUs(1_200_000)).events;
    assert_eq!(events.len(), 2);
    // 出さない：始点の POOR だけ。
    let mut engine = engine_for(&skip_tail_wat());
    let events = engine.process_misses(&cn, TimeUs(1_200_000)).events;
    assert_eq!(engine.plugin_failure(), None);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].note_id, Some(NoteId(1)));
    assert!(engine.process_misses(&cn, TimeUs(3_000_000)).events.is_empty());
}

/// 60fps の刻み（丸めは切り捨て）で、見逃しの決め方（`miss_time_mode`）を変えたプラグイン。
fn miss_mode_wat(mode: i32, after_us: i32) -> String {
    frame_wat(0, 0).replace(
        "(call $w (i32.const 54) (i32.const 56))",
        &format!(
            "(call $w (i32.const 54) (i32.const 56))
    (call $w (i32.const 15) (i32.const {mode})) (call $w (i32.const 47) (i32.const {after_us}))"
        ),
    )
}

#[test]
fn plugin_decides_the_time_a_note_is_missed() {
    let chart = chart_with_tap(TimeUs(1_000_000));
    // 今までの動き：ノーツ + BAD の遅い窓（150ms）を過ぎたとき。
    let mut engine = engine_for(&miss_mode_wat(0, 0));
    assert!(engine.process_misses(&chart, TimeUs(1_150_000)).events.is_empty());
    assert_eq!(engine.process_misses(&chart, TimeUs(1_150_001)).events.len(), 1);

    // 刻みの境目：入力が BAD の窓を出る最初の刻み（70 刻み目 = 1_166_666µs。入力は切り捨てなので
    // 1_166_667µs から 70 刻み目になる）まで見逃しにしない。その手前の入力は、まだ BAD になる。
    let mut engine = engine_for(&miss_mode_wat(1, 0));
    assert_eq!(engine.next_miss_due(&chart), Some(TimeUs(1_166_667)));
    assert!(engine.process_misses(&chart, TimeUs(1_160_000)).events.is_empty());
    assert_eq!(engine.plugin_miss_time(Lane::Key1, TimeUs(1_000_000)), Some(TimeUs(1_166_667)));
    let late_press = engine.process_input(&chart, press(Lane::Key1, 1_150_000));
    assert_eq!(late_press.events[0].judge, Judge::Bad);
    let mut engine = engine_for(&miss_mode_wat(1, 0));
    assert_eq!(engine.process_misses(&chart, TimeUs(1_166_667)).events.len(), 1);

    // ノーツ + 固定の時間。
    let mut engine = engine_for(&miss_mode_wat(2, 300_000));
    assert_eq!(engine.next_miss_due(&chart), Some(TimeUs(1_300_000)));
    assert!(engine.process_misses(&chart, TimeUs(1_299_999)).events.is_empty());
    assert_eq!(engine.process_misses(&chart, TimeUs(1_300_000)).events.len(), 1);
}

#[test]
fn a_plugin_miss_time_is_not_changed_by_when_it_is_processed() {
    let chart = chart_with_tap(TimeUs(1_000_000));
    // 新しい決め方では、見逃しの出来事の時刻は見逃しの時刻（処理した時刻ではない）。
    let rule = load_wat(&miss_mode_wat(1, 0)).unwrap();
    assert_eq!(rule.miss_event_time_us(9_999_999, 1_166_667), 1_166_667);
    let rule = load_wat(&miss_mode_wat(0, 0)).unwrap();
    assert_eq!(rule.miss_event_time_us(9_999_999, 1_150_001), 9_999_999);
    // 連続の時間では、刻みの決め方も今までと同じ時刻になる。
    let continuous = FIXED_WINDOW_WAT.replace(
        "(call $w (i32.const 54) (i32.const 56))",
        "(call $w (i32.const 54) (i32.const 56)) (call $w (i32.const 15) (i32.const 1))",
    );
    let engine = engine_for(&continuous);
    assert_eq!(engine.next_miss_due(&chart), Some(TimeUs(1_150_001)));
}

/// 候補の並び順（`candidate_order`）を変えたプラグイン。
fn order_wat(order: i32) -> String {
    FIXED_WINDOW_WAT.replace(
        "(call $w (i32.const 54) (i32.const 56))",
        &format!(
            "(call $w (i32.const 54) (i32.const 56)) (call $w (i32.const 62) (i32.const {order}))"
        ),
    )
}

/// 20ms 間隔の通常ノーツが 9 個（1_000_000〜1_160_000）。
fn dense_chart() -> PlayableChart {
    let mut chart = chart_with_tap(TimeUs(1_000_000));
    let base = chart.lane_notes[Lane::Key1.index()][0].clone();
    chart.lane_notes[Lane::Key1.index()] = (0..9)
        .map(|i| bmz_chart::model::NoteEvent {
            id: NoteId(i as u32 + 1),
            time: TimeUs(1_000_000 + i * 20_000),
            ..base.clone()
        })
        .collect();
    chart.total_notes = 9;
    chart
}

#[test]
fn plugin_can_get_the_nearest_candidates_first() {
    let chart = dense_chart();
    // 1_160_000 に押す。範囲（±150ms）には 1_020_000 以降の 8 個があり、古い順の上限（4 個）では
    // 近いノーツが見えない：見える中でいちばん近いのは 1_080_000（差 80ms = GOOD）。
    let mut engine = engine_for(&order_wat(0));
    let events = engine.process_input(&chart, press(Lane::Key1, 1_160_000)).events;
    assert_eq!(events[0].judge, Judge::Good);
    assert_eq!(events[0].note_id, Some(NoteId(5)));
    // 近い順：真上のノーツ（差 0）が見える。
    let mut engine = engine_for(&order_wat(1));
    let events = engine.process_input(&chart, press(Lane::Key1, 1_160_000)).events;
    assert_eq!(engine.plugin_failure(), None);
    assert_eq!(events[0].judge, Judge::PGreat);
    assert_eq!(events[0].note_id, Some(NoteId(9)));
}

#[test]
fn nearest_candidates_use_the_tie_break_for_equal_distances() {
    let chart = dense_chart();
    // 1_110_000 は 1_100_000 と 1_120_000 の真ん中（どちらも差 10ms）。
    let first_note = |wat: &str| {
        let mut engine = engine_for(wat);
        engine.process_input(&chart, press(Lane::Key1, 1_110_000)).events[0].note_id
    };
    // fixed_window は同じ距離なら先に見つけた候補（= 並びの先頭）を選ぶ。
    assert_eq!(first_note(&order_wat(1)), Some(NoteId(6)));
    let newer = order_wat(1).replace(
        "(call $w (i32.const 13) (i32.const 1))",
        "(call $w (i32.const 13) (i32.const 1)) (call $w (i32.const 11) (i32.const 1))",
    );
    assert_eq!(first_note(&newer), Some(NoteId(7)));
}

// ---- Issue #120（2/2）：Tick の位相・frame の入力の辺・総ノーツ数 ----

/// `tick_wat`（100ms ごと）に、基準・位相・frame の設定を足したプラグイン。
fn tick_phase_wat(origin: i32, phase_us: i32, frame: bool) -> String {
    let frame_words = if frame {
        "(call $w (i32.const 3) (i32.const 1)) (call $w (i32.const 4) (i32.const 60))
    (call $w (i32.const 5) (i32.const 1))"
    } else {
        ""
    };
    tick_wat().replace(
        "(call $w (i32.const 54) (i32.const 56))",
        &format!(
            "(call $w (i32.const 54) (i32.const 56)) {frame_words}
    (call $w (i32.const 59) (i32.const {origin})) (call $w (i32.const 63) (i32.const {phase_us}))"
        ),
    )
}

fn tick_times(wat: &str) -> Vec<i64> {
    let chart = chart_with_long_start(TimeUs(1_000_000), TimeUs(1_450_000));
    let mut engine = engine_for(wat);
    engine.process_misses(&chart, TimeUs(900_000));
    engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    let ticks = engine.process_misses(&chart, TimeUs(1_449_000)).hold_ticks;
    assert_eq!(engine.plugin_failure(), None);
    ticks.iter().map(|t| t.time.0).collect()
}

#[test]
fn plugin_chooses_the_phase_of_the_ticks() {
    // 始点から数え、位相 +30ms。
    assert_eq!(
        tick_times(&tick_phase_wat(0, 30_000, false)),
        vec![1_030_000, 1_130_000, 1_230_000, 1_330_000, 1_430_000]
    );
    // 絶対時刻の倍数に、位相 +25ms。始点より前の倍数は呼ばない。
    assert_eq!(
        tick_times(&tick_phase_wat(1, 25_000, false)),
        vec![1_025_000, 1_125_000, 1_225_000, 1_325_000, 1_425_000]
    );
    // 位相 0 は今までと同じ（始点そのものは数えない）。
    assert_eq!(
        tick_times(&tick_phase_wat(0, 0, false)),
        vec![1_100_000, 1_200_000, 1_300_000, 1_400_000]
    );
}

#[test]
fn ticks_can_be_aligned_to_the_frame_grid() {
    // 60fps。基準の時刻（1_110_000 など）を、次の刻みの境目に切り上げる。
    assert_eq!(
        tick_times(&tick_phase_wat(2, 10_000, true)),
        vec![1_016_666, 1_116_666, 1_216_666, 1_316_666, 1_416_666]
    );
    // 呼び出しのまとめ方が違っても同じ。
    let chart = chart_with_long_start(TimeUs(1_000_000), TimeUs(1_450_000));
    let mut engine = engine_for(&tick_phase_wat(2, 10_000, true));
    engine.process_misses(&chart, TimeUs(900_000));
    engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    let mut times = Vec::new();
    for t in (1_000_000..=1_449_000).step_by(37_000) {
        times.extend(engine.process_misses(&chart, TimeUs(t)).hold_ticks.iter().map(|t| t.time.0));
    }
    times.extend(
        engine.process_misses(&chart, TimeUs(1_449_000)).hold_ticks.iter().map(|t| t.time.0),
    );
    assert_eq!(times, vec![1_016_666, 1_116_666, 1_216_666, 1_316_666, 1_416_666]);
}

#[test]
fn the_next_tick_follows_the_phase() {
    let chart = chart_with_long_start(TimeUs(1_000_000), TimeUs(1_450_000));
    let mut engine = engine_for(&tick_phase_wat(2, 10_000, true));
    engine.process_misses(&chart, TimeUs(900_000));
    engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    engine.process_misses(&chart, TimeUs(1_050_000));
    assert_eq!(engine.plugin_next_tick(&chart), Some(TimeUs(1_116_666)));
}

/// 60fps の刻みで、RawInput の押下の辺を `delay_us` 後ろの時刻にして返すプラグイン。
fn delayed_edge_wat(delay_us: i64) -> String {
    let raw = raw_input_wat()
        .replace(
            "(i64.sub (i64.load (i32.const 1032)) (i64.const 10000))",
            &format!("(i64.add (i64.load (i32.const 1032)) (i64.const {delay_us}))"),
        )
        .replace(
            "(call $w (i32.const 54) (i32.const 56))",
            "(call $w (i32.const 54) (i32.const 56))
    (call $w (i32.const 3) (i32.const 1)) (call $w (i32.const 4) (i32.const 60))
    (call $w (i32.const 5) (i32.const 1))",
        );
    assert!(raw.contains("i64.add"));
    raw
}

#[test]
fn plugin_can_delay_an_input_edge_to_the_end_of_the_frame() {
    let chart = chart_with_tap(TimeUs(1_000_000));
    // 入力は 1_000_000（60 刻み目の始め）。辺は 10ms 後（刻みの終わり 1_016_666 まで）。
    let mut engine = engine_for(&delayed_edge_wat(10_000));
    let outcome = engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    assert_eq!(engine.plugin_failure(), None);
    assert!(outcome.events.is_empty());
    // ホストは、その時刻に起きる。
    assert_eq!(engine.plugin_deadline(), Some(TimeUs(1_010_000)));
    assert!(engine.process_misses(&chart, TimeUs(1_009_999)).events.is_empty());
    let events = engine.process_misses(&chart, TimeUs(1_010_000)).events;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].judge, Judge::PGreat);
    assert_eq!(events[0].delta, TimeUs(10_000));
    assert_eq!(engine.plugin_deadline(), None);
    // 呼び出しのまとめ方が違っても同じ（待ち辺は 1 回だけ処理する）。
    let mut engine = engine_for(&delayed_edge_wat(10_000));
    engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    assert_eq!(engine.process_misses(&chart, TimeUs(1_500_000)).events.len(), 1);
    assert!(engine.process_misses(&chart, TimeUs(1_600_000)).events.is_empty());
}

#[test]
fn an_input_edge_later_than_the_frame_end_stops_the_plugin() {
    let chart = chart_with_tap(TimeUs(1_000_000));
    // 刻みの終わりは 1_016_666。20ms 後は、その外。
    let mut engine = engine_for(&delayed_edge_wat(20_000));
    engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    assert!(engine.plugin_failure().is_some());
    // 連続の時間では、今までどおり入力の時刻より後ろは断る。
    let continuous = delayed_edge_wat(10_000)
        .replace("(call $w (i32.const 3) (i32.const 1))", "(call $w (i32.const 3) (i32.const 0))");
    let mut engine = engine_for(&continuous);
    engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    assert!(engine.plugin_failure().is_some());
}

#[test]
fn the_plugin_sees_the_total_notes_of_the_chart() {
    // Press の答えのゲージの増減を、要求の総ノーツ数（位置 56）にするプラグイン。
    let wat = FIXED_WINDOW_WAT.replace(
        "(i32.store (i32.const 2064) (i32.const 1))     ;; Consume\n    i32.const 0)",
        "(i32.store (i32.const 2064) (i32.const 1))     ;; Consume
    (i32.store (i32.const 2072) (i32.load (i32.const 1080)))
    (i32.store (i32.const 2076) (i32.const 1))
    i32.const 0)",
    );
    assert_ne!(wat, FIXED_WINDOW_WAT);
    let rule = load_wat(&wat).unwrap();
    rule.set_total_notes(1234);
    let mut engine = JudgeEngine::new(windows());
    engine.install_plugin(rule.clone());
    engine.set_window_set(rule.windows());
    let chart = chart_with_tap(TimeUs(1_000_000));
    let events = engine.process_input(&chart, press(Lane::Key1, 1_000_000)).events;
    assert_eq!(engine.plugin_failure(), None);
    assert_eq!(events[0].overrides.gauge_delta, Some(1234));
}

// ---- Issue #123：保持しないが Tick と押し直しは続ける（作用 5） ----

/// `tick_wat`（100ms ごとの Tick と HCN の押し直し）で、Press の答えを BAD・作用 5 にしたプラグイン。
fn unheld_ticking_wat(effect: i32) -> String {
    let wat = tick_wat().replace(
        "(i32.store (i32.const 2064) (i32.const 1))     ;; Consume\n    i32.const 0)",
        &format!(
            "(i32.store (i32.const 2064) (i32.const {effect}))
    (i32.store (i32.const 2056) (i32.const 3))     ;; BAD
    i32.const 0)"
        ),
    );
    assert_ne!(wat, tick_wat());
    wat
}

fn hcn_chart() -> PlayableChart {
    let mut chart = chart_with_long_start(TimeUs(1_000_000), TimeUs(1_450_000));
    chart.metadata.long_note_mode = LongNoteMode::Hcn;
    chart
}

#[test]
fn an_unheld_long_start_keeps_ticking_and_takes_a_repress() {
    let chart = hcn_chart();
    let mut engine = engine_for(&unheld_ticking_wat(5));
    engine.process_misses(&chart, TimeUs(900_000));
    let events = engine.process_input(&chart, press(Lane::Key1, 1_000_000)).events;
    // 始点は BAD。保持はしない。
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].judge, Judge::Bad);
    assert!(engine.core.lanes[Lane::Key1.index()].active_long.is_none());
    // 押している間（物理的に押したまま）の Tick。
    let mut ticks = engine.process_misses(&chart, TimeUs(1_250_000)).hold_ticks;
    // 離しても、終端の判定は出ない。離している間の Tick が続く。
    let release = engine.process_input(&chart, release_lane_at(Lane::Key1, TimeUs(1_250_000)));
    assert!(release.events.is_empty());
    ticks.extend(engine.process_misses(&chart, TimeUs(1_349_000)).hold_ticks);
    // 押し直すと、押している状態に戻る（Press として答えを聞く）。
    let repress = engine.process_input(&chart, press(Lane::Key1, 1_350_000));
    assert!(repress.consumed_input);
    assert_eq!(repress.hold_ticks.len(), 1);
    assert_eq!(repress.hold_ticks[0].gauge_delta, Some(500));
    ticks.extend(engine.process_misses(&chart, TimeUs(3_000_000)).hold_ticks);
    assert_eq!(engine.plugin_failure(), None);
    let got: Vec<(i64, Option<i32>)> = ticks.iter().map(|t| (t.time.0, t.gauge_delta)).collect();
    assert_eq!(
        got,
        vec![
            (1_100_000, Some(100)),
            (1_200_000, Some(100)),
            (1_300_000, Some(-300)),
            (1_400_000, Some(100)), // 押し直したあと
        ]
    );
    // 終端の POOR などは出ない。
    assert!(engine.process_misses(&chart, TimeUs(5_000_000)).events.is_empty());
}

#[test]
fn an_unheld_long_start_without_ticks_stays_silent_as_before() {
    // 作用 4（今まで）：Tick も押し直しも止まる。
    let chart = hcn_chart();
    let mut engine = engine_for(&unheld_ticking_wat(4));
    engine.process_misses(&chart, TimeUs(900_000));
    engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    let ticks = engine.process_misses(&chart, TimeUs(1_449_000)).hold_ticks;
    assert!(ticks.is_empty());
    assert_eq!(engine.plugin_next_tick(&chart), None);
    engine.process_input(&chart, release_lane_at(Lane::Key1, TimeUs(1_250_000)));
    let repress = engine.process_input(&chart, press(Lane::Key1, 1_300_000));
    assert!(repress.hold_ticks.is_empty());
}

#[test]
fn an_unheld_ticking_start_is_not_scored_twice() {
    // 始点は数えるノーツ 1 つ分として採点する（作用 4 と同じ）。
    let chart = hcn_chart();
    let mut engine = engine_for(&unheld_ticking_wat(5));
    let events = engine.process_input(&chart, press(Lane::Key1, 1_000_000)).events;
    assert!(events[0].affects_score && events[0].advances_score);
}

fn plugin_and_built_in_engines() -> (JudgeEngine, JudgeEngine) {
    let rule = load_wat(FIXED_WINDOW_WAT).unwrap();
    // 内蔵ルールにも、プラグインと同じ窓を入れて、入力の扱いだけを比べる。
    let mut built_in = JudgeEngine::new(windows());
    built_in.set_window_set(rule.windows());
    built_in.core.bad_judge_vanish = true;
    let mut plugin = JudgeEngine::new(windows());
    plugin.install_plugin(rule.clone());
    plugin.set_window_set(rule.windows());
    (built_in, plugin)
}

/// 同じ入力の列を内蔵ルールとプラグインに渡し、判定の列（判定・ノーツ・時刻）を返す。
fn run_input_train(
    engine: &mut JudgeEngine,
    chart: &PlayableChart,
    train: &[(bool, i64)],
    end: i64,
) -> Vec<(Judge, Option<u32>, i64)> {
    let mut events = Vec::new();
    for &(is_press, time) in train {
        let input = if is_press {
            press(Lane::Key1, time)
        } else {
            release_lane_at(Lane::Key1, TimeUs(time))
        };
        events.extend(engine.process_input(chart, input).events);
    }
    events.extend(engine.process_misses(chart, TimeUs(end)).events);
    assert_eq!(engine.plugin_failure(), None);
    events.into_iter().map(|e| (e.judge, e.note_id.map(|n| n.0), e.time.0)).collect()
}

/// 同じ窓・同じ入力の列なら、プラグインの経路（候補を渡して答えを受ける）でも、
/// 押下が内蔵ルールより多く落ちない（Issue #223）。
#[test]
fn plugin_does_not_drop_presses_a_built_in_rule_judges() {
    let mut chart = chart_with_two_taps(TimeUs(1_000_000), TimeUs(1_040_000));
    let mut third = chart.lane_notes[Lane::Key1.index()][1].clone();
    third.id = NoteId(3);
    third.time = TimeUs(1_080_000);
    chart.lane_notes[Lane::Key1.index()].push(third);
    chart.total_notes = 3;
    let trains: [(&str, &[(bool, i64)]); 5] = [
        // 同じレーンで詰まった 3 つのノーツを、押して離しながら叩く。
        (
            "dense",
            &[
                (true, 1_000_000),
                (false, 1_010_000),
                (true, 1_040_000),
                (false, 1_050_000),
                (true, 1_080_000),
            ],
        ),
        // 同じ時刻の押下が続けて届く（同じフレームの複数入力）。
        ("same time", &[(true, 1_000_000), (true, 1_000_000), (true, 1_000_000)]),
        // 早押しの BAD のあとに、ちょうどの押下。
        ("early then on time", &[(true, 880_000), (true, 1_000_000)]),
        // 離してすぐ（数 ms）押し直す。
        ("quick repress", &[(true, 1_000_000), (false, 1_001_000), (true, 1_003_000)]),
        // 窓の外の空押しのあとに、ちょうどの押下。
        ("empty press first", &[(true, 400_000), (true, 1_000_000)]),
    ];
    for (name, train) in trains {
        let (mut built_in, mut plugin) = plugin_and_built_in_engines();
        let expected = run_input_train(&mut built_in, &chart, train, 1_500_000);
        let actual = run_input_train(&mut plugin, &chart, train, 1_500_000);
        assert_eq!(actual, expected, "{name}");
    }
}

/// RawInput を受け、frame の時間（60fps）で、押下・離しの辺を刻みの終わりへ遅らせるプラグイン。
/// `delay_release` が偽のときは、離しだけを出来事の時刻のまま返す。
fn raw_frame_wat(delay_release: bool) -> String {
    let release_time = if delay_release { "(local.get $f)" } else { "(i64.load (i32.const 1032))" };
    let wat = FIXED_WINDOW_WAT
        .replace(
            "(call $w (i32.const 2) (i32.const 20))",
            // callback_mask に RawInput を足し、time_mode = 1（60 / 1 fps）にする。
            "(call $w (i32.const 2) (i32.const 22)) (call $w (i32.const 3) (i32.const 1)) (call $w (i32.const 4) (i32.const 60)) (call $w (i32.const 5) (i32.const 1))",
        )
        .replace("(local $bestabs i32)", "(local $f i64) (local $bestabs i32)")
        .replace(
            "(if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
            &format!(
                "(if (i32.eq (local.get $kind) (i32.const 1)) (then
      (local.set $f (i64.div_s (i64.mul (i64.add (i64.div_s (i64.mul (i64.load (i32.const 1032)) (i64.const 60)) (i64.const 1000000)) (i64.const 1)) (i64.const 1000000)) (i64.const 60)))
      (i32.store (i32.const 2096) (i32.const 1))
      (i32.store (i32.const 2112) (i32.load (i32.const 1028)))
      (i32.store (i32.const 2116) (i32.load (i32.const 1048)))
      (i64.store (i32.const 2120)
        (select (local.get $f) {release_time} (i32.eqz (i32.load (i32.const 1048)))))
      (return (i32.const 0))))
    (if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))"
            ),
        );
    assert_ne!(wat, FIXED_WINDOW_WAT);
    wat
}

/// frame の時間で刻みの終わりへ遅らせた辺は、入力を受けた時点では判定せず、時刻に達したときに
/// 落とさず順に判定する。待っている間も、gameplay スレッドの起床は辺の時刻に合わせる。
#[test]
fn delayed_raw_input_edges_are_judged_once_their_time_comes() {
    for delay_release in [true, false] {
        let rule = load_wat(&raw_frame_wat(delay_release)).unwrap();
        let mut engine = JudgeEngine::new(windows());
        engine.install_plugin(rule.clone());
        engine.set_window_set(rule.windows());
        let chart = chart_with_two_taps(TimeUs(1_000_000), TimeUs(1_100_000));
        // 60fps の刻みの終わり（次の刻みの境目）。
        let boundary = TimeUs(1_016_666);

        assert!(engine.process_input(&chart, press(Lane::Key1, 1_000_000)).events.is_empty());
        assert!(
            engine
                .process_input(&chart, release_lane_at(Lane::Key1, TimeUs(1_004_000)))
                .events
                .is_empty()
        );
        assert_eq!(engine.plugin_deadline(), Some(boundary), "{delay_release}");
        // 刻みの終わりの前には、まだ処理しない。
        assert!(engine.process_misses(&chart, TimeUs(1_010_000)).events.is_empty());
        let events = engine.process_misses(&chart, TimeUs(1_020_000)).events;
        assert_eq!(events.len(), 1, "{delay_release}");
        assert_eq!((events[0].judge, events[0].note_id), (Judge::PGreat, Some(NoteId(1))));
        assert_eq!(engine.plugin_deadline(), None);

        // 2 つ目のノーツも同じ。
        engine.process_input(&chart, press(Lane::Key1, 1_100_000));
        let events = engine.process_misses(&chart, TimeUs(1_120_000)).events;
        assert_eq!((events[0].judge, events[0].note_id), (Judge::PGreat, Some(NoteId(2))));
        assert_eq!(engine.plugin_failure(), None);
    }
}

#[derive(Clone, Default)]
struct LogCapture(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for LogCapture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogCapture {
    type Writer = LogCapture;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// `run` の間にこのスレッドが出した warn 以上のログを返す。
fn capture_warnings(run: impl FnOnce()) -> String {
    // subscriber が1つだけだと、tracing は callsite を最初に踏んだスレッドの subscriber で
    // 有効かを決めて覚える。並行するテストが先に踏むと「無効」になり、ここのログが抜ける。
    // もう1つ生かしておくと、登録済みのすべての subscriber に尋ねるようになる。
    let _silent = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
    let capture = LogCapture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(capture.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .finish();
    tracing::subscriber::with_default(subscriber, run);
    let log = capture.0.lock().unwrap().clone();
    String::from_utf8(log).unwrap()
}

/// 同じ `warn!` を、subscriber の無い別のテストが先に踏んでも、こちらのログは取れる（Issue #284）。
#[test]
fn a_callsite_first_reached_on_another_thread_is_still_captured() {
    // このテストだけが通る callsite。必ず未登録の状態から始まる。
    fn warn_here() {
        tracing::warn!("first reached elsewhere");
    }
    let log = capture_warnings(|| {
        std::thread::spawn(warn_here).join().unwrap();
        warn_here();
    });
    assert_eq!(log.matches("first reached elsewhere").count(), 1, "{log}");
}

/// プラグインが失敗すると、以降の入力は判定されない。失敗は画面に出ないので、理由をログに 1 回だけ残す
/// （入力が抜けたように見える原因を、実機のログから追えるようにする。Issue #223）。
#[test]
fn plugin_failure_is_logged_once_with_its_reason() {
    let looping = FIXED_WINDOW_WAT.replace(
        "(if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
        "(if (i32.eq (local.get $kind) (i32.const 2)) (then (loop $l (br $l))))\n    (if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
    );
    let rule = load_wat(&looping).unwrap();
    let mut engine = JudgeEngine::new(windows());
    engine.install_plugin(rule.clone());
    engine.set_window_set(rule.windows());
    let chart = chart_with_two_taps(TimeUs(1_000_000), TimeUs(1_100_000));

    let log = capture_warnings(|| {
        assert!(engine.process_input(&chart, press(Lane::Key1, 1_000_000)).events.is_empty());
        // 失敗のあとの入力は、プラグインを呼ばずに捨てられる。ログは増えない。
        assert!(engine.process_input(&chart, press(Lane::Key1, 1_100_000)).events.is_empty());
    });
    assert!(engine.plugin_failure().is_some());
    assert_eq!(log.matches("judge plugin failed").count(), 1, "{log}");
    assert!(log.contains("press") && log.contains("fixed-window"), "{log}");
}

fn raw_frame_engine(delay_release: bool) -> JudgeEngine {
    let rule = load_wat(&raw_frame_wat(delay_release)).unwrap();
    let mut engine = JudgeEngine::new(windows());
    engine.install_plugin(rule.clone());
    engine.set_window_set(rule.windows());
    engine
}

/// 待たせた辺は、あとから届いた入力の辺より先に処理する（時刻の順）。
/// 刻みをまたいで次の入力が先に届いても、前の刻みの終わりの辺が後回しにならない（Issue #248）。
#[test]
fn a_delayed_edge_is_judged_before_a_later_raw_input_is_handled() {
    let chart = chart_with_two_taps(TimeUs(1_000_000), TimeUs(1_100_000));
    let mut engine = raw_frame_engine(false);
    assert!(engine.process_input(&chart, press(Lane::Key1, 1_000_000)).events.is_empty());
    assert_eq!(engine.plugin_deadline(), Some(TimeUs(1_016_666)));
    // 起床（process_misses）を待たずに、次の刻みの入力が届く。
    let outcome = engine.process_input(&chart, release_lane_at(Lane::Key1, TimeUs(1_020_000)));
    assert_eq!(engine.plugin_failure(), None);
    assert_eq!(outcome.events.len(), 1);
    assert_eq!(
        (outcome.events[0].judge, outcome.events[0].note_id),
        (Judge::PGreat, Some(NoteId(1)))
    );
    assert_eq!(engine.plugin_deadline(), None);
}

/// 同じ時刻の待ち辺と入力は、待ち辺が先（返された順）。
#[test]
fn a_delayed_edge_at_the_same_time_as_a_raw_input_goes_first() {
    let chart = chart_with_two_taps(TimeUs(1_000_000), TimeUs(1_100_000));
    let mut engine = raw_frame_engine(false);
    engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    let outcome = engine.process_input(&chart, release_lane_at(Lane::Key1, TimeUs(1_016_666)));
    assert_eq!(outcome.events.len(), 1);
    assert_eq!(outcome.events[0].note_id, Some(NoteId(1)));
}

/// 刻みの中のチャタリング（押下 → 数 ms で離し → 押下）。ホストは、プラグインが返した辺を
/// そのまま順に処理する。刻みの終わりに押下を 2 回返すプラグインでは、2 つのノーツを消す
/// （1 回にまとめるのはプラグインの責任。docs/judge-plugin-abi.md の「刻み内のチャタリング」）。
#[test]
fn chatter_inside_a_frame_is_run_edge_by_edge_as_the_plugin_returns_it() {
    let chart = chart_with_two_taps(TimeUs(1_000_000), TimeUs(1_010_000));
    // 押下 → 2ms で離し → 押下：辺は押下・離し・押下の 3 つ → 2 つのノーツが消える。
    let mut engine = raw_frame_engine(true);
    engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    engine.process_input(&chart, release_lane_at(Lane::Key1, TimeUs(1_002_000)));
    engine.process_input(&chart, press(Lane::Key1, 1_004_000));
    let events = engine.process_misses(&chart, TimeUs(1_020_000)).events;
    assert_eq!(engine.plugin_failure(), None);
    let notes: Vec<_> = events.iter().map(|e| e.note_id).collect();
    assert_eq!(notes, vec![Some(NoteId(1)), Some(NoteId(2))]);

    // チャタリング除去（bounce）が押し直しを捨てたあとの入力（押下 → 離し）は、1 つだけ。
    let mut engine = raw_frame_engine(true);
    engine.process_input(&chart, press(Lane::Key1, 1_000_000));
    engine.process_input(&chart, release_lane_at(Lane::Key1, TimeUs(1_002_000)));
    let events = engine.process_misses(&chart, TimeUs(1_020_000)).events;
    assert_eq!(events.iter().map(|e| e.note_id).collect::<Vec<_>>(), vec![Some(NoteId(1))]);
}
