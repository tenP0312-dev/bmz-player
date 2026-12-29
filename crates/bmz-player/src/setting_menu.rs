//! Items a select skin lists with `bmzSettingMenu`: options of the play skin and play
//! settings. The skin decides the order and draws the names; this reads and changes values.
use bmz_core::key_mode::InputKeyMode;
use bmz_render::scene::SettingMenuRow;
use bmz_render::scene::detail_options::DetailValueKind;

use crate::config::profile_config::ProfileConfig;
use crate::config::settings_registry::{
    SettingsEntryId, adjust_settings_value, format_settings_value,
};
use crate::i18n::Localizer;
use crate::select_detail_options::{CATALOG, DetailOptionDef};

/// Items kept from one skin; the skin API has this many rows.
pub const MAX_ITEMS: usize = bmz_render::skin::SETTING_MENU_ROWS;

#[derive(Debug, Clone)]
pub enum SettingMenuItem {
    /// An option of the play skin, by its saved name.
    Skin(String),
    /// A setting that the detail options already know how to change.
    Detail(DetailOptionDef),
    Setting(PlainSetting),
    /// A name this version does not know. The row stays so that later rows keep their place.
    Unknown,
}

#[derive(Debug, Clone, Copy)]
pub struct PlainSetting {
    key: &'static str,
    pub entry: SettingsEntryId,
    pub mode_scoped: bool,
    kind: PlainKind,
}

#[derive(Debug, Clone, Copy)]
enum PlainKind {
    Number { step: i32 },
    Choices(&'static [&'static str]),
}

const ON_OFF: PlainKind = PlainKind::Choices(&["OFF", "ON"]);
const LANE_AMOUNT: PlainKind = PlainKind::Number { step: 10 };

const fn plain(
    key: &'static str,
    entry: SettingsEntryId,
    mode_scoped: bool,
    kind: PlainKind,
) -> PlainSetting {
    PlainSetting { key, entry, mode_scoped, kind }
}

/// Settings outside the detail options catalog. Choices use the registry's own labels.
const PLAIN: &[PlainSetting] = &[
    plain("sudden", SettingsEntryId::Sudden, true, LANE_AMOUNT),
    plain("lift", SettingsEntryId::Lift, true, LANE_AMOUNT),
    plain("hidden", SettingsEntryId::Hidden, true, LANE_AMOUNT),
    plain(
        "fast-slow-scope",
        SettingsEntryId::FastSlowDisplayScope,
        false,
        PlainKind::Choices(&["AUTO", "THRESHOLD"]),
    ),
    plain(
        "fast-slow-threshold",
        SettingsEntryId::FastSlowDisplayThresholdMs,
        false,
        PlainKind::Number { step: 1 },
    ),
    plain("end-at-last-note", SettingsEntryId::EndPlayAtLastNote, false, ON_OFF),
    plain("replay-auto-save", SettingsEntryId::ReplayAutoSave, false, ON_OFF),
    plain(
        "bga-expand",
        SettingsEntryId::BgaExpand,
        false,
        PlainKind::Choices(&["KEEP ASPECT", "FULL", "OFF"]),
    ),
];

impl SettingMenuItem {
    /// `skin:<option name>` or `play:<setting name>`.
    pub fn parse(text: &str) -> Self {
        if let Some(name) = text.strip_prefix("skin:") {
            return Self::Skin(name.to_string());
        }
        let known = text.strip_prefix("play:").and_then(|key| {
            CATALOG.iter().find(|item| item.key == key).map(|item| Self::Detail(*item)).or_else(
                || PLAIN.iter().find(|item| item.key == key).map(|item| Self::Setting(*item)),
            )
        });
        known.unwrap_or_else(|| {
            tracing::warn!(item = text, "unknown item in the select skin's setting menu");
            Self::Unknown
        })
    }

    pub fn is_number(&self) -> bool {
        match self {
            Self::Detail(item) => matches!(item.kind, DetailValueKind::Number { .. }),
            Self::Setting(item) => matches!(item.kind, PlainKind::Number { .. }),
            Self::Skin(_) | Self::Unknown => false,
        }
    }

