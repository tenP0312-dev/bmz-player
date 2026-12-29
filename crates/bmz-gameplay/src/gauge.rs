use bmz_core::clear::{ClearType, GaugeType};
use bmz_core::judge::Judge;
use bmz_core::key_mode::RuleKeyMode;

use crate::rule::RuleMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GaugeAutoShiftMode {
    #[default]
    Off,
    Continue,
    HardToGroove,
    BestClear,
    SelectToUnder,
}

/// beatoraja `GaugeProperty` 相当。キーモード別に通常・段位ゲージの係数を選ぶ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GaugeProperty {
    FiveKeys,
    #[default]
    SevenKeys,
    /// pop'n music 系（9K）。通常は K9 chart から選び、
    /// `CourseGaugeConstraint::Keys9` から明示される場合もある。
    Pms,
    /// keyboard 系（24K / 48K）。コース定義からも指定できる。
    Keyboard,
    /// LR2 互換。コース側で `gauge_lr2` 指定時に明示的に使う。
    Lr2,
}

impl GaugeProperty {
    /// Resolves a course override or the selected rule's default property.
    pub fn for_rule_mode(
        key_mode: RuleKeyMode,
        rule_mode: RuleMode,
        explicit: Option<Self>,
    ) -> Self {
        explicit.unwrap_or_else(|| {
            if rule_mode == RuleMode::Lr2Oraja { Self::Lr2 } else { Self::from_keymode(key_mode) }
        })
    }

