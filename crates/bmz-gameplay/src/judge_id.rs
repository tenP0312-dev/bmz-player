//! 判定の識別子と、判定の窓口（`JudgeRule`）。
//!
//! 内蔵ルール（`RuleMode`）と、将来の判定プラグインを同じ形で扱うための土台。
//! プラグインはまだゲームにつながない（Issue #67 の P3 で行う）。

use bmz_chart::model::JudgeRankSpec;
use bmz_core::key_mode::RuleKeyMode;

use crate::gauge::{GaugeProperty, gauge_total_for_chart_and_rule_mode};
use crate::judge::engine::bad_consumes_note_for_rule_mode;
use crate::judge::model::JudgeWindows;
use crate::judge::window::{
    JudgeWindowRates, judge_rank_spec_to_percent_optional_for_keymode_and_rule_mode,
    judge_windows_for_keymode_and_rule_mode,
};
use crate::rule::RuleMode;
use crate::score::empty_poor_breaks_combo_for_rule_mode;

/// どの判定ルールで遊んだか。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum JudgeId {
    /// BMZ に元からあるルール。
    Builtin(RuleMode),
    /// 判定プラグイン。`rule_revision` は判定の中身が変わる更新で上げる。
    Plugin { id: String, rule_revision: u32 },
}

impl JudgeId {
    /// IR に送ってよい判定か。BMZ に元からある beatoraja 判定と LR2oraja 判定だけ true。
    ///
    /// プラグインの判定・DX MODE・LR2 は false。IR へ送る経路は、すべてこの値で止める。
    pub fn ir_eligible(&self) -> bool {
        self.ir_rule_mode().is_some()
    }

    /// IR に送れない理由（Result の IR パネルに出す文言）。送れる判定では `None`。
    pub fn ir_ineligible_reason(&self) -> Option<&'static str> {
        match self {
            Self::Builtin(RuleMode::Beatoraja | RuleMode::Lr2Oraja) => None,
            Self::Builtin(RuleMode::Dx) => Some("DX MODE judge scores are not sent to IR"),
            Self::Builtin(RuleMode::Lr2) => Some("LR2 judge scores are not sent to IR"),
            Self::Builtin(RuleMode::NantokaMania) => {
                Some("ナントカマニア judge scores are not sent to IR")
            }
            Self::Plugin { .. } => Some("Judge plugin scores are not sent to IR"),
        }
    }

    /// IR の送信内容に使えるルール。IR に送れない判定では `None`。
    pub fn ir_rule_mode(&self) -> Option<IrRuleMode> {
        match self {
            Self::Builtin(RuleMode::Beatoraja) => Some(IrRuleMode(RuleMode::Beatoraja)),
            Self::Builtin(RuleMode::Lr2Oraja) => Some(IrRuleMode(RuleMode::Lr2Oraja)),
            Self::Builtin(RuleMode::Dx | RuleMode::Lr2 | RuleMode::NantokaMania)
            | Self::Plugin { .. } => None,
        }
    }

    pub fn builtin(&self) -> Option<RuleMode> {
        match self {
            Self::Builtin(mode) => Some(*mode),
            Self::Plugin { .. } => None,
        }
    }
}

impl From<RuleMode> for JudgeId {
    fn from(mode: RuleMode) -> Self {
        Self::Builtin(mode)
    }
}

/// IR に送ってよいルール（Beatoraja / Lr2Oraja）だけを表す型。
///
/// `JudgeId::ir_rule_mode` か `IrRuleMode::from_wire_name` でしか作れないので、
/// 送信の中身を作る所がこの型を受けると、IR に送れない判定では作れなくなる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IrRuleMode(RuleMode);

impl IrRuleMode {
    /// 保存済みの送信内容にある `rule_mode` の文字列から作る。
    /// DX MODE・LR2・プラグイン・未知の文字列は `None`。
    pub fn from_wire_name(name: &str) -> Option<Self> {
        RuleMode::from_str_opt(name).and_then(|mode| JudgeId::Builtin(mode).ir_rule_mode())
    }

