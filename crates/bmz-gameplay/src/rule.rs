use bmz_core::lane::KeyMode;
use serde::{Deserialize, Serialize};

use crate::gauge::GaugeProperty;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum RuleMode {
    #[default]
    Beatoraja,
    Lr2Oraja,
    Dx,
}

impl RuleMode {
    pub const ALL: [Self; 3] = [Self::Beatoraja, Self::Lr2Oraja, Self::Dx];

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Beatoraja => "beatoraja",
            Self::Lr2Oraja => "LR2oraja",
            Self::Dx => "DX",
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Beatoraja => "Beatoraja",
            Self::Lr2Oraja => "Lr2Oraja",
            Self::Dx => "Dx",
        }
    }

    pub fn from_str_opt(value: &str) -> Option<Self> {
        match value {
            "Beatoraja" => Some(Self::Beatoraja),
            "Lr2Oraja" => Some(Self::Lr2Oraja),
            "Dx" => Some(Self::Dx),
            _ => None,
        }
    }
}

/// `#RANK` を判定窓の倍率（%）へ変換する表の系統。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RankTable {
    /// beatoraja の `JudgeWindowRule`。key mode で NORMAL / PMS 表を選ぶ。
    Beatoraja,
    /// 元祖 LR2 互換の fallback 表。
    Lr2,
}

/// 倍率（%）を判定窓へ適用する方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowRanking {
    /// beatoraja `JudgeWindowRule.create`。key mode で窓の固定帯が変わる。
    Beatoraja,
    /// LR2oraja。
    Lr2,
    /// 倍率を使わず、基準窓をそのまま使う。
    Fixed,
}

/// key mode ごとの基準判定窓（`JudgeProperty`）の系統。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseWindowSet {
    /// key mode 別の beatoraja `JudgeProperty`。
    Beatoraja,
    /// `JudgeProperty.LR2`。key mode によらない。
    Lr2,
    /// `JudgeProperty.IIDX`。9K だけ `POP`。
    Dx,
}

/// `#TOTAL` 未指定時の既定 TOTAL の式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TotalFormula {
    /// beatoraja `BMSPlayerRule.calculateDefaultTotal`。
    Beatoraja,
    /// LR2oraja Endless Dream の式。
    Lr2,
}

/// ゲージ定義表の系統。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GaugeTable {
    /// `GaugeProperty` の表をそのまま使う。
    Beatoraja,
    /// LR2 プロパティだけ death / guts を LR2oraja 用に直す。
    Lr2,
    /// DX MODE。9K は POP 用、それ以外は IIDX 用。
    Dx,
}

/// ルールごとの判定・ゲージ・スコアの設定の束。
///
/// `RuleMode` による分岐はここへ集める。判定やゲージの計算側は、`RuleMode` を直接
/// 見ずに、この束の値を読む。値の意味は `docs/rule.md` の表と同じ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleProfile {
    pub mode: RuleMode,
    /// `#RANK` / `#DEFEXRANK` → 倍率の表。
    pub rank_table: RankTable,
    /// 倍率の適用方式。
    pub window_ranking: WindowRanking,
    /// 譜面時刻に依らず倍率を固定する値。`Some` のとき `#RANK` と `#EXRANK` を見ない。
    pub fixed_percent: Option<i32>,
    /// `#EXRANKxx` / chA0 の途中変更を実行時に反映するか。
    pub exrank_events_applied: bool,
    /// 基準判定窓の系統。
    pub base_windows: BaseWindowSet,
    /// 旧 DX MODE POP の判定窓を、記録つきのリプレイで再現するか。
    pub legacy_pop_replay_windows: bool,
    /// 1 回の押下で、窓内の複数の BAD を同時に消費するか（MultiBad）。
    pub multi_bad: bool,
    /// LN 始点の遅い BAD を抑えるか。
    pub suppress_ln_start_late_bad: bool,
    /// 通常 LN の早離しを終端まで保留し、掴み直しで始点の判定を戻すか。
    pub defer_early_ln_release: bool,
    /// BAD でノーツを消費しない key mode。
    pub bad_not_consumed_key_modes: &'static [KeyMode],
    /// 空 POOR がコンボを切る key mode。
    pub empty_poor_breaks_combo_key_modes: &'static [KeyMode],
    /// 既定 TOTAL の式。
    pub total_formula: TotalFormula,
    /// ゲージ定義表の系統。
    pub gauge_table: GaugeTable,
    /// key mode によらず使うゲージプロパティ。`None` なら key mode から選ぶ。
    pub fixed_gauge_property: Option<GaugeProperty>,
    /// ダメージ補正に beatoraja の `ModifyDamage` 式を使うか。
    pub beatoraja_damage_scale: bool,
}

