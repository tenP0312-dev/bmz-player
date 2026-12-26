use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::cli::DISCORD_FREE_MAX_SIZE_MB;

/// 動画出力の画面の入力のうち、譜面が変わっても使える値。
///
/// ファイル名、同じ名前の置き換え、リプレイの選択、シードは残さない。CLI の `export video` は
/// この設定を読まない（画面がコマンドライン引数にして渡す）。
///
/// 手で書き換えた `profile.toml` でも起動できるように、型が合わない項目は既定値にする。
/// 値の中身は、動画出力の画面が読み込むときに確かめる。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VideoExportSettings {
    /// `--max-size`（MB）。空文字列は「指定なし」。
    pub max_size_mb: String,
    /// 「ファイルサイズ」で「MB で指定」を選んでいる。
    pub custom_size: bool,
    pub ir_ranking: bool,
    pub metadata: bool,
    pub battle: bool,
    /// 出力に使うプロファイル。無ければ現在のプロファイル。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// それ以外の指定した項目。キーは `--` を除いた `export video` のオプション名。
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
}

impl Default for VideoExportSettings {
    fn default() -> Self {
        Self {
            max_size_mb: DISCORD_FREE_MAX_SIZE_MB.to_owned(),
            custom_size: false,
            ir_ranking: true,
            metadata: false,
            battle: false,
            profile: None,
            options: BTreeMap::new(),
        }
    }
}

impl VideoExportSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl<'de> Deserialize<'de> for VideoExportSettings {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = toml::Value::deserialize(deserializer)?;
        let mut settings = Self::default();
        let Some(table) = value.as_table() else { return Ok(settings) };
        let text = |key: &str| table.get(key).and_then(toml::Value::as_str).map(str::to_owned);
        let flag = |key: &str| table.get(key).and_then(toml::Value::as_bool);
        if let Some(size) = text("max_size_mb") {
            settings.max_size_mb = size;
        }
        settings.custom_size = flag("custom_size").unwrap_or(settings.custom_size);
        settings.ir_ranking = flag("ir_ranking").unwrap_or(settings.ir_ranking);
        settings.metadata = flag("metadata").unwrap_or(settings.metadata);
        settings.battle = flag("battle").unwrap_or(settings.battle);
        settings.profile = text("profile");
        if let Some(options) = table.get("options").and_then(toml::Value::as_table) {
            settings.options = options
                .iter()
                .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
                .collect();
        }
        Ok(settings)
    }
}