    pub const fn rule_mode(self) -> RuleMode {
        self.0
    }

    pub const fn as_str(self) -> &'static str {
        self.0.as_str()
    }
}

/// 判定ルールの窓口。内蔵ルールはすべてこれを実装する（`BuiltinJudgeRule`）。
///
/// 値は「同じ入力なら同じ答え」を守ること（時計・乱数・I/O を使わない）。
pub trait JudgeRule {
    fn judge_id(&self) -> JudgeId;
    /// 基準の判定窓（key mode 別）。
    fn base_windows(&self, key_mode: RuleKeyMode) -> JudgeWindows;
    /// 譜面ヘッダの `#RANK` から決まる判定窓の倍率（%）。
    fn rank_percent(&self, spec: Option<JudgeRankSpec>, key_mode: RuleKeyMode) -> i32;
    /// 倍率を適用した判定窓。
    fn ranked_windows(
        &self,
        base: JudgeWindows,
        percent: i32,
        key_mode: RuleKeyMode,
    ) -> JudgeWindows;
    /// 空 POOR がコンボを切るか。
    fn empty_poor_breaks_combo(&self, key_mode: RuleKeyMode) -> bool;
    /// BAD でノーツを消費するか。
    fn bad_consumes_note(&self, key_mode: RuleKeyMode) -> bool;
    /// `#TOTAL` 未指定のときの既定 TOTAL。
    fn default_gauge_total(&self, total_notes: u32) -> f64;
    /// 明示指定がないときのゲージプロパティ。
    fn gauge_property(
        &self,
        key_mode: RuleKeyMode,
        explicit: Option<GaugeProperty>,
    ) -> GaugeProperty;
}

/// 内蔵ルールの `JudgeRule`。判定の中身は今までの関数をそのまま呼ぶ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinJudgeRule(pub RuleMode);

impl RuleMode {
    pub const fn judge_rule(self) -> BuiltinJudgeRule {
        BuiltinJudgeRule(self)
    }
}

impl JudgeRule for BuiltinJudgeRule {
    fn judge_id(&self) -> JudgeId {
        JudgeId::Builtin(self.0)
    }

    fn base_windows(&self, key_mode: RuleKeyMode) -> JudgeWindows {
        judge_windows_for_keymode_and_rule_mode(key_mode, self.0)
    }

    fn rank_percent(&self, spec: Option<JudgeRankSpec>, key_mode: RuleKeyMode) -> i32 {
        judge_rank_spec_to_percent_optional_for_keymode_and_rule_mode(spec, key_mode, self.0)
    }

    fn ranked_windows(
        &self,
        base: JudgeWindows,
        percent: i32,
        key_mode: RuleKeyMode,
    ) -> JudgeWindows {
        JudgeWindowRates::default().for_rank(base, percent, self.0, key_mode)
    }

    fn empty_poor_breaks_combo(&self, key_mode: RuleKeyMode) -> bool {
        empty_poor_breaks_combo_for_rule_mode(key_mode, self.0)
    }

    fn bad_consumes_note(&self, key_mode: RuleKeyMode) -> bool {
        bad_consumes_note_for_rule_mode(key_mode, self.0)
    }

    fn default_gauge_total(&self, total_notes: u32) -> f64 {
        gauge_total_for_chart_and_rule_mode(None, total_notes, self.0)
    }

    fn gauge_property(
        &self,
        key_mode: RuleKeyMode,
        explicit: Option<GaugeProperty>,
    ) -> GaugeProperty {
        GaugeProperty::for_rule_mode(key_mode, self.0, explicit)
    }
}

#[cfg(test)]
mod tests {
    use bmz_chart::model::{JudgeRankKind, JudgeRankSpec};

    use super::*;