    /// The row of a play setting. Skin options are read by the caller.
    pub fn setting_row(&self, p: &ProfileConfig, text: &Localizer) -> SettingMenuRow {
        match self {
            Self::Detail(item) if self.is_number() => {
                number_row(format_settings_value(p, item.setting), item.value(p))
            }
            Self::Detail(item) => {
                choice_row(item.choice_labels(p, text), usize::try_from(item.value(p)).ok())
            }
            Self::Setting(item) => {
                let value = format_settings_value(p, item.entry);
                match item.kind {
                    PlainKind::Number { .. } => {
                        let number = match item.entry {
                            SettingsEntryId::Sudden => p.lane.sudden,
                            SettingsEntryId::Lift => p.lane.lift,
                            SettingsEntryId::Hidden => p.lane.hidden,
                            _ => p.judge.fast_slow_display_threshold_ms,
                        };
                        number_row(value, i64::from(number))
                    }
                    PlainKind::Choices(labels) => {
                        let index = labels.iter().position(|label| *label == value);
                        choice_row(labels.iter().map(|label| label.to_string()).collect(), index)
                    }
                }
            }
            Self::Skin(_) | Self::Unknown => SettingMenuRow::default(),
        }
    }
}

fn number_row(label: String, number: i64) -> SettingMenuRow {
    SettingMenuRow { label, value: number, choices: Vec::new(), editable: true }
}

pub fn choice_row(choices: Vec<String>, index: Option<usize>) -> SettingMenuRow {
    let label = index.and_then(|index| choices.get(index)).cloned().unwrap_or_default();
    SettingMenuRow {
        label,
        value: index.map_or(-1, |index| index as i64),
        editable: choices.len() > 1,
        choices,
    }
}

impl PlainSetting {
    /// Steps the value; numbers stop at their ends and choices wrap around.
    pub fn adjust(self, p: &mut ProfileConfig, mode: InputKeyMode, direction: i32) -> bool {
        if self.mode_scoped {
            p.activate_play_mode(mode);
        }
        let delta = match self.kind {
            PlainKind::Number { step } => step * direction,
            PlainKind::Choices(_) => direction,
        };
        let changed = adjust_settings_value(p, self.entry, delta);
        if changed && self.mode_scoped {
            p.sync_active_play_mode();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::AppLocale;

    #[test]
    fn every_known_item_reads_and_steps_through_its_values() {
        let text = Localizer::new(AppLocale::En);
        let keys = CATALOG.iter().map(|item| item.key).chain(PLAIN.iter().map(|item| item.key));
        for key in keys {
            let item = SettingMenuItem::parse(&format!("play:{key}"));
            let mut p = ProfileConfig::new_default("test", "Test", 0);
            let first = item.setting_row(&p, &text);
            // 使える IR が無い既定のプロファイルでは「未設定」だけで、変えられない。
            if key == "primary-ir" {
                assert_eq!(first.choices.len(), 1);
                continue;
            }
            assert!(first.editable && !first.label.is_empty(), "{key}: {first:?}");
            let mut step = |direction| match &item {
                SettingMenuItem::Detail(item) => {
                    item.adjust(&mut p, Some(InputKeyMode::K7), direction)
                }
                SettingMenuItem::Setting(item) => item.adjust(&mut p, InputKeyMode::K7, direction),
                _ => panic!("{key} is not known"),
            };
            if item.is_number() {
                assert!(step(1) || step(-1), "{key} never changes");
                continue;
            }
            let count = first.choices.len() as i64;
            for turn in 1..=count {
                let changed = match &item {
                    SettingMenuItem::Detail(item) => item.adjust(&mut p, Some(InputKeyMode::K7), 1),
                    SettingMenuItem::Setting(item) => item.adjust(&mut p, InputKeyMode::K7, 1),
                    _ => false,
                };
                let row = item.setting_row(&p, &text);
                assert!(changed, "{key}");
                // The listed order is the stepping order, and it wraps around.
                assert_eq!(row.value, (first.value + turn) % count, "{key}");
            }
        }
    }

    #[test]
    fn unknown_items_keep_a_row_without_a_value() {
        let text = Localizer::new(AppLocale::En);
        let p = ProfileConfig::new_default("test", "Test", 0);
        for name in ["play:nothing", "nothing"] {
            let row = SettingMenuItem::parse(name).setting_row(&p, &text);
            assert!(!row.editable && row.label.is_empty());
        }
    }
}
