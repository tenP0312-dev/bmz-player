use bmz_core::judge::Judge;

use super::*;

const ALL_JUDGES: [Judge; 6] =
    [Judge::PGreat, Judge::Great, Judge::Good, Judge::Bad, Judge::Poor, Judge::EmptyPoor];

fn state(gauge: GaugeType, total_notes: u32) -> GaugeState {
    state_with(gauge, GaugeAutoShiftMode::Off, total_notes, RuleKeyMode::K7)
}

fn state_with(
    gauge: GaugeType,
    mode: GaugeAutoShiftMode,
    total_notes: u32,
    key_mode: RuleKeyMode,
) -> GaugeState {
    GaugeState::new_with_auto_shift_property_and_rule_mode_and_keymode(
        gauge,
        mode,
        // `#TOTAL` は使わない。
        999.0,
        total_notes,
        GaugeProperty::from_keymode(key_mode),
        RuleMode::NantokaMania,
        key_mode,
    )
}

fn units(state: &GaugeState) -> i32 {
    units_of_percent(state.current().value)
}

fn set_units(state: &mut GaugeState, units: i32) {
    state.set_initial_value(percent_of_units(units));
}

/// `from` から 1 回判定したあとの単位数。
fn after(gauge: GaugeType, total_notes: u32, from: i32, judge: Judge) -> i32 {
    let mut state = state(gauge, total_notes);
    set_units(&mut state, from);
    assert_eq!(units(&state), from);
    state.apply_judge(judge, 1.0);
    units(&state)
}

#[test]
fn recovery_uses_a_third_of_the_notes_above_350() {
    // (N, PG・GR, GD)。E = N < 350 なら N、以上なら 350 + (N - 350) / 3。
    for (notes, pg, gd) in [
        (0, 0, 0),
        (100, 133, 66),
        (349, 38, 19),
        (350, 38, 19),
        (352, 38, 19),
        (353, 37, 18),
        (10_000, 3, 1),
    ] {
        for gauge in [GaugeType::Normal, GaugeType::Easy, GaugeType::AssistEasy] {
            let delta = |judge| after(gauge, notes, 2000, judge) - 2000;
            assert_eq!(delta(Judge::PGreat), pg, "{notes} {gauge:?}");
            assert_eq!(delta(Judge::Great), pg, "{notes} {gauge:?}");
            assert_eq!(delta(Judge::Good), gd, "{notes} {gauge:?}");
        }
    }
}

#[test]
fn every_gauge_applies_its_table() {
    use GaugeType::{AssistEasy, Class, Easy, ExHard, Hard, Normal};
    for (gauge, expected) in [
        (Normal, [38, 38, 19, -100, -300, -100]),
        (Easy, [38, 38, 19, -80, -240, -80]),
        (AssistEasy, [38, 38, 19, -80, -240, -80]),
        (Hard, [8, 8, 0, -250, -450, -250]),
        (ExHard, [8, 8, 0, -500, -900, -500]),
        (Class, [8, 8, 2, -85, -125, -85]),
    ] {
        for (judge, delta) in ALL_JUDGES.into_iter().zip(expected) {
            assert_eq!(after(gauge, 350, 3000, judge) - 3000, delta, "{gauge:?} {judge:?}");
        }
    }
}

#[test]
fn initial_values_borders_and_display_step() {
    for (gauge, initial, border) in [
        (GaugeType::Normal, 1100, 4000),
        (GaugeType::Easy, 1100, 4000),
        (GaugeType::AssistEasy, 1100, 3000),
        (GaugeType::Hard, 5000, 0),
        (GaugeType::ExHard, 5000, 0),
        (GaugeType::Class, 5000, 0),
    ] {
        let mut state = state(gauge, 500);
        assert_eq!(units(&state), initial, "{gauge:?}");
        assert_eq!(units_of_percent(state.current().definition.border), border);
        assert_eq!(state.current().definition.max, 100.0);
        if border > 0 {
            set_units(&mut state, border - 1);
            assert!(!state.current().is_qualified(), "{gauge:?}");
            set_units(&mut state, border);
            assert!(state.current().is_qualified(), "{gauge:?}");
        }
        // 画面の数字は 2% 刻みで切り捨て、判定に使う値はそのまま。
        set_units(&mut state, 3999);
        assert_eq!(state.current().display_value(), 78.0);
        assert!((state.current().value - 79.98).abs() < 1e-4);
    }
}