impl RuleProfile {
    pub const BEATORAJA: Self = Self {
        mode: RuleMode::Beatoraja,
        rank_table: RankTable::Beatoraja,
        window_ranking: WindowRanking::Beatoraja,
        fixed_percent: None,
        exrank_events_applied: false,
        base_windows: BaseWindowSet::Beatoraja,
        legacy_pop_replay_windows: false,
        multi_bad: false,
        suppress_ln_start_late_bad: false,
        defer_early_ln_release: true,
        bad_not_consumed_key_modes: &[KeyMode::K9],
        empty_poor_breaks_combo_key_modes: &[KeyMode::K5, KeyMode::K10, KeyMode::K9],
        total_formula: TotalFormula::Beatoraja,
        gauge_table: GaugeTable::Beatoraja,
        fixed_gauge_property: None,
        beatoraja_damage_scale: true,
    };

    pub const LR2ORAJA: Self = Self {
        mode: RuleMode::Lr2Oraja,
        rank_table: RankTable::Lr2,
        window_ranking: WindowRanking::Lr2,
        fixed_percent: None,
        exrank_events_applied: false,
        base_windows: BaseWindowSet::Lr2,
        legacy_pop_replay_windows: false,
        multi_bad: true,
        suppress_ln_start_late_bad: true,
        defer_early_ln_release: false,
        bad_not_consumed_key_modes: &[],
        empty_poor_breaks_combo_key_modes: &[],
        total_formula: TotalFormula::Lr2,
        gauge_table: GaugeTable::Lr2,
        fixed_gauge_property: Some(GaugeProperty::Lr2),
        beatoraja_damage_scale: false,
    };

    pub const DX: Self = Self {
        mode: RuleMode::Dx,
        // DX MODE は倍率を使わないが、`#RANK` の読み替えは beatoraja の表に従う。
        rank_table: RankTable::Beatoraja,
        window_ranking: WindowRanking::Fixed,
        fixed_percent: Some(100),
        exrank_events_applied: false,
        base_windows: BaseWindowSet::Dx,
        legacy_pop_replay_windows: true,
        multi_bad: true,
        suppress_ln_start_late_bad: true,
        defer_early_ln_release: false,
        bad_not_consumed_key_modes: &[KeyMode::K9],
        empty_poor_breaks_combo_key_modes: &[KeyMode::K9],
        total_formula: TotalFormula::Beatoraja,
        gauge_table: GaugeTable::Dx,
        fixed_gauge_property: None,
        beatoraja_damage_scale: false,
    };

    /// BAD でノーツを消費するか。
    pub fn bad_consumes_note(&self, key_mode: KeyMode) -> bool {
        !self.bad_not_consumed_key_modes.contains(&key_mode)
    }

    /// 空 POOR がコンボを切るか。
    pub fn empty_poor_breaks_combo(&self, key_mode: KeyMode) -> bool {
        self.empty_poor_breaks_combo_key_modes.contains(&key_mode)
    }
}

impl RuleMode {
    /// このルールの設定の束。
    pub const fn profile(self) -> &'static RuleProfile {
        match self {
            Self::Beatoraja => &RuleProfile::BEATORAJA,
            Self::Lr2Oraja => &RuleProfile::LR2ORAJA,
            Self::Dx => &RuleProfile::DX,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_mode_matches_rule_mode() {
        for mode in RuleMode::ALL {
            assert_eq!(mode.profile().mode, mode);
        }
    }

    /// `docs/rule.md` の「モードの概要」の表と同じ値であること。
    #[test]
    fn profile_matches_documented_rule_table() {
        let [beatoraja, lr2, dx] = RuleMode::ALL.map(|mode| mode.profile());
        assert_eq!([beatoraja.multi_bad, lr2.multi_bad, dx.multi_bad], [false, true, true]);
        assert_eq!(
            [
                beatoraja.suppress_ln_start_late_bad,
                lr2.suppress_ln_start_late_bad,
                dx.suppress_ln_start_late_bad
            ],
            [false, true, true]
        );
        for key_mode in [KeyMode::K5, KeyMode::K7, KeyMode::K9, KeyMode::K10, KeyMode::K14] {
            assert_eq!(beatoraja.bad_consumes_note(key_mode), key_mode != KeyMode::K9);
            assert!(lr2.bad_consumes_note(key_mode));
            assert_eq!(dx.bad_consumes_note(key_mode), key_mode != KeyMode::K9);
            assert_eq!(
                beatoraja.empty_poor_breaks_combo(key_mode),
                matches!(key_mode, KeyMode::K5 | KeyMode::K10 | KeyMode::K9)
            );
            assert!(!lr2.empty_poor_breaks_combo(key_mode));
            assert_eq!(dx.empty_poor_breaks_combo(key_mode), key_mode == KeyMode::K9);
        }
    }
}
