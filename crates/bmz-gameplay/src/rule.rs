use bmz_core::key_mode::RuleKeyMode;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum RuleMode {
    #[default]
    Beatoraja,
    Lr2Oraja,
    /// 選択肢には出さない。古い記録・リプレイ・IR のデータを読むためだけに残す。
    Dx,
    Lr2,
    NantokaMania,
}

impl RuleMode {
    /// すべての値。この順の番号はスキンへ渡すので、既存の番号は変えずに後ろへ足す。
    pub const ALL: [Self; 5] =
        [Self::Beatoraja, Self::Lr2Oraja, Self::Dx, Self::Lr2, Self::NantokaMania];

    /// 設定・選曲・Practice・追加ルール・CLI で選べる値（画面に出す順）。
    pub const SELECTABLE: [Self; 4] =
        [Self::Beatoraja, Self::Lr2Oraja, Self::NantokaMania, Self::Lr2];

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Beatoraja => "beatoraja",
            Self::Lr2Oraja => "LR2oraja",
            Self::Dx => "DX",
            Self::Lr2 => "LR2",
            Self::NantokaMania => "ナントカマニア",
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Beatoraja => "Beatoraja",
            Self::Lr2Oraja => "Lr2Oraja",
            Self::Dx => "Dx",
            Self::Lr2 => "Lr2",
            Self::NantokaMania => "NantokaMania",
        }
    }

    pub fn from_str_opt(value: &str) -> Option<Self> {
        match value {
            "Beatoraja" => Some(Self::Beatoraja),
            "Lr2Oraja" => Some(Self::Lr2Oraja),
            "Dx" => Some(Self::Dx),
            "Lr2" => Some(Self::Lr2),
            "NantokaMania" => Some(Self::NantokaMania),
            _ => None,
        }
    }

    /// 選べない値を、今の値へ置き換える（`Dx` は `NantokaMania`）。設定の読み込みに使う。
    pub const fn selectable(self) -> Self {
        match self {
            Self::Dx => Self::NantokaMania,
            other => other,
        }
    }

    /// 設定の欄を読む。`Dx` は `NantokaMania` にする。記録やリプレイの読み込みには使わない。
    pub fn deserialize_selectable<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        Self::deserialize(deserializer).map(Self::selectable)
    }

    /// 判定幅が固定のルールか（`#RANK`・EXPAND JUDGE などで変わらない）。
    pub const fn has_fixed_windows(self) -> bool {
        matches!(self, Self::Dx | Self::NantokaMania)
    }

    /// ナントカマニアの判定・ゲージを使うか。9K はこのルールに元が無いので、DX の 9K（POP）を使う。
    pub const fn uses_nantoka_mania_tables(self, key_mode: RuleKeyMode) -> bool {
        matches!(self, Self::NantokaMania) && !matches!(key_mode, RuleKeyMode::K9)
    }

    /// 判定・ゲージの表を引くルール。ナントカマニアの 9K は DX の表を引く。
    pub const fn table_rule(self, key_mode: RuleKeyMode) -> Self {
        if matches!(self, Self::NantokaMania) && matches!(key_mode, RuleKeyMode::K9) {
            Self::Dx
        } else {
            self
        }
    }
}
