use super::*;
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
        // IR は BMS-IR だけなので、使う IR を選ぶ項目は設定画面に出さない（スキンの詳細設定にだけある）。
        if *id == SettingsEntryId::PrimaryIr {
            assert!(!seen.contains(&CatalogId::Profile(*id)));
            continue;
        }
        assert!(seen.contains(&CatalogId::Profile(*id)), "{id:?} is missing from the catalog");
    }
    for id in AppSettingsEntryId::ALL {
        assert!(seen.contains(&CatalogId::App(*id)), "{id:?} is missing from the catalog");
    }
    assert_eq!(
        CATALOG.len(),
        SettingsEntryId::ALL.len() - 2 + AppSettingsEntryId::ALL.len(),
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

/// 面の差は無い: 全項目が BMZ メニューにも設定フォルダにも出る（Issue #132 段階5）。
/// 意図して片方に出さない項目を足すときは、ここに理由つきで一覧にする。
#[test]
fn surface_differences_are_the_intended_ones() {
    let folder_only: Vec<_> = folder_only_entries().map(|entry| entry.id).collect();
    assert!(folder_only.is_empty(), "folder-only entries: {folder_only:?}");
    let menu_only: Vec<_> =
        CATALOG.iter().filter(|entry| entry.menu && !entry.folder).map(|entry| entry.id).collect();
    assert!(menu_only.is_empty(), "menu-only entries: {menu_only:?}");
}

#[test]
fn every_catalog_entry_is_on_at_least_one_surface() {
    for entry in CATALOG {
        assert!(entry.menu || entry.folder, "{:?} is on no surface", entry.id);
    }
}

/// Entries that differ from each other (1P / 2P, a slot, a condition) must not share one description.
/// `STILL_SHARED` lists the keys allowed to be shared on purpose (Issue #209).
#[test]
fn description_keys_are_not_shared_between_different_entries() {
    const STILL_SHARED: [&str; 0] = [];
    let mut owners: std::collections::HashMap<&str, Vec<CatalogId>> =
        std::collections::HashMap::new();
    for entry in CATALOG {
        owners.entry(entry.id.description_key()).or_default().push(entry.id);
    }
    for (key, ids) in owners {
        if ids.len() > 1 && !STILL_SHARED.contains(&key) {
            panic!("{key} is shared by {ids:?}");
        }
    }
}

/// 大見出しと見出しの割り当て（Issue #326）。
#[test]
fn play_settings_are_split_as_agreed() {
    let heading_of = |id| {
        CATALOG
            .iter()
            .find(|entry| entry.id == CatalogId::Profile(id))
            .map(|entry| (entry.heading, entry.assist))
            .unwrap()
    };
    for id in SettingsEntryId::ASSIST_ENTRIES
        .iter()
        .chain(SettingsEntryId::ASSIST_NOTE_ENTRIES)
        .chain(SettingsEntryId::ASSIST_JUDGE_ENTRIES)
        .copied()
    {
        if !matches!(id, SettingsEntryId::Freq | SettingsEntryId::FreqAudio) {
            assert_eq!(heading_of(id), (SettingsHeading::PlayOptions, true), "{id:?}");
        }
    }
    assert_eq!(heading_of(SettingsEntryId::HsFix), (SettingsHeading::HispeedLane, false));
    assert_eq!(heading_of(SettingsEntryId::LnModePolicy), (SettingsHeading::Layout, false));
    assert_eq!(SettingsHeading::HispeedLane.tab(), SettingsTab::HispeedLane);
    assert_eq!(SettingsHeading::ALL.first(), Some(&SettingsHeading::PlayOptions));
}
