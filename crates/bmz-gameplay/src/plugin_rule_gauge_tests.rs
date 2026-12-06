//! 判定プラグインのゲージの種類（Issue #145）：宣言から作るゲージの動き。
//! テスト用のプラグインは、`fixed_window.wat` に種類の宣言を足して、この中で作る。

use bmz_core::clear::{ClearType, GaugeType};
use bmz_core::judge::Judge;
use bmz_core::lane::Lane;
use bmz_judge_plugin::{Event, EventKind};

use crate::gauge::GaugeState;
use crate::judge::engine::tests_support::load_wat;
use crate::plugin_rule::{PluginRule, PluginRuleError};

const FIXED_WINDOW_WAT: &str =
    include_str!("../../bmz-judge-plugin/tests/plugins/fixed_window.wat");

/// 一覧の語（答えの先頭から 256 バイト後 = 語 64〜）を書く WAT。
fn kind_word(index: usize, value: i32) -> String {
    format!("(call $w (i32.const {}) (i32.const {value}))", 64 + index)
}

fn kind_field(kind: usize, j: usize, value: i32) -> String {
    kind_word(8 + kind * 22 + j, value)
}

fn kind_name(kind: usize, name: &str) -> String {
    let at = 2048 + 256 + (8 + kind * 22) * 4;
    format!("(data (i32.const {at}) \"{name}\")")
}

