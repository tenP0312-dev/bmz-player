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
