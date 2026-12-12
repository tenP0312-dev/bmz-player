use super::*;
use crate::config::app_settings_registry::AppSettingsSection;
use std::collections::HashSet;

const EN_FTL: &str = include_str!("../../i18n/locales/en.ftl");
const LOCALE_FTLS: [(&str, &str); 6] = [
    ("ja", include_str!("../../i18n/locales/ja.ftl")),
    ("en", EN_FTL),
    ("ko", include_str!("../../i18n/locales/ko.ftl")),
    ("zh-CN", include_str!("../../i18n/locales/zh-CN.ftl")),
    ("zh-TW", include_str!("../../i18n/locales/zh-TW.ftl")),
    ("zh-HK", include_str!("../../i18n/locales/zh-HK.ftl")),
];

fn ftl_message<'a>(ftl: &'a str, key: &str) -> Option<&'a str> {
    ftl.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix(" ="))
}

fn folder_lists() -> HashSet<CatalogId> {
    let profile_lists = [
        SettingsEntryId::VOLUME_ENTRIES,
        SettingsEntryId::JUDGE_ENTRIES,
        SettingsEntryId::PLAY_ENTRIES,
        SettingsEntryId::SEVEN_TO_NINE_ENTRIES,
        SettingsEntryId::ASSIST_ENTRIES,
        SettingsEntryId::ASSIST_NOTE_ENTRIES,
        SettingsEntryId::ASSIST_JUDGE_ENTRIES,
        SettingsEntryId::DISPLAY_ENTRIES,
        SettingsEntryId::INPUT_ENTRIES,
        SettingsEntryId::SELECT_ENTRIES,
        SettingsEntryId::HISPEED_8K_ENTRIES,
        SettingsEntryId::REPLAY_ENTRIES,
        SettingsEntryId::UI_ENTRIES,
    ];
    let app_lists = [
        AppSettingsEntryId::VIDEO_ENTRIES,
        AppSettingsEntryId::INPUT_ENTRIES,
        AppSettingsEntryId::SELECT_ENTRIES,
    ];
    let mut set = HashSet::new();
    for id in profile_lists.iter().flat_map(|list| list.iter()) {
        set.insert(CatalogId::Profile(*id));
    }
    for id in app_lists.iter().flat_map(|list| list.iter()) {
        set.insert(CatalogId::App(*id));
    }
    // 音声のフォルダは、バックエンドに応じて出す項目を決める（全項目が出うる）。
    for id in AppSettingsEntryId::ALL {
        if id.section() == AppSettingsSection::Audio {
            set.insert(CatalogId::App(*id));
        }
    }
    set
}

#[test]
fn every_registry_entry_belongs_to_exactly_one_catalog_entry() {
    let mut seen = HashSet::new();
    for entry in CATALOG {
        assert!(seen.insert(entry.id), "{:?} is defined twice", entry.id);
    }
    for id in SettingsEntryId::ALL {
        if *id == SettingsEntryId::Assist {
            assert!(!seen.contains(&CatalogId::Profile(*id)), "legacy Assist must stay out");
            continue;
        }
        assert!(seen.contains(&CatalogId::Profile(*id)), "{id:?} is missing from the catalog");
    }
    for id in AppSettingsEntryId::ALL {
        assert!(seen.contains(&CatalogId::App(*id)), "{id:?} is missing from the catalog");
    }
    assert_eq!(
        CATALOG.len(),
        SettingsEntryId::ALL.len() - 1 + AppSettingsEntryId::ALL.len(),
        "the catalog has an entry that is not in a registry"
    );
}

#[test]
fn heading_scope_matches_where_the_entry_is_stored() {
    for entry in CATALOG {
        let expected = match entry.id {
            CatalogId::Profile(_) => SettingsScope::Profile,
            CatalogId::App(_) => SettingsScope::App,
        };
        assert_eq!(entry.scope(), expected, "{:?} is under {:?}", entry.id, entry.heading);
    }
}

#[test]
fn every_heading_has_entries_and_every_entry_has_label_and_description() {
    for heading in SettingsHeading::ALL {
        assert!(entries_under(*heading).next().is_some(), "{heading:?} is empty");
    }
    for entry in CATALOG {
        assert!(!entry.id.label().is_empty(), "{:?} has no label", entry.id);
        let key = entry.id.description_key();
        assert!(!key.is_empty(), "{:?} has no description key", entry.id);
        let defined = EN_FTL.lines().any(|line| line.starts_with(&format!("{key} =")));
        assert!(defined, "{:?}: {key} is not defined in en.ftl", entry.id);
    }
}

#[test]
fn every_description_key_has_text_in_every_locale() {
    for entry in CATALOG {
        let key = entry.id.description_key();
        for (locale, ftl) in LOCALE_FTLS {
            let message = ftl_message(ftl, key).map(str::trim);
            assert!(
                message.is_some_and(|message| !message.is_empty()),
                "{:?}: {key} has no text in {locale}",
                entry.id
            );
        }
    }
}

#[test]
fn folder_flag_matches_the_folder_lists() {
    let in_folder = folder_lists();
    for entry in CATALOG {
        assert_eq!(
            entry.folder,
            in_folder.contains(&entry.id),
            "{:?}: catalog folder flag differs from the registry list",
            entry.id
        );
    }
    for id in &in_folder {
        assert!(CATALOG.iter().any(|entry| entry.id == *id), "{id:?} is not in the catalog");
    }
}

#[test]
fn folder_only_entries_are_the_intended_ones() {
    use SettingsEntryId as S;
    let mut expected: HashSet<CatalogId> = [
        S::RandomMixTargetLevel,
        S::RandomMixMaxLevel,
        S::RandomMixMinLevel,
        S::RandomMixBpmRange,
        S::RandomMixMaxBpm,
        S::RandomMixMinBpm,
        S::RandomMixStages,
        S::AnalogTicksPerScroll,
        S::LaneCoverStep,
        S::LaneCoverHoldDelayMs,
        S::LaneCoverHoldStep,
        S::LaneCoverWheelStep,
    ]
    .into_iter()
    .map(CatalogId::Profile)
    .collect();
    expected.extend(S::HISPEED_8K_ENTRIES.iter().copied().map(CatalogId::Profile));
    let actual: HashSet<CatalogId> = folder_only_entries().map(|entry| entry.id).collect();
    assert_eq!(actual, expected);
    assert_eq!(actual.len(), 20);
}

#[test]
fn every_catalog_entry_is_on_at_least_one_surface() {
    for entry in CATALOG {
        assert!(entry.menu || entry.folder, "{:?} is on no surface", entry.id);
    }
}
