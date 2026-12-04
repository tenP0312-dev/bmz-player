use super::*;
use crate::judge::engine::tests_support::load_wat;

/// 無限ループする Press を持つプラグイン（fuel 切れで失敗する）。
fn failing_plugin() -> Arc<crate::plugin_rule::PluginRule> {
    const WAT: &str = include_str!("../../../../bmz-judge-plugin/tests/plugins/fixed_window.wat");
    let looping = WAT.replace(
        "(if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
        "(if (i32.eq (local.get $kind) (i32.const 2)) (then (loop $l (br $l))))\n    (if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
    );
    load_wat(&looping).unwrap()
}

#[test]
fn installing_a_plugin_replaces_windows_gauge_and_score() {
    let mut session = session_with_autoplay(chart_with_keysound());
    let rule = failing_plugin();
    session.install_plugin_rule(rule.clone());

    assert_eq!(session.base_judge_windows.note.pgreat_us, 20_000);
    assert_eq!(session.judge.window_set.note.bad_slow_us, 150_000);
    assert_eq!(session.gauge.gauges.len(), 1);
    assert!((session.gauge.current().value - 20.0).abs() < 1e-4);
    assert!(session.score.point_table.is_some());
    assert_eq!(session.judge.plugin().map(|p| p.id()), Some("fixed-window"));
}

#[test]
fn a_failing_plugin_stops_the_play_without_panicking() {
    let mut session = session_with_autoplay(chart_with_keysound());
    session.install_plugin_rule(failing_plugin());
    let mut audio = TestAudio::default();

    // 押下でプラグインが fuel 切れになる。
    let input = bmz_core::input::InputEvent {
        source: InputSource::Human,
        lane: Lane::Key1,
        kind: bmz_core::input::InputKind::Press,
        time: TimeUs(0),
        device_kind: InputDeviceKind::Keyboard,
        scratch_direction: None,
    };
    session.judge.process_input(&session.chart.clone(), input);
    assert!(session.plugin_failure().is_some());

    advance_session_frame(&mut session, &mut audio);
    assert_eq!(session.state, PlayState::Failed);
    assert!(session.manually_stopped);
}
