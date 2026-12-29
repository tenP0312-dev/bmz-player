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
    assert_eq!(session.judge.core.window_set.note.bad_slow_us, 150_000);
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

#[test]
fn plugin_overrides_change_gauge_score_and_combo_in_the_session() {
    let mut session = session_with_autoplay(chart_with_keysound());
    let rule = load_wat(&crate::judge::engine::tests_support::override_wat()).unwrap();
    session.install_plugin_rule(rule);
    let before = session.gauge.current().value;
    let make = |combo| {
        let mut e = JudgementEvent::new(
            Some(NoteId(1)),
            Lane::Key1,
            Judge::PGreat,
            TimingSide::Fast,
            TimeUs(-1),
            TimeUs(0),
        );
        e.overrides = crate::judge::model::JudgementOverrides {
            gauge_delta: Some(555),
            gauge_basis: Default::default(),
            score_delta: Some(-42),
            combo,
        };
        e
    };
    use crate::judge::model::ComboOverride;
    let outcome = |e| JudgeOutcome { events: vec![e], ..Default::default() };
    // 表なら PG は +1.00% のはずだが、上書きの +5.55% が使われる。
    apply_judge_outcome(&mut session, outcome(make(ComboOverride::Increase)));
    assert!((session.gauge.current().value - (before + 5.55)).abs() < 1e-3);
    assert_eq!((session.score.combo, session.score.points), (1, -42));
    apply_judge_outcome(&mut session, outcome(make(ComboOverride::Keep)));
    assert_eq!(session.score.combo, 1);
    apply_judge_outcome(&mut session, outcome(make(ComboOverride::Break)));
    assert_eq!(session.score.combo, 0);
    assert_eq!(session.score.max_combo, 1);
    assert_eq!(session.score.points, -126);
}

#[test]
fn plugin_mine_gauge_change_replaces_the_note_damage() {
    let mut session = session_with_autoplay(chart_with_keysound());
    session.install_plugin_rule(failing_plugin());
    let before = session.gauge.current().value;
    let hit = |gauge_delta| crate::judge::model::MineHitEvent {
        note_id: NoteId(1),
        lane: Lane::Key1,
        damage: 10.0,
        gauge_delta,
        gauge_basis: Default::default(),
        sound: None,
        time: TimeUs(0),
    };
    let outcome = |hit| JudgeOutcome { mine_hits: vec![hit], ..Default::default() };
    apply_judge_outcome(&mut session, outcome(hit(None)));
    assert!((session.gauge.current().value - (before - 10.0)).abs() < 1e-3);
    apply_judge_outcome(&mut session, outcome(hit(Some(-250))));
    assert!((session.gauge.current().value - (before - 12.5)).abs() < 1e-3);
}

#[test]
fn plugin_tick_gauge_delta_is_applied_instead_of_the_hcn_table() {
    let mut session = session_with_autoplay(chart_with_keysound());
    session.install_plugin_rule(failing_plugin());
    let before = session.gauge.current().value;
    let tick = |gauge_delta| crate::judge::model::HoldGaugeEvent {
        start_note_id: NoteId(1),
        lane: Lane::Key1,
        time: TimeUs(100_000),
        increase: true,
        judge: None,
        gauge_delta,
        gauge_basis: Default::default(),
    };
    let outcome = |tick| JudgeOutcome { hold_ticks: vec![tick], ..Default::default() };
    apply_judge_outcome(&mut session, outcome(tick(Some(-300))));
    assert!((session.gauge.current().value - (before - 3.0)).abs() < 1e-3);
}

#[test]
fn plugin_gauge_change_can_be_a_ratio_of_the_current_or_remaining_gauge() {
    use bmz_judge_plugin::{GaugeBasis, GaugeBelow, GaugeScale};
    let tick = |gauge_delta, gauge_basis| crate::judge::model::HoldGaugeEvent {
        start_note_id: NoteId(1),
        lane: Lane::Key1,
        time: TimeUs(100_000),
        increase: true,
        judge: None,
        gauge_delta: Some(gauge_delta),
        gauge_basis,
    };
    let outcome = |tick| JudgeOutcome { hold_ticks: vec![tick], ..Default::default() };
    // ゲージは 20.00%（最大 100.00%）から始まる。
    let mut session = session_with_autoplay(chart_with_keysound());
    session.install_plugin_rule(failing_plugin());
    let before = session.gauge.current().value;
    assert!((before - 20.0).abs() < 1e-3);
    // 今の値の -10%（20.00% × -0.1 = -2.00%）。
    apply_judge_outcome(
        &mut session,
        outcome(tick(-1_000, GaugeBasis::new(GaugeScale::OfCurrent))),
    );
    assert!((session.gauge.current().value - 18.0).abs() < 1e-3);
    // 残りの 25%（(100 - 18)% × 0.25 = 20.50%）。
    apply_judge_outcome(
        &mut session,
        outcome(tick(2_500, GaugeBasis::new(GaugeScale::OfRemaining))),
    );
    assert!((session.gauge.current().value - 38.5).abs() < 1e-3);
    // 絶対値は今までどおり。
    apply_judge_outcome(&mut session, outcome(tick(-500, GaugeBasis::new(GaugeScale::Absolute))));
    assert!((session.gauge.current().value - 33.5).abs() < 1e-3);
    // 条件つき（Issue #123）：今の値（33.50%）がしきい値より下なら、「下の量」を使う。
    let below = |threshold, delta| GaugeBasis {
        scale: GaugeScale::Absolute,
        below: Some(GaugeBelow { threshold, delta }),
    };
    // しきい値 30.00% より上（33.50%）：通常の量（-1.00%）。
    apply_judge_outcome(&mut session, outcome(tick(-100, below(3_000, -50))));
    assert!((session.gauge.current().value - 32.5).abs() < 1e-3);
    // しきい値 40.00% より下（32.50%）：下の量（-0.50%）。
    apply_judge_outcome(&mut session, outcome(tick(-100, below(4_000, -50))));
    assert!((session.gauge.current().value - 32.0).abs() < 1e-3);
    // 値と等しいときは「下」ではない（しきい値 32.00%、今 32.00%）：通常の量。
    apply_judge_outcome(&mut session, outcome(tick(-100, below(3_200, -50))));
    assert!((session.gauge.current().value - 31.0).abs() < 1e-3);
}