    /// チャートの `RuleKeyMode` から beatoraja 既定の `GaugeProperty` を決める。
    /// `BMSPlayerRule.Beatoraja_5/7/9` 準拠：
    /// - K5 / K10 → FiveKeys (BEAT_5K / BEAT_10K)
    /// - K7 / K14 → SevenKeys (BEAT_7K / BEAT_14K)
    /// - K9 → Pms (POPN_9K)
    /// - K4 / K6 / K8 は beatoraja に対応モードがないため、`Beatoraja_Other`
    ///   と同じ SevenKeys にフォールバック（Qwilight 系の派生キーモード）。
    /// - K24 / K48 → Keyboard
    pub fn from_keymode(key_mode: RuleKeyMode) -> Self {
        match key_mode {
            RuleKeyMode::K5 | RuleKeyMode::K10 => Self::FiveKeys,
            RuleKeyMode::K9 => Self::Pms,
            RuleKeyMode::K24 | RuleKeyMode::K48 => Self::Keyboard,
            RuleKeyMode::K4
            | RuleKeyMode::K6
            | RuleKeyMode::K7
            | RuleKeyMode::K8
            | RuleKeyMode::K14 => Self::SevenKeys,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GaugeModifier {
    None,
    Total,
    LimitIncrement,
    ModifyDamage,
    Iidx,
    Pop,
    /// ナントカマニアの整数ゲージ。増減は [`UnitGaugeRule`] で決める。
    NantokaMania,
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GaugeJudgeIndex {
    Pg = 0,
    Gr = 1,
    Gd = 2,
    Bd = 3,
    Pr = 4,
    Epr = 5,
}

#[derive(Debug, Clone)]
pub struct GaugeDefinition {
    pub gauge_type: GaugeType,
    pub clear_type: Option<ClearType>,
    pub modifier: GaugeModifier,
    pub min: f32,
    pub max: f32,
    pub init: f32,
    pub border: f32,
    pub death: f32,
    pub values: [f32; 6],
    pub guts: &'static [(f32, f32)],
}

#[derive(Debug, Clone, PartialEq)]
pub struct GaugeRuntimeDefinition {
    pub gauge_type: GaugeType,
    pub clear_type: Option<ClearType>,
    pub min: f32,
    pub max: f32,
    pub init: f32,
    pub border: f32,
    pub death: f32,
    pub values: [f32; 6],
    pub guts: &'static [(f32, f32)],
    /// 判定プラグインのゲージの種類（Issue #145）が決める、失敗の扱い。`None` = 型（`gauge_type`）で決まる今までの動き。
    /// `Some(true)` = 値が 0 以下になると失敗、`Some(false)` = 失敗しない（回復型）。`Some` のとき、値は
    /// 1/10000 の格子に揃え、`death` 未満の判定も格子の整数で行う。
    pub fail_on_floor: Option<bool>,
    /// 表示する値の丸めの刻み（ゲージの % 単位）。0 = 丸めない。スキンへ出す値だけに使う。
    pub display_step: f32,
    /// LR2 only: OpenLR2's double-precision gauge arithmetic.
    pub legacy: Option<LegacyGaugeRule>,
    /// ナントカマニアの整数ゲージ。`value` は単位数（1 単位 = 0.02%）の % 表記を持つ。
    pub units: Option<UnitGaugeRule>,
}

/// ナントカマニアのゲージの増減（単位数）。判定は `GaugeJudgeIndex` の順。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnitGaugeRule {
    pub delta: [i32; 6],
    /// 判定の前の単位数がこれより少ないとき、減る量を半分にする。
    pub halve_below: Option<i32>,
}

/// OpenLR2 single-song gauge arithmetic (`judge_damage` and `ApplyJudgeNote`),
/// used for the LR2 GROOVE / HARD / DEATH / EASY gauges.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LegacyGaugeRule {
    /// `judge_damage` in LR2 judge order: EMPTY POOR, POOR, BAD, GOOD, GREAT,
    /// PGREAT.
    pub damage: [f64; 6],
    /// BAD / POOR / EMPTY POOR damage is scaled by 0.6 while the even-floored
    /// HP is 30 or less (all LR2 gauges except GROOVE and EASY).
    pub guts: bool,
    /// GROOVE and EASY never go below 2 in a single song.
    pub floor_two: bool,
}

/// First transition to zero from actual scoring, before any auto shift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GaugeDeathPoint {
    pub time: bmz_core::time::TimeUs,
    pub past_notes: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SingleGaugeState {
    pub definition: GaugeRuntimeDefinition,
    pub death_point: Option<GaugeDeathPoint>,
    pub value: f32,
    /// LR2 only: the exact OpenLR2 HP. `value` mirrors it for display, and
    /// is 0 once a closing gauge falls below 2 (where LR2 stops play).
    pub legacy_hp: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GaugeCarryValue {
    pub gauge_type: GaugeType,
    pub value: f32,
}

/// The selected rule, effective key mode and optional course override can
/// differ between the player and a recorded opponent on the same chart.
#[derive(Debug, Clone, Copy)]
pub struct GaugeRules {
    pub property: GaugeProperty,
    pub rule_mode: RuleMode,
    pub key_mode: RuleKeyMode,
    pub legacy_beatoraja_gauge: bool,
    pub assist_easy_equal_damage: bool,
}

impl GaugeRules {
    fn applies_assist_easy_equal_damage(self) -> bool {
        self.rule_mode == RuleMode::Beatoraja && self.assist_easy_equal_damage
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GaugeState {
    pub selected: GaugeType,
    pub original: GaugeType,
    pub auto_shift: bool,
    pub auto_shift_mode: GaugeAutoShiftMode,
    pub bottom_shiftable_gauge: GaugeType,
    /// Preserve the setting for replays even when only a later comparison uses beatoraja.
    pub configured_assist_easy_equal_damage: bool,
    /// Effective option for this rule, including the parallel ASSIST EASY gauge.
    pub assist_easy_equal_damage: bool,
    pub gauges: Vec<SingleGaugeState>,
    /// 0 で落ちるゲージが 0 になったことが一度でもあるか（skin number 379 用）。
    ///
    /// 自動切り替えの前の値で判定するため、HARD から GROOVE へ切り替えた後も残る。
    /// BEST CLEAR / SELECT TO UNDER の自動切り替えでは記録しない。
    pub reached_zero: bool,
}

impl GaugeState {
    /// 既定の SevenKeys プロパティでゲージ状態を作る（テストや旧呼び出し用）。
    pub fn new(selected: GaugeType, total: f64, total_notes: u32) -> Self {
        Self::new_with_property(selected, total, total_notes, GaugeProperty::default())
    }

    /// 指定 `GaugeProperty` でゲージ状態を作る。キーモードに応じた段位ゲージ値を引く。
    pub fn new_with_property(
        selected: GaugeType,
        total: f64,
        total_notes: u32,
        property: GaugeProperty,
    ) -> Self {
        Self::new_with_property_and_rule_mode(
            selected,
            total,
            total_notes,
            property,
            RuleMode::Beatoraja,
        )
    }

    pub fn new_with_property_and_rule_mode(
        selected: GaugeType,
        total: f64,
        total_notes: u32,
        property: GaugeProperty,
        rule_mode: RuleMode,
    ) -> Self {
        Self::new_with_property_and_rule_mode_and_keymode(
            selected,
            total,
            total_notes,
            property,
            rule_mode,
            RuleKeyMode::K7,
        )
    }

    pub fn new_with_property_and_rule_mode_and_keymode(
        selected: GaugeType,
        total: f64,
        total_notes: u32,
        property: GaugeProperty,
        rule_mode: RuleMode,
        key_mode: RuleKeyMode,
    ) -> Self {
        Self::new_with_auto_shift_property_and_rule_mode_and_keymode(
            selected,
            GaugeAutoShiftMode::Off,
            total,
            total_notes,
            property,
            rule_mode,
            key_mode,
        )
    }

    pub fn new_auto_shift(total: f64, total_notes: u32) -> Self {
        Self::new_with_auto_shift(
            GaugeType::Hazard,
            GaugeAutoShiftMode::BestClear,
            total,
            total_notes,
        )
    }

    pub fn new_with_auto_shift(
        selected: GaugeType,
        mode: GaugeAutoShiftMode,
        total: f64,
        total_notes: u32,
    ) -> Self {
        Self::new_with_auto_shift_property(
            selected,
            mode,
            total,
            total_notes,
            GaugeProperty::default(),
        )
    }

    pub fn new_with_auto_shift_property(
        selected: GaugeType,
        mode: GaugeAutoShiftMode,
        total: f64,
        total_notes: u32,
        property: GaugeProperty,
    ) -> Self {
        Self::new_with_auto_shift_property_and_rule_mode(
            selected,
            mode,
            total,
            total_notes,
            property,
            RuleMode::Beatoraja,
        )
    }

    pub fn new_with_auto_shift_property_and_rule_mode(
        selected: GaugeType,
        mode: GaugeAutoShiftMode,
        total: f64,
        total_notes: u32,
        property: GaugeProperty,
        rule_mode: RuleMode,
    ) -> Self {
        Self::new_with_auto_shift_property_and_rule_mode_and_keymode(
            selected,
            mode,
            total,
            total_notes,
            property,
            rule_mode,
            RuleKeyMode::K7,
        )
    }

    pub fn new_with_auto_shift_property_and_rule_mode_and_keymode(
        selected: GaugeType,
        mode: GaugeAutoShiftMode,
        total: f64,
        total_notes: u32,
        property: GaugeProperty,
        rule_mode: RuleMode,
        key_mode: RuleKeyMode,
    ) -> Self {
        Self::for_play(
            selected,
            mode,
            total,
            total_notes,
            GaugeRules {
                property,
                rule_mode,
                key_mode,
                legacy_beatoraja_gauge: false,
                assist_easy_equal_damage: false,
            },
        )
    }

    pub fn for_play(
        selected: GaugeType,
        mode: GaugeAutoShiftMode,
        total: f64,
        total_notes: u32,
        rules: GaugeRules,
    ) -> Self {
        let start = match mode {
            GaugeAutoShiftMode::BestClear => {
                if is_course_gauge(selected) {
                    GaugeType::ExHardClass
                } else {
                    GaugeType::Hazard
                }
            }
            GaugeAutoShiftMode::Off
            | GaugeAutoShiftMode::Continue
            | GaugeAutoShiftMode::HardToGroove
            | GaugeAutoShiftMode::SelectToUnder => selected,
        };
        let gauges = rules
            .definitions()
            .into_iter()
            .map(|base| {
                let mut definition = compile::compile_gauge_definition_for_rule(
                    &base,
                    total,
                    total_notes,
                    rules.rule_mode,
                    rules.legacy_beatoraja_gauge,
                );
                // ナントカマニアの 9K 以外は、画面の数字を 2% 刻みで切り捨てる。
                if rules.rule_mode.uses_nantoka_mania_tables(rules.key_mode) {
                    definition.display_step = display_step();
                }
                SingleGaugeState {
                    value: definition.init,
                    legacy_hp: definition.legacy.map(|_| f64::from(definition.init)),
                    definition,
                    death_point: None,
                }
            })
            .collect();
        Self {
            selected: start,
            original: selected,
            auto_shift: mode != GaugeAutoShiftMode::Off,
            auto_shift_mode: mode,
            bottom_shiftable_gauge: GaugeType::AssistEasy,
            configured_assist_easy_equal_damage: rules.assist_easy_equal_damage,
            assist_easy_equal_damage: rules.applies_assist_easy_equal_damage(),
            gauges,
            reached_zero: false,
        }
    }

    pub fn set_bottom_shiftable_gauge(&mut self, gauge_type: GaugeType) {
        self.bottom_shiftable_gauge = normalize_bottom_shiftable_gauge(gauge_type);
    }

    /// Overrides every gauge's starting value with `value`, clamped to
    /// `[min, max]`.  Used to carry the gauge over between charts in a
    /// course (beatoraja keeps the gauge between songs).
    pub fn set_initial_value(&mut self, value: f32) {
        for gauge in &mut self.gauges {
            gauge.value = value.clamp(gauge.definition.min, gauge.definition.max);
            gauge.snap_to_units();
            if gauge.legacy_hp.is_some() {
                gauge.legacy_hp = Some(f64::from(gauge.value));
            }
        }
    }

    pub fn carry_values(&self) -> Vec<GaugeCarryValue> {
        self.gauges
            .iter()
            .map(|gauge| GaugeCarryValue {
                gauge_type: gauge.definition.gauge_type,
                value: gauge.value,
            })
            .collect()
    }

    pub fn set_initial_values(&mut self, values: &[GaugeCarryValue]) {
        for value in values {
            if let Some(gauge) =
                self.gauges.iter_mut().find(|gauge| gauge.definition.gauge_type == value.gauge_type)
            {
                gauge.value = value.value.clamp(gauge.definition.min, gauge.definition.max);
                gauge.snap_to_units();
                if gauge.legacy_hp.is_some() {
                    gauge.legacy_hp = Some(f64::from(gauge.value));
                }
            }
        }
        self.auto_shift_if_needed();
    }

    pub fn current(&self) -> &SingleGaugeState {
        let selected =
            self.gauges.iter().find(|gauge| gauge.definition.gauge_type == self.selected);
        debug_assert!(selected.is_some(), "selected gauge {:?} must exist", self.selected);
        // rule mode の定義列に selected が無くてもプレイ中に panic せず、
        // 先頭定義へフォールバックする。定義列は常に非空。
        selected.or_else(|| self.gauges.first()).expect("gauge definitions must not be empty")
    }

    pub fn current_clear_type(&self) -> Option<ClearType> {
        self.current().definition.clear_type
    }

    pub fn current_closes_play_on_zero(&self) -> bool {
        self.current().value <= self.current().definition.min
            && self.auto_shift_mode == GaugeAutoShiftMode::Off
            && self.current().closes_play_on_zero()
    }

    pub fn result_gauge(&self) -> &SingleGaugeState {
        if matches!(
            self.auto_shift_mode,
            GaugeAutoShiftMode::BestClear | GaugeAutoShiftMode::SelectToUnder
        ) {
            self.best_auto_shift_clear_gauge().unwrap_or_else(|| self.current())
        } else {
            self.current()
        }
    }

    pub fn apply_judge(&mut self, judge: Judge, rate: f32) {
        self.apply_judge_at(judge, rate, None);
    }

    pub(crate) fn apply_judge_at(&mut self, judge: Judge, rate: f32, at: Option<GaugeDeathPoint>) {
        let index = GaugeJudgeIndex::from(judge);
        self.update_gauges(at, |gauge| gauge.apply(index, rate));
    }

    fn update_gauges(
        &mut self,
        at: Option<GaugeDeathPoint>,
        update: impl Fn(&mut SingleGaugeState),
    ) {
        for gauge in &mut self.gauges {
            let previous = gauge.value;
            update(gauge);
            // A carried zero, a forced stop and the graph's failed tail aren't deaths.
            if previous > 0.0 && gauge.value <= 0.0 && gauge.death_point.is_none() {
                gauge.death_point = at;
            }
        }
        self.note_reached_zero();
        self.auto_shift_if_needed();
    }

    /// 判定プラグインの答えによる増減（1/10000 = 0.01%）を、表の値の代わりに適用する。
    pub fn apply_delta(&mut self, delta: i32) {
        self.apply_delta_at(delta, None);
    }

    pub(crate) fn apply_delta_at(&mut self, delta: i32, at: Option<GaugeDeathPoint>) {
        self.update_gauges(at, |gauge| gauge.apply_increase(delta as f32 / 100.0));
    }

    /// `apply_delta` に、増減の読み方（`GaugeBasis`）を加えたもの。割合の基準は、選んでいるゲージの今の値。
    pub fn apply_delta_basis(&mut self, delta: i32, basis: bmz_judge_plugin::GaugeBasis) {
        self.apply_delta_basis_at(delta, basis, None);
    }

    pub(crate) fn apply_delta_basis_at(
        &mut self,
        delta: i32,
        basis: bmz_judge_plugin::GaugeBasis,
        at: Option<GaugeDeathPoint>,
    ) {
        let current = self.current();
        // 1/10000 単位の整数で計算する（割合は 0 方向へ丸める）。条件は適用する時点の値で決める。
        let value = (f64::from(current.value) * 100.0).round() as i64;
        let max = (f64::from(current.definition.max) * 100.0).round() as i64;
        let resolved = basis.resolve(delta, value, max);
        self.apply_delta_at(resolved.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32, at);
    }

    /// Mine ノーツを踏んだときの直接ダメージ適用（beatoraja 準拠で
    /// gauge から `damage` を引く）。コンボ/スコアには影響しない。
    pub fn apply_mine(&mut self, damage: f64) {
        self.apply_mine_at(damage, None);
    }

    pub(crate) fn apply_mine_at(&mut self, damage: f64, at: Option<GaugeDeathPoint>) {
        self.update_gauges(at, |gauge| gauge.apply_mine(damage));
    }

    /// Direct recovery affects every living gauge; it cannot revive a failed gauge.
    pub fn apply_potion(&mut self, recovery: f64) {
        for gauge in &mut self.gauges {
            gauge.apply_potion(recovery);
        }
    }

    /// HCN 押下中のゲージ増加 1 tick。beatoraja `JudgeManager` は
    /// `mpassingcount` が +200ms を超えるたびに GREAT を rate 0.5 で適用する。
    pub fn apply_hcn_hold(&mut self) {
        self.apply_judge(Judge::Great, 0.5);
    }

    /// HCN 早離し中のゲージ減衰 1 tick。beatoraja `JudgeManager` は
    /// `mpassingcount` が -200ms を下回るたびに BAD を rate 0.5 で適用する。
    pub fn apply_hcn_drain(&mut self) {
        self.apply_hcn_drain_at(None);
    }

    pub(crate) fn apply_hcn_drain_at(&mut self, at: Option<GaugeDeathPoint>) {
        self.apply_judge_at(Judge::Bad, 0.5, at);
    }

    fn best_auto_shift_clear_gauge(&self) -> Option<&SingleGaugeState> {
        let order = auto_shift_result_order(self.original);
        let bottom_rank = auto_shift_result_rank(self.original)
            .min(auto_shift_result_rank(self.bottom_shiftable_gauge));
        order.iter().find_map(|gauge_type| {
            if auto_shift_result_rank(*gauge_type) < bottom_rank {
                return None;
            }
            if self.auto_shift_mode == GaugeAutoShiftMode::SelectToUnder
                && auto_shift_result_rank(*gauge_type) > auto_shift_result_rank(self.original)
            {
                return None;
            }
            self.gauge(*gauge_type).and_then(|gauge| gauge.is_qualified().then_some(gauge))
        })
    }

    fn note_reached_zero(&mut self) {
        if self.reached_zero
            || matches!(
                self.auto_shift_mode,
                GaugeAutoShiftMode::BestClear | GaugeAutoShiftMode::SelectToUnder
            )
        {
            return;
        }
        let current = self.current();
        if current.value <= current.definition.min && current.closes_play_on_zero() {
            self.reached_zero = true;
        }
    }

    fn auto_shift_if_needed(&mut self) {
        match self.auto_shift_mode {
            GaugeAutoShiftMode::Off | GaugeAutoShiftMode::Continue => {}
            GaugeAutoShiftMode::HardToGroove => {
                if self.current().value <= self.current().definition.min
                    && gauge_closes_play_on_zero(self.selected)
                    && !is_course_gauge(self.selected)
                {
                    self.selected = GaugeType::Normal;
                }
            }
            GaugeAutoShiftMode::BestClear | GaugeAutoShiftMode::SelectToUnder => {
                self.selected = self.best_current_auto_shift_gauge();
            }
        }
    }

    fn best_current_auto_shift_gauge(&self) -> GaugeType {
        let top_rank = match self.auto_shift_mode {
            GaugeAutoShiftMode::BestClear => {
                if is_course_gauge(self.original) {
                    auto_shift_result_rank(GaugeType::ExHardClass)
                } else {
                    auto_shift_result_rank(GaugeType::Hazard)
                }
            }
            GaugeAutoShiftMode::SelectToUnder => auto_shift_result_rank(self.original),
            GaugeAutoShiftMode::Off
            | GaugeAutoShiftMode::Continue
            | GaugeAutoShiftMode::HardToGroove => auto_shift_result_rank(self.selected),
        };
        let current_rank = auto_shift_result_rank(self.selected);
        let bottom_rank = auto_shift_result_rank(self.bottom_shiftable_gauge);
        let start_rank = current_rank.min(bottom_rank);
        let order = auto_shift_result_order(self.original);

        order
            .iter()
            .copied()
            .filter(|gauge_type| {
                let rank = auto_shift_result_rank(*gauge_type);
                rank >= start_rank && rank <= top_rank
            })
            .find(|gauge_type| {
                self.gauge(*gauge_type)
                    .is_some_and(|gauge| gauge.value > gauge.definition.min && gauge.is_qualified())
            })
            .unwrap_or_else(|| lowest_auto_shift_gauge(order, start_rank, top_rank))
    }

    fn gauge(&self, gauge_type: GaugeType) -> Option<&SingleGaugeState> {
        self.gauges.iter().find(|gauge| gauge.definition.gauge_type == gauge_type)
    }
}

mod compile;
mod definitions;
mod definitions_common;
mod definitions_dx;
mod definitions_nantoka_mania;
mod state;
mod totals;

pub use compile::*;
pub use definitions::*;
use definitions_common::*;
use definitions_dx::*;
use definitions_nantoka_mania::*;
use state::*;
pub use totals::*;

#[cfg(test)]
#[path = "gauge/tests.rs"]
mod tests;
#[cfg(test)]
#[path = "gauge/tests_nantoka_mania.rs"]
mod tests_nantoka_mania;