#[test]
fn hard_and_class_halve_the_damage_below_1666_units() {
    for (gauge, full, half) in [
        (GaugeType::Hard, (-250, -450), (-125, -225)),
        (GaugeType::Class, (-85, -125), (-42, -62)),
        (GaugeType::ExHard, (-500, -900), (-500, -900)),
    ] {
        for (from, (bad, poor)) in [(1666, full), (1665, half)] {
            assert_eq!(after(gauge, 500, from, Judge::Bad) - from, bad, "{gauge:?} {from}");
            assert_eq!(after(gauge, 500, from, Judge::EmptyPoor) - from, bad, "{gauge:?} {from}");
            assert_eq!(after(gauge, 500, from, Judge::Poor) - from, poor, "{gauge:?} {from}");
        }
    }
}

#[test]
fn hard_gauges_fail_below_100_units_and_the_others_keep_their_floor() {
    // HARD の 225 は、半分の -125 でちょうど 100 になり続く。224 は 99 なので 0。
    assert_eq!(after(GaugeType::Hard, 500, 225, Judge::Bad), 100);
    assert_eq!(after(GaugeType::Hard, 500, 224, Judge::Bad), 0);
    assert_eq!(after(GaugeType::ExHard, 500, 600, Judge::Bad), 100);
    assert_eq!(after(GaugeType::ExHard, 500, 599, Judge::Bad), 0);
    // 段位は 0 以下で失敗する。
    assert_eq!(after(GaugeType::Class, 500, 43, Judge::Bad), 1);
    assert_eq!(after(GaugeType::Class, 500, 42, Judge::Bad), 0);
    for gauge in [GaugeType::Normal, GaugeType::Easy, GaugeType::AssistEasy] {
        assert_eq!(after(gauge, 500, 150, Judge::Poor), 100, "{gauge:?}");
        assert_eq!(after(gauge, 500, 100, Judge::Bad), 100, "{gauge:?}");
    }
    let mut hard = state(GaugeType::Hard, 500);
    set_units(&mut hard, 200);
    hard.apply_judge(Judge::Poor, 1.0);
    assert!(hard.current_closes_play_on_zero());
    hard.apply_judge(Judge::PGreat, 1.0);
    assert_eq!(units(&hard), 0, "a failed gauge stays at zero");
}

#[test]
fn hazard_and_the_ex_course_gauges_keep_the_dx_values() {
    let dx = |gauge| {
        GaugeState::new_with_property_and_rule_mode_and_keymode(
            gauge,
            999.0,
            500,
            GaugeProperty::SevenKeys,
            RuleMode::Dx,
            RuleKeyMode::K7,
        )
    };
    for gauge in [GaugeType::Hazard, GaugeType::ExClass, GaugeType::ExHardClass] {
        let new = state(gauge, 500);
        let old = dx(gauge);
        assert_eq!(new.current().definition.values, old.current().definition.values);
        assert_eq!(new.current().definition.guts, old.current().definition.guts);
        assert_eq!(new.current().definition.units, None);
    }
}

#[test]
fn nine_keys_use_the_dx_pop_gauges() {
    for gauge in [GaugeType::Normal, GaugeType::Hard, GaugeType::Hazard, GaugeType::Class] {
        let new = state_with(gauge, GaugeAutoShiftMode::Off, 1600, RuleKeyMode::K9);
        let dx = GaugeState::new_with_property_and_rule_mode_and_keymode(
            gauge,
            999.0,
            1600,
            GaugeProperty::Pms,
            RuleMode::Dx,
            RuleKeyMode::K9,
        );
        assert_eq!(new, dx, "{gauge:?}");
    }
}

#[test]
fn auto_shift_and_course_carry_work_with_the_integer_gauges() {
    let mut shift =
        state_with(GaugeType::Hard, GaugeAutoShiftMode::HardToGroove, 500, RuleKeyMode::K7);
    for _ in 0..40 {
        shift.apply_judge(Judge::Poor, 1.0);
    }
    assert_eq!(shift.selected, GaugeType::Normal);
    assert_eq!(units(&shift), 100);

    let mut best =
        state_with(GaugeType::ExHard, GaugeAutoShiftMode::BestClear, 500, RuleKeyMode::K7);
    assert_eq!(best.selected, GaugeType::Hazard);
    best.apply_judge(Judge::Bad, 1.0);
    assert_eq!(best.selected, GaugeType::ExHard);
    assert_eq!(units(&best), 4500);

    let mut first = state(GaugeType::Class, 500);
    first.apply_judge(Judge::Bad, 1.0);
    first.apply_judge(Judge::Poor, 1.0);
    let mut next = state(GaugeType::Class, 2000);
    next.set_initial_values(&first.carry_values());
    assert_eq!(units(&next), 5000 - 85 - 125);
    next.apply_judge(Judge::Good, 1.0);
    assert_eq!(units(&next), 5000 - 85 - 125 + 2);
}