#[test]
fn total_judgments_counts_both_ends_of_long_notes() {
    let mut chart = chart_with_keysound();
    chart.total_notes = 1;
    assert_eq!(total_judgments(&chart), 1);
    let note = |id, kind, time| NoteEvent {
        id: NoteId(id),
        lane: Lane::Key2,
        kind,
        tick: ChartTick(0),
        sub_tick: 0,
        time: TimeUs(time),
        sound: None,
        layered_sounds: Vec::new(),
        damage: None,
    };
    // 長いノーツ 2 本（始点は総ノーツ数に入っている）と、地雷 1 つ。
    chart.lane_notes[Lane::Key2.index()].extend([
        note(2, NoteKind::LongStart, 1_000),
        note(3, NoteKind::LongEnd, 2_000),
        note(4, NoteKind::LongStart, 3_000),
        note(5, NoteKind::LongEnd, 4_000),
    ]);
    chart.total_notes = 3;
    assert_eq!(total_judgments(&chart), 5);
}

#[test]
fn installing_a_plugin_uses_the_chosen_gauge_kind() {
    let wat = include_str!("../../../../bmz-judge-plugin/tests/plugins/fixed_window.wat");
    // 種類を 1 つだけ宣言する（基本のゲージの語と同じ値）。
    let marker = "(call $w (i32.const 54) (i32.const 56))";
    let mut body = vec![
        "(call $w (i32.const 64) (i32.const 1))".to_string(),
        "(call $w (i32.const 65) (i32.const 0))".to_string(),
    ];
    for (j, v) in [
        (6, 31),
        (7, 3),
        (8, 7000),
        (9, 0),
        (10, 10000),
        (11, 0),
        (12, 2),
        (13, 300),
        (14, 100),
        (15, 100),
        (16, 100),
        (17, 50),
        (18, -200),
        (19, -400),
        (20, -100),
    ] {
        body.push(format!("(call $w (i32.const {}) (i32.const {v}))", 64 + 8 + j));
    }
    // 基本の語も、その種類にそろえる。
    for (i, v) in [(42, 7000), (43, 0), (44, 10000), (45, 0), (46, 1)] {
        body.push(format!("(call $w (i32.const {i}) (i32.const {v}))"));
    }
    let at = 2048 + 256 + 8 * 4;
    let wat = wat.replace(marker, &format!("{marker}\n{}", body.join("\n"))).replacen(
        "(memory (export \"memory\") 1)",
        &format!("(memory (export \"memory\") 1)\n(data (i32.const {at}) \"Solo\")"),
        1,
    );
    let rule = load_wat(&wat).unwrap();
    let mut session = session_with_autoplay(chart_with_keysound());
    session.install_plugin_rule(rule);
    let gauge = session.gauge.current();
    assert!((gauge.value - 70.0).abs() < 1e-4);
    assert_eq!(gauge.definition.gauge_type, bmz_core::clear::GaugeType::Hard);
    assert_eq!(gauge.definition.fail_on_floor, Some(true));
    assert!((gauge.definition.death - 3.0).abs() < 1e-4);
}

/// RawInput を受けるプラグインのときだけ、入力のチャタリングを 1 回の押下にまとめる（Issue #248）。
#[test]
fn raw_input_plugins_merge_input_chatter_and_others_do_not() {
    let mut session = session_with_autoplay(chart_with_keysound());
    session.install_plugin_rule(failing_plugin());
    assert!(!session.input_system.bounce_filter.merge_release());

    const WAT: &str = include_str!("../../../../bmz-judge-plugin/tests/plugins/fixed_window.wat");
    let raw = WAT.replace(
        "(call $w (i32.const 2) (i32.const 20))",
        "(call $w (i32.const 2) (i32.const 22)) (call $w (i32.const 3) (i32.const 1)) (call $w (i32.const 4) (i32.const 60)) (call $w (i32.const 5) (i32.const 1))",
    );
    assert_ne!(raw, WAT);
    let mut session = session_with_autoplay(chart_with_keysound());
    session.install_plugin_rule(load_wat(&raw).unwrap());
    assert!(session.input_system.bounce_filter.merge_release());
}