/// 種類の宣言。`(id, name, display, initial, min, max, border, fail_mode, fail_below, display_step, delta)`。
type Kind = (i32, &'static str, i32, i32, i32, i32, i32, i32, i32, i32, [i32; 6]);

/// 種類を宣言するプラグイン。基本のゲージの語は、`fixed_window.wat` の値 = 最初の種類にそろえておく。
fn plugin_with_kinds(
    kinds: &[Kind],
    default: i32,
) -> Result<std::sync::Arc<PluginRule>, PluginRuleError> {
    let mut words = vec![kind_word(0, kinds.len() as i32), kind_word(1, default)];
    let mut data = Vec::new();
    for (i, k) in kinds.iter().enumerate() {
        let (id, name, display, initial, min, max, border, fail, below, step, delta) = *k;
        for (j, v) in [
            (6, id),
            (7, display),
            (8, initial),
            (9, min),
            (10, max),
            (11, border),
            (12, fail),
            (13, below),
            (14, step),
        ] {
            words.push(kind_field(i, j, v));
        }
        for (j, d) in delta.iter().enumerate() {
            words.push(kind_field(i, 15 + j, *d));
        }
        data.push(kind_name(i, name));
    }
    let marker = "(call $w (i32.const 54) (i32.const 56))";
    let wat = FIXED_WINDOW_WAT.replace(marker, &format!("{marker}\n{}", words.join("\n")));
    let wat = wat.replacen(
        "(memory (export \"memory\") 1)",
        &format!("(memory (export \"memory\") 1)\n{}", data.join("\n")),
        1,
    );
    load_wat(&wat)
}

// 基本の語（fixed_window.wat）と同じ値：初期 20%、下限 0、最大 100%、クリア 80%、delta は PG 1% … POOR -4%。
const BASE_DELTA: [i32; 6] = [100, 100, 50, -200, -400, -100];

/// 4 種類：回復型（下限 0）・生存型（2% 未満で失敗）・下限つきの回復型（5% 刻みの表示）・0 で失敗する型。
fn four_kinds() -> std::sync::Arc<PluginRule> {
    plugin_with_kinds(
        &[
            (11, "Recover", 2, 2000, 0, 10000, 8000, 0, 0, 0, BASE_DELTA),
            (12, "Survive", 3, 10000, 0, 10000, 0, 2, 200, 0, [0, 0, 0, -500, -1000, -500]),
            (13, "Floor", 1, 3000, 500, 10000, 7000, 0, 0, 500, [100, 100, 50, -2000, -2000, -100]),
            (14, "Zero", 4, 100, 0, 10000, 0, 1, 0, 0, [0, 0, 0, -50, -50, -50]),
        ],
        0,
    )
    .unwrap()
}

fn gauge_of(rule: &PluginRule, id: Option<u16>) -> GaugeState {
    rule.set_gauge_kind(id).unwrap();
    rule.gauge_state()
}

#[test]
fn the_default_kind_is_used_until_the_player_chooses() {
    let rule = four_kinds();
    assert_eq!(rule.selected_gauge_kind().map(|k| k.id), Some(11));
    let g = rule.gauge_state();
    assert_eq!((g.current().definition.gauge_type, g.current().value), (GaugeType::Normal, 20.0));
    // 選ぶと、その種類で作る。`None` に戻せば既定。
    let g = gauge_of(&rule, Some(12));
    assert_eq!((g.current().definition.gauge_type, g.current().value), (GaugeType::Hard, 100.0));
    assert_eq!(rule.selected_gauge_kind().map(|k| k.name.as_str()), Some("Survive"));
    assert_eq!(gauge_of(&rule, None).current().definition.gauge_type, GaugeType::Normal);
    // 宣言に無い id は断る（選んだ種類は変わらない）。
    assert!(matches!(rule.set_gauge_kind(Some(99)), Err(PluginRuleError::UnknownGaugeKind(99))));
    assert_eq!(rule.selected_gauge_kind().map(|k| k.id), Some(11));
}

#[test]
fn each_kind_builds_its_own_initial_floor_border_and_skin_type() {
    let rule = four_kinds();
    let cases = [
        (11, GaugeType::Normal, ClearType::Normal, 20.0, 0.0, 80.0, false),
        (12, GaugeType::Hard, ClearType::Hard, 100.0, 0.0, 0.0, true),
        (13, GaugeType::Easy, ClearType::Easy, 30.0, 5.0, 70.0, false),
        (14, GaugeType::ExHard, ClearType::ExHard, 1.0, 0.0, 0.0, true),
    ];
    for (id, gauge_type, clear, init, min, border, fails) in cases {
        let g = gauge_of(&rule, Some(id));
        let d = &g.current().definition;
        assert_eq!(d.gauge_type, gauge_type, "{id}");
        assert_eq!(d.clear_type, Some(clear), "{id}");
        assert_eq!((g.current().value, d.init, d.min, d.border), (init, init, min, border), "{id}");
        assert_eq!(d.fail_on_floor, Some(fails), "{id}");
        assert_eq!(g.selected, gauge_type, "{id}");
    }
    // 判定ごとの増減も種類ごと。
    let mut g = gauge_of(&rule, Some(12));
    g.apply_judge(Judge::Bad, 1.0);
    assert!((g.current().value - 95.0).abs() < 1e-4);
}

#[test]
fn a_recovery_kind_never_fails_and_can_climb_from_its_floor() {
    let rule = four_kinds();
    // 下限 0 の回復型：0 になっても失敗ではなく、また増える。
    let mut g = gauge_of(&rule, Some(11));
    g.apply_delta(-5_000);
    assert_eq!(g.current().value, 0.0);
    assert!(!g.current_closes_play_on_zero());
    assert!(!g.reached_zero);
    g.apply_delta(300);
    assert!((g.current().value - 3.0).abs() < 1e-4);
    assert!(!g.current().is_qualified());
    g.apply_delta(7_700);
    assert!(g.current().is_qualified());

    // 下限つき：5% より下がらず、失敗しない。
    let mut g = gauge_of(&rule, Some(13));
    for _ in 0..5 {
        g.apply_judge(Judge::Bad, 1.0);
    }
    assert_eq!(g.current().value, 5.0);
    assert!(!g.current_closes_play_on_zero());
    assert!(!g.reached_zero);
}

#[test]
fn a_failing_kind_fails_below_its_threshold_and_continues_at_exactly_the_threshold() {
    let rule = four_kinds();
    let mut g = gauge_of(&rule, Some(12));
    // 100% → 3%、続けて 2% ちょうど（続く）。
    g.apply_delta(-9_700);
    assert!((g.current().value - 3.0).abs() < 1e-6);
    g.apply_delta(-100);
    assert!((g.current().value - 2.0).abs() < 1e-6);
    assert!(!g.current_closes_play_on_zero(), "exactly at the threshold continues");
    // 1.99% は 2% 未満なので、0 にして失敗。
    g.apply_delta(-1);
    assert_eq!(g.current().value, 0.0);
    assert!(g.current_closes_play_on_zero());
    assert!(g.reached_zero);
    // 失敗したあとは回復しない。
    g.apply_delta(500);
    assert_eq!(g.current().value, 0.0);
    assert!(!g.current().is_qualified());
}

#[test]
fn small_steps_do_not_drift_across_the_failure_threshold() {
    // 1/10000 の増減を何度も足して、しきい値ちょうどの値になっても、f32 の誤差で落ちない。
    let rule = four_kinds();
    let mut g = gauge_of(&rule, Some(12));
    g.apply_delta(-9_900); // 1.00% … しきい値 2% 未満なので失敗
    assert_eq!(g.current().value, 0.0);
    let mut g = gauge_of(&rule, Some(12));
    g.apply_delta(-9_800);
    assert!((g.current().value - 2.0).abs() < 1e-6);
    for _ in 0..30 {
        g.apply_delta(1);
        g.apply_delta(-1);
    }
    assert!(!g.current_closes_play_on_zero());
    assert!((g.current().value - 2.0).abs() < 1e-6);
}

#[test]
fn a_zero_failing_kind_fails_only_at_zero() {
    let rule = four_kinds();
    let mut g = gauge_of(&rule, Some(14));
    assert!((g.current().value - 1.0).abs() < 1e-6);
    g.apply_delta(-50);
    assert!(!g.current_closes_play_on_zero());
    g.apply_delta(-50);
    assert_eq!(g.current().value, 0.0);
    assert!(g.current_closes_play_on_zero());
}

#[test]
fn clear_follows_the_border_and_the_lamp_of_the_display_type() {
    let rule = four_kinds();
    let mut g = gauge_of(&rule, Some(13));
    assert!(!g.result_gauge().is_qualified());
    g.apply_delta(4_000); // 30% + 40% = 70%（ちょうどクリアの値）
    assert!(g.result_gauge().is_qualified());
    assert_eq!(g.result_gauge().definition.clear_type, Some(ClearType::Easy));
    g.apply_delta(-1);
    assert!(!g.result_gauge().is_qualified());
    // 生存型：クリアの値 0 は「失敗していなければクリア」。
    let g = gauge_of(&rule, Some(12));
    assert!(g.result_gauge().is_qualified());
}

#[test]
fn display_rounds_down_to_the_step_without_changing_the_real_value() {
    let rule = four_kinds();
    let mut g = gauge_of(&rule, Some(13));
    assert_eq!(g.current().display_value(), 30.0);
    g.apply_delta(4_240); // 72.40%
    assert!((g.current().value - 72.4).abs() < 1e-4);
    assert!((g.current().display_value() - 70.0).abs() < 1e-4);
    g.apply_delta(260); // 75.00%：刻みちょうどは下に落ちない
    assert!((g.current().display_value() - 75.0).abs() < 1e-4);
    // 刻みが 0 の種類は、そのまま。
    let mut g = gauge_of(&rule, Some(11));
    g.apply_delta(123);
    assert!((g.current().display_value() - 21.23).abs() < 1e-4);
}

#[test]
fn a_plugin_without_kinds_keeps_the_legacy_gauge() {
    let rule = load_wat(FIXED_WINDOW_WAT).unwrap();
    assert!(rule.selected_gauge_kind().is_none());
    // 宣言が無いので、選ぶ id はどれも断る。`None` は受け付ける。
    assert!(rule.set_gauge_kind(Some(1)).is_err());
    assert!(rule.set_gauge_kind(None).is_ok());
    let g = rule.gauge_state();
    let d = &g.current().definition;
    assert_eq!((d.gauge_type, d.clear_type), (GaugeType::Normal, Some(ClearType::Normal)));
    assert_eq!((d.fail_on_floor, d.display_step, d.death), (None, 0.0, 0.0));
    assert_eq!((d.init, d.min, d.max, d.border), (20.0, 0.0, 100.0, 80.0));
    // 今までと同じ：0 で止まる（回復しない）、0 で失敗しない型（Normal）。
    let mut g = g;
    g.apply_delta(-5_000);
    assert_eq!(g.current().value, 0.0);
    g.apply_delta(500);
    assert_eq!(g.current().value, 0.0);
}

/// 要求の位置 32（総判定数）と 60（選んだ種類）が、プラグインに届く。
/// プラグインは、レーンが 0 なら位置 60、そうでなければ位置 32 を、ゲージの増減として返す。
fn echo_plugin() -> std::sync::Arc<PluginRule> {
    let (words, data) = {
        let mut w = vec![kind_word(0, 2), kind_word(1, 0)];
        let mut d = Vec::new();
        for (i, id) in [21, 22].into_iter().enumerate() {
            for (j, v) in [(6, id), (7, 2), (8, 2000), (9, 0), (10, 10000), (11, 8000)] {
                w.push(kind_field(i, j, v));
            }
            d.push(kind_name(i, if i == 0 { "A" } else { "B" }));
        }
        (w.join("\n"), d.join("\n"))
    };
    let wat = format!(
        r#"(module
  (memory (export "memory") 1)
  {data}
  (func (export "bmz_abi_version") (result i32) i32.const 0)
  (func (export "bmz_io_ptr") (result i32) i32.const 1024)
  (func (export "bmz_io_len") (result i32) i32.const 2048)
  (func $w (param $i i32) (param $v i32)
    (i32.store (i32.add (i32.const 2048) (i32.mul (local.get $i) (i32.const 4))) (local.get $v)))
  (func (export "bmz_init") (result i32)
    (call $w (i32.const 2) (i32.const 4))
    (call $w (i32.const 10) (i32.const 1))
    (call $w (i32.const 16) (i32.const 1000)) (call $w (i32.const 17) (i32.const 1000))
    (call $w (i32.const 42) (i32.const 2000))
    (call $w (i32.const 44) (i32.const 10000))
    (call $w (i32.const 45) (i32.const 8000))
    {words}
    i32.const 0)
  (func (export "bmz_event") (result i32)
    (memory.fill (i32.const 2048) (i32.const 0) (i32.const 64))
    (i64.store (i32.const 2088) (i64.const -1))
    (i32.store (i32.const 2076) (i32.const 1))
    (if (i32.eqz (i32.load (i32.const 1028)))
      (then (i32.store (i32.const 2072) (i32.load (i32.const 1084))))
      (else (i32.store (i32.const 2072) (i32.load (i32.const 1056)))))
    i32.const 0))"#
    );
    load_wat(&wat).unwrap()
}

#[test]
fn the_host_tells_the_plugin_the_chosen_kind_and_the_total_judgments() {
    let rule = echo_plugin();
    rule.set_total_judgments(1234);
    let event = |lane| {
        let event = Event::new(EventKind::Press, lane, 1_000);
        rule.call(&event).unwrap().gauge_delta
    };
    // 選ばなければ既定（A = 21）。
    assert_eq!(event(Lane::Scratch), Some(21));
    assert_eq!(event(Lane::Key1), Some(1234));
    rule.set_gauge_kind(Some(22)).unwrap();
    assert_eq!(
        rule.call(&Event::new(EventKind::Press, Lane::Scratch, 1_000)).unwrap().gauge_delta,
        Some(22)
    );
}