/// 単位数の整数計算を書き下したもの。ゲージの値は `f32` の % で持つので、ずれないことを確かめる。
fn reference(gauge: GaugeType, notes: u32, current: i32, judge: Judge, half_rate: bool) -> i32 {
    let e = if notes < 350 { notes } else { 350 + (notes - 350) / 3 };
    let rec = |n: u32| n.checked_div(6 * e).unwrap_or(0) as i32;
    let index = GaugeJudgeIndex::from(judge) as usize;
    let table = match gauge {
        GaugeType::Normal => [rec(80_000), rec(80_000), rec(40_000), -100, -300, -100],
        GaugeType::Easy | GaugeType::AssistEasy => {
            [rec(80_000), rec(80_000), rec(40_000), -80, -240, -80]
        }
        GaugeType::Hard => [8, 8, 0, -250, -450, -250],
        GaugeType::ExHard => [8, 8, 0, -500, -900, -500],
        _ => [8, 8, 2, -85, -125, -85],
    };
    let mut delta = if half_rate { table[index] / 2 } else { table[index] };
    if delta < 0 && current < 1666 && matches!(gauge, GaugeType::Hard | GaugeType::Class) {
        delta /= 2;
    }
    let groove = matches!(gauge, GaugeType::Normal | GaugeType::Easy | GaugeType::AssistEasy);
    let failed = !groove && current <= 0;
    if failed {
        return current;
    }
    let mut next = (current + delta).clamp(if groove { 100 } else { 0 }, 5000);
    if matches!(gauge, GaugeType::Hard | GaugeType::ExHard) && next < 100 {
        next = 0;
    }
    next
}

#[test]
fn the_float_values_never_drift_from_the_integer_calculation() {
    for units in 0..=5000 {
        assert_eq!(units_of_percent(percent_of_units(units)), units);
    }
    let gauges = [
        GaugeType::Normal,
        GaugeType::Easy,
        GaugeType::AssistEasy,
        GaugeType::Hard,
        GaugeType::ExHard,
        GaugeType::Class,
    ];
    let mut seed = 0x9e37_79b9_u64;
    for notes in [0, 1, 7, 349, 350, 1_000, 3_000, 100_000] {
        for gauge in gauges {
            let mut state = state(gauge, notes);
            let mut expected = units(&state);
            for _ in 0..3_000 {
                seed = seed.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(1);
                // 回復寄りの並びにして、上下の境目を何度も通す。
                let roll = (seed >> 32) % 100;
                let judge = match roll {
                    0..=44 => Judge::PGreat,
                    45..=69 => Judge::Great,
                    70..=84 => Judge::Good,
                    85..=89 => Judge::Bad,
                    90..=94 => Judge::Poor,
                    _ => Judge::EmptyPoor,
                };
                let half = (seed >> 40).is_multiple_of(16);
                if expected == 0 {
                    state = self::state(gauge, notes);
                    expected = units(&state);
                }
                state.apply_judge(judge, if half { 0.5 } else { 1.0 });
                expected = reference(gauge, notes, expected, judge, half);
                assert_eq!(units(&state), expected, "{gauge:?} {notes}");
                assert_eq!(state.current().value, percent_of_units(expected));
            }
        }
    }
}

#[test]
fn mines_potions_and_practice_values_stay_on_the_unit_grid() {
    let mut state = state(GaugeType::Hard, 500);
    state.apply_mine(10.01);
    assert_eq!(units(&state), 5000 - 501);
    state.apply_potion(0.013);
    assert_eq!(state.current().value, percent_of_units(4500));
    state.set_initial_value(1.0);
    state.apply_mine(0.02);
    assert_eq!(units(&state), 0, "a mine below the death border closes the gauge");
}