    const KEY_MODES: [RuleKeyMode; 8] = [
        RuleKeyMode::K4,
        RuleKeyMode::K5,
        RuleKeyMode::K6,
        RuleKeyMode::K7,
        RuleKeyMode::K8,
        RuleKeyMode::K9,
        RuleKeyMode::K10,
        RuleKeyMode::K14,
    ];

    #[test]
    fn only_beatoraja_and_lr2oraja_are_ir_eligible() {
        assert!(JudgeId::Builtin(RuleMode::Beatoraja).ir_eligible());
        assert!(JudgeId::Builtin(RuleMode::Lr2Oraja).ir_eligible());
        assert!(!JudgeId::Builtin(RuleMode::Dx).ir_eligible());
        assert!(!JudgeId::Builtin(RuleMode::NantokaMania).ir_eligible());
        assert!(IrRuleMode::from_wire_name("NantokaMania").is_none());
        assert!(!JudgeId::Builtin(RuleMode::Lr2).ir_eligible());
        let plugin = JudgeId::Plugin { id: "osu".to_string(), rule_revision: 1 };
        assert!(!plugin.ir_eligible());
        assert_eq!(plugin.ir_rule_mode(), None);
        assert_eq!(plugin.builtin(), None);
        assert!(JudgeId::Builtin(RuleMode::Beatoraja).ir_ineligible_reason().is_none());
        assert!(JudgeId::Builtin(RuleMode::Lr2Oraja).ir_ineligible_reason().is_none());
        assert!(JudgeId::Builtin(RuleMode::Dx).ir_ineligible_reason().unwrap().contains("DX"));
        assert!(plugin.ir_ineligible_reason().unwrap().contains("plugin"));
    }

    #[test]
    fn ir_rule_mode_names_round_trip_only_for_eligible_rules() {
        for mode in RuleMode::ALL {
            let parsed = IrRuleMode::from_wire_name(mode.as_str());
            assert_eq!(parsed.is_some(), JudgeId::Builtin(mode).ir_eligible());
            if let Some(parsed) = parsed {
                assert_eq!(parsed.as_str(), mode.as_str());
                assert_eq!(parsed.rule_mode(), mode);
            }
        }
        for name in ["", "osu", "beatoraja", "DX MODE", "Dx"] {
            assert_eq!(IrRuleMode::from_wire_name(name), None, "{name}");
        }
    }

    #[test]
    fn builtin_rule_answers_like_the_existing_functions() {
        let specs = [
            None,
            Some(JudgeRankSpec { value: 0, kind: JudgeRankKind::BmsRank }),
            Some(JudgeRankSpec { value: 4, kind: JudgeRankKind::BmsRank }),
            Some(JudgeRankSpec { value: 100, kind: JudgeRankKind::DefExRank }),
        ];
        for mode in RuleMode::ALL {
            let rule = mode.judge_rule();
            assert_eq!(rule.judge_id(), JudgeId::Builtin(mode));
            for key_mode in KEY_MODES {
                let base = judge_windows_for_keymode_and_rule_mode(key_mode, mode);
                assert_eq!(rule.base_windows(key_mode), base);
                for spec in specs {
                    let percent = rule.rank_percent(spec, key_mode);
                    assert_eq!(
                        percent,
                        judge_rank_spec_to_percent_optional_for_keymode_and_rule_mode(
                            spec, key_mode, mode
                        )
                    );
                    assert_eq!(
                        rule.ranked_windows(base, percent, key_mode),
                        JudgeWindowRates::default().for_rank(base, percent, mode, key_mode)
                    );
                }
                assert_eq!(
                    rule.empty_poor_breaks_combo(key_mode),
                    crate::score::empty_poor_breaks_combo_for_rule_mode(key_mode, mode)
                );
                assert_eq!(
                    rule.gauge_property(key_mode, None),
                    GaugeProperty::for_rule_mode(key_mode, mode, None)
                );
            }
            for notes in [0, 100, 1600] {
                assert_eq!(
                    rule.default_gauge_total(notes),
                    gauge_total_for_chart_and_rule_mode(None, notes, mode)
                );
            }
        }
    }
}
