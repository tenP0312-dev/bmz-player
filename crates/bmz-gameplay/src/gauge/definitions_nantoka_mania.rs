//! ナントカマニアのゲージ（9K 以外）。整数で計算する（1 単位 = 0.02%、最大 5000）。
//!
//! HAZARD・EX 段位・EX-HARD 段位は DX の値をそのまま使う。9K は DX の 9K（POP）を使う。

use super::*;

/// 1% あたりの単位数。
pub(super) const UNITS_PER_PERCENT: f32 = 50.0;
/// 画面に出すゲージの刻み（%）。クリアの判定には丸める前の値を使う。
const DISPLAY_STEP: f32 = 2.0;
/// HARD と段位は、この単位数より下で減る量が半分になる。
const HALVE_BELOW_UNITS: i32 = 1666;

pub(super) fn percent_of_units(units: i32) -> f32 {
    units as f32 / UNITS_PER_PERCENT
}

pub(super) fn units_of_percent(percent: f32) -> i32 {
    (percent * UNITS_PER_PERCENT).round() as i32
}

/// 回復量を決める総判定数 E。350 以上は、超えた分を 3 分の 1 にする。
fn effective_notes(total_notes: u32) -> u32 {
    if total_notes < 350 { total_notes } else { 350 + (total_notes - 350) / 3 }
}

/// このルールの整数ゲージ。DX の値を使うゲージでは `None`。
pub(super) fn unit_gauge_rule(gauge_type: GaugeType, total_notes: u32) -> Option<UnitGaugeRule> {
    let e = u64::from(effective_notes(total_notes));
    // 割り算は切り捨て。総判定数が 0 なら回復しない。
    let recovery = |numerator: u64| (numerator.checked_div(6 * e).unwrap_or(0)) as i32;
    let groove = |bad: i32, poor: i32| UnitGaugeRule {
        delta: [recovery(80_000), recovery(80_000), recovery(40_000), bad, poor, bad],
        halve_below: None,
    };
    let survival = |delta: [i32; 6], halve: bool| UnitGaugeRule {
        delta,
        halve_below: halve.then_some(HALVE_BELOW_UNITS),
    };
    Some(match gauge_type {
        GaugeType::Normal => groove(-100, -300),
        GaugeType::Easy | GaugeType::AssistEasy => groove(-80, -240),
        GaugeType::Hard => survival([8, 8, 0, -250, -450, -250], true),
        GaugeType::ExHard => survival([8, 8, 0, -500, -900, -500], false),
        GaugeType::Class => survival([8, 8, 2, -85, -125, -85], true),
        GaugeType::Hazard | GaugeType::ExClass | GaugeType::ExHardClass => return None,
    })
}

pub(super) fn nantoka_mania_gauge_definitions() -> Vec<GaugeDefinition> {
    let mut definitions = dx_gauge_definition_table().to_vec();
    for definition in &mut definitions {
        if unit_gauge_rule(definition.gauge_type, 1).is_some() {
            definition.modifier = GaugeModifier::NantokaMania;
            definition.guts = &[];
            // 更新後に 100 単位（2%）未満なら 0 にして失敗する。
            if matches!(definition.gauge_type, GaugeType::Hard | GaugeType::ExHard) {
                definition.death = 2.0;
            }
            if definition.gauge_type == GaugeType::AssistEasy {
                definition.border = percent_of_units(3000);
            } else if matches!(definition.gauge_type, GaugeType::Easy | GaugeType::Normal) {
                definition.border = percent_of_units(4000);
            }
        }
    }
    definitions
}

pub(super) const fn display_step() -> f32 {
    DISPLAY_STEP
}

impl SingleGaugeState {
    /// 整数ゲージの 1 回分の増減。`rate` は HLN の 1 回分のような割合。
    pub(super) fn apply_units(&mut self, rule: UnitGaugeRule, index: GaugeJudgeIndex, rate: f32) {
        let current = units_of_percent(self.value);
        let mut delta = (rule.delta[index as usize] as f32 * rate) as i32;
        // 減る量は、判定の前の値で半分にする（0 方向へ切り捨て）。
        if delta < 0 && rule.halve_below.is_some_and(|below| current < below) {
            delta /= 2;
        }
        self.set_units(current.saturating_add(delta));
    }

    /// 単位数を、下限・上限・失敗のしきい値に合わせて入れる。
    pub(super) fn set_units(&mut self, units: i32) {
        let min = units_of_percent(self.definition.min);
        let max = units_of_percent(self.definition.max);
        let mut units = units.clamp(min, max);
        if units > min && units < units_of_percent(self.definition.death) {
            units = min;
        }
        self.value = percent_of_units(units);
    }
}
