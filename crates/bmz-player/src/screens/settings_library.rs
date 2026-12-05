//! Library / IR / system folders of the settings folder. Every row is a
//! `SettingsChoice` or `SettingsAction`: nothing is written until the edit is
//! confirmed, and the write goes through the same config fields as the BMZ menu.
//! Rows that need typed text (adding a folder or table, login) stay in the BMZ menu.

use std::path::Path;

use crate::config::app_config::{AppConfig, LogLevel};
use crate::config::profile_config::{IrSendPolicyConfig, ProfileConfig};
use crate::i18n::{AppLocale, Localizer};
use crate::screens::select_model::SelectItem;
use crate::screens::settings_model::{
    SettingsActionKind, SettingsActionRow, SettingsChoice, SettingsChoiceRow, SettingsChoiceTarget,
    SettingsFolderExtras,
};

/// An ON / OFF setting. The key of the confirmed choice is `"on"` or `"off"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsToggle {
    ScanFollowSymlinks,
    ScanOnStartup,
    TablesFetchOnStartup,
    IpfsEnabled,
    HttpEnabled,
    HttpKeepArchive,
    ScreenshotClipboard,
    LogFile,
    SkipTitle,
    IrPrefetchGlobal,
    IrPrefetchRival,
}

/// Which config file a confirmed choice changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangedConfig {
    App,
    Profile,
}

impl SettingsToggle {
    fn label_key(self) -> &'static str {
        match self {
            Self::ScanFollowSymlinks => "settings-scan-follow-symlinks",
            Self::ScanOnStartup => "settings-scan-on-startup",
            Self::TablesFetchOnStartup => "settings-tables-fetch-on-startup",
            Self::IpfsEnabled => "settings-downloads-ipfs-enable",
            Self::HttpEnabled => "settings-downloads-http-enable",
            Self::HttpKeepArchive => "settings-downloads-keep-archive",
            Self::ScreenshotClipboard => "settings-screenshot-copy-clipboard",
            Self::LogFile => "settings-logging-file",
            Self::SkipTitle => "settings-skip-title",
            Self::IrPrefetchGlobal => "profile-ir-prefetch-global",
            Self::IrPrefetchRival => "profile-ir-prefetch-rival",
        }
    }

    fn help_key(self) -> &'static str {
        match self {
            Self::HttpKeepArchive => "settings-downloads-keep-archive-help",
            Self::LogFile => "settings-logging-help",
            Self::SkipTitle => "settings-skip-title-help",
            _ => "settings-folder-toggle-help",
        }
    }

    fn value(self, app: &AppConfig, profile: &ProfileConfig) -> bool {
        match self {
            Self::ScanFollowSymlinks => app.scan.follow_symlinks,
            Self::ScanOnStartup => app.scan.auto_rescan_on_startup,
            Self::TablesFetchOnStartup => app.tables.auto_fetch_on_startup,
            Self::IpfsEnabled => app.downloads.ipfs_enabled,
            Self::HttpEnabled => app.downloads.http_enabled,
            Self::HttpKeepArchive => app.downloads.http_keep_archive,
            Self::ScreenshotClipboard => app.screenshot.copy_to_clipboard,
            Self::LogFile => app.logging.file_logging,
            Self::SkipTitle => app.skip_title,
            Self::IrPrefetchGlobal => profile.ir.prefetch_global_ranking_on_score_submit,
            Self::IrPrefetchRival => profile.ir.prefetch_rival_ranking_on_score_submit,
        }
    }

    fn set(self, app: &mut AppConfig, profile: &mut ProfileConfig, value: bool) -> ChangedConfig {
        match self {
            Self::ScanFollowSymlinks => app.scan.follow_symlinks = value,
            Self::ScanOnStartup => app.scan.auto_rescan_on_startup = value,
            Self::TablesFetchOnStartup => app.tables.auto_fetch_on_startup = value,
            Self::IpfsEnabled => app.downloads.ipfs_enabled = value,
            Self::HttpEnabled => app.downloads.http_enabled = value,
            Self::HttpKeepArchive => app.downloads.http_keep_archive = value,
            Self::ScreenshotClipboard => app.screenshot.copy_to_clipboard = value,
            Self::LogFile => app.logging.file_logging = value,
            Self::SkipTitle => app.skip_title = value,
            Self::IrPrefetchGlobal => profile.ir.prefetch_global_ranking_on_score_submit = value,
            Self::IrPrefetchRival => profile.ir.prefetch_rival_ranking_on_score_submit = value,
        }
        match self {
            Self::IrPrefetchGlobal | Self::IrPrefetchRival => ChangedConfig::Profile,
            _ => ChangedConfig::App,
        }
    }
}

const LOG_LEVELS: [(LogLevel, &str); 5] = [
    (LogLevel::Trace, "trace"),
    (LogLevel::Debug, "debug"),
    (LogLevel::Info, "info"),
    (LogLevel::Warn, "warn"),
    (LogLevel::Error, "error"),
];

const SEND_POLICIES: [(IrSendPolicyConfig, &str, &str); 3] = [
    (IrSendPolicyConfig::UpdateScore, "update_score", "UPDATE SCORE"),
    (IrSendPolicyConfig::Always, "always", "ALWAYS"),
    (IrSendPolicyConfig::CompleteSong, "complete_song", "COMPLETE SONG"),
];

/// The BMS-IR provider is the fork's only IR slot.
fn bms_ir_provider_mut(
    profile: &mut ProfileConfig,
) -> Option<&mut crate::config::profile_config::IrProviderConfig> {
    profile.ir.providers.iter_mut().find(|provider| crate::ir::bms_ir::is_bms_ir_config(provider))
}

/// Writes a confirmed choice into the configs. Returns the changed file, or `None`
/// when nothing changed (same value, unknown key or a row that no longer exists).
pub fn apply_choice_to_config(
    app: &mut AppConfig,
    profile: &mut ProfileConfig,
    target: SettingsChoiceTarget,
    key: &str,
) -> Option<ChangedConfig> {
    let on = match key {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    };
    match target {
        SettingsChoiceTarget::Toggle(toggle) => {
            let value = on?;
            (toggle.value(app, profile) != value).then(|| toggle.set(app, profile, value))
        }
        SettingsChoiceTarget::SongRootEnabled(index) => {
            let root = app.songs.roots.get_mut(index)?;
            let value = on?;
            (root.enabled != value).then(|| root.enabled = value)?;
            Some(ChangedConfig::App)
        }
        SettingsChoiceTarget::SongRootRecursive(index) => {
            let root = app.songs.roots.get_mut(index)?;
            let value = on?;
            (root.recursive != value).then(|| root.recursive = value)?;
            Some(ChangedConfig::App)
        }
        SettingsChoiceTarget::TableEnabled(index) => {
            let source = app.tables.sources.get_mut(index)?;
            let value = on?;
            (source.enabled != value).then(|| source.enabled = value)?;
            Some(ChangedConfig::App)
        }
        SettingsChoiceTarget::LogLevel => {
            let level = LOG_LEVELS.iter().find(|(_, name)| *name == key)?.0;
            (app.logging.level != level).then(|| app.logging.level = level)?;
            Some(ChangedConfig::App)
        }
        SettingsChoiceTarget::Judge => {
            let selection = crate::judge_plugins::parse_judge_selection(key).ok()?;
            (profile.play.judge_selection() != selection)
                .then(|| profile.play.set_judge_selection(selection))?;
            Some(ChangedConfig::Profile)
        }
        SettingsChoiceTarget::IrSendPolicy => {
            let policy = SEND_POLICIES.iter().find(|(_, name, _)| *name == key)?.0;
            let provider = bms_ir_provider_mut(profile)?;
            (provider.send_policy != policy).then(|| provider.send_policy = policy)?;
            Some(ChangedConfig::Profile)
        }
        _ => None,
    }
}

/// Play フォルダの「判定」。内蔵 3 ルールと `data/judges/` のプラグインを並べる。
/// 選択肢のキーは CLI の `--judge` と同じ（`beatoraja` / `lr2oraja` / `dx` / `plugin:<id>`）。
/// 選んでいるプラグインのファイルが無いときも、その値を末尾に出す（黙って内蔵ルールに見せない）。
pub fn judge_choice_row(
    text: Localizer,
    profile: &ProfileConfig,
    extras: &SettingsFolderExtras,
) -> SelectItem {
    use crate::config::profile_config::JudgeSelection;
    use bmz_gameplay::rule::RuleMode;
    let mut choices: Vec<SettingsChoice> = [
        ("beatoraja", RuleMode::Beatoraja),
        ("lr2oraja", RuleMode::Lr2Oraja),
        ("dx", RuleMode::Dx),
    ]
    .into_iter()
    .map(|(key, mode)| SettingsChoice::new(key, mode.display_name()))
    .collect();
    choices.extend(
        extras
            .judge_plugins
            .iter()
            .map(|id| SettingsChoice::new(format!("plugin:{id}"), format!("[{id}]"))),
    );
    let current_key = match profile.play.judge_selection() {
        JudgeSelection::Builtin(mode) => mode.as_str().to_ascii_lowercase(),
        JudgeSelection::Plugin(id) => format!("plugin:{id}"),
    };
    let current = match choices.iter().position(|choice| choice.key == current_key) {
        Some(index) => index,
        None => {
            let id = current_key.strip_prefix("plugin:").unwrap_or(&current_key);
            choices.push(SettingsChoice::new(current_key.clone(), format!("[{id}] (missing)")));
            choices.len() - 1
        }
    };
    choice_row(
        SettingsChoiceTarget::Judge,
        text.text("settings-judge-choice"),
        text.text("settings-judge-choice-help"),
        choices,
        current,
    )
}

fn on_off_choices(value: bool) -> (Vec<SettingsChoice>, usize) {
    (vec![SettingsChoice::new("off", "OFF"), SettingsChoice::new("on", "ON")], usize::from(value))
}

fn choice_row(
    target: SettingsChoiceTarget,
    label: String,
    description: String,
    choices: Vec<SettingsChoice>,
    current: usize,
) -> SelectItem {
    SelectItem::SettingsChoice(SettingsChoiceRow { target, label, description, choices, current })
}

fn on_off_row(
    target: SettingsChoiceTarget,
    label: String,
    description: String,
    value: bool,
) -> SelectItem {
    let (choices, current) = on_off_choices(value);
    choice_row(target, label, description, choices, current)
}

fn toggle_row(
    text: Localizer,
    toggle: SettingsToggle,
    app: &AppConfig,
    profile: &ProfileConfig,
) -> SelectItem {
    on_off_row(
        SettingsChoiceTarget::Toggle(toggle),
        text.text(toggle.label_key()),
        text.text(toggle.help_key()),
        toggle.value(app, profile),
    )
}

fn action_row(text: Localizer, kind: SettingsActionKind) -> SelectItem {
    let (label, help) = match kind {
        SettingsActionKind::LibraryReparseAll => {
            ("settings-library-reparse-all", "settings-library-reparse-all-help")
        }
        SettingsActionKind::FetchEnabledTables => {
            ("settings-tables-fetch-enabled", "settings-tables-help")
        }
        SettingsActionKind::OpenDataMigration => {
            ("settings-library-data-migration", "settings-library-data-migration-help")
        }
        // `LibraryRescan`; the controller rows are built in `settings_model`.
        _ => ("settings-library-rescan", "settings-library-reparse-all-help"),
    };
    SelectItem::SettingsAction(SettingsActionRow {
        kind,
        label: text.text(label),
        description: text.text(help),
        value: String::new(),
    })
}

/// A row that opens the on-screen keyboard. `value` is what it holds now (`-` when empty).
pub fn text_row(
    text: Localizer,
    kind: SettingsActionKind,
    label_key: &str,
    help_key: &str,
    value: String,
) -> SelectItem {
    let value = if value.trim().is_empty() { "-".to_string() } else { value };
    SelectItem::SettingsAction(SettingsActionRow {
        kind,
        label: text.text(label_key),
        description: text.text(help_key),
        value,
    })
}

fn song_folder_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    Path::new(trimmed)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
        .to_owned()
}

/// The top of the library folder: data migration lives in the BMZ menu.
pub fn library_root_actions(locale: AppLocale) -> Vec<SelectItem> {
    vec![action_row(Localizer::new(locale), SettingsActionKind::OpenDataMigration)]
}

pub fn song_folder_items(
    locale: AppLocale,
    app: &AppConfig,
    profile: &ProfileConfig,
) -> Vec<SelectItem> {
    let text = Localizer::new(locale);
    let mut items = Vec::new();
    for (index, root) in app.songs.roots.iter().enumerate() {
        let name = song_folder_name(&root.path);
        items.push(on_off_row(
            SettingsChoiceTarget::SongRootEnabled(index),
            format!("{name}: {}", text.text("common-enabled")),
            root.path.clone(),
            root.enabled,
        ));
        items.push(on_off_row(
            SettingsChoiceTarget::SongRootRecursive(index),
            format!("{name}: {}", text.text("settings-song-recursive")),
            root.path.clone(),
            root.recursive,
        ));
    }
    for toggle in [SettingsToggle::ScanFollowSymlinks, SettingsToggle::ScanOnStartup] {
        items.push(toggle_row(text, toggle, app, profile));
    }
    items.push(text_row(
        text,
        SettingsActionKind::SongRootAdd,
        "settings-song-add",
        "settings-song-add-help",
        String::new(),
    ));
    items.push(action_row(text, SettingsActionKind::LibraryRescan));
    items.push(action_row(text, SettingsActionKind::LibraryReparseAll));
    items
}

pub fn table_folder_items(
    locale: AppLocale,
    app: &AppConfig,
    profile: &ProfileConfig,
    extras: &SettingsFolderExtras,
) -> Vec<SelectItem> {
    let text = Localizer::new(locale);
    let mut items: Vec<SelectItem> = app
        .tables
        .sources
        .iter()
        .enumerate()
        .map(|(index, source)| {
            let name = extras
                .table_names
                .iter()
                .find(|(url, _)| *url == source.url)
                .map_or_else(|| source.url.clone(), |(_, name)| name.clone());
            on_off_row(
                SettingsChoiceTarget::TableEnabled(index),
                name,
                source.url.clone(),
                source.enabled,
            )
        })
        .collect();
    items.push(text_row(
        text,
        SettingsActionKind::TableAdd,
        "settings-tables-add",
        "settings-tables-add-help",
        String::new(),
    ));
    items.push(toggle_row(text, SettingsToggle::TablesFetchOnStartup, app, profile));
    items.push(action_row(text, SettingsActionKind::FetchEnabledTables));
    items
}

pub fn download_folder_items(
    locale: AppLocale,
    app: &AppConfig,
    profile: &ProfileConfig,
) -> Vec<SelectItem> {
    let text = Localizer::new(locale);
    [SettingsToggle::IpfsEnabled, SettingsToggle::HttpEnabled, SettingsToggle::HttpKeepArchive]
        .into_iter()
        .map(|toggle| toggle_row(text, toggle, app, profile))
        .collect()
}

pub fn ir_folder_items(
    locale: AppLocale,
    app: &AppConfig,
    profile: &ProfileConfig,
    extras: &SettingsFolderExtras,
) -> Vec<SelectItem> {
    let text = Localizer::new(locale);
    let mut items = Vec::new();
    // The only provider is BMS-IR. Without its config there is no policy to edit.
    if let Some(provider) =
        profile.ir.providers.iter().find(|provider| crate::ir::bms_ir::is_bms_ir_config(provider))
    {
        let choices =
            SEND_POLICIES.iter().map(|(_, key, label)| SettingsChoice::new(*key, *label)).collect();
        let current = SEND_POLICIES.iter().position(|(policy, ..)| *policy == provider.send_policy);
        items.push(choice_row(
            SettingsChoiceTarget::IrSendPolicy,
            text.text("profile-ir-send-policy"),
            text.text("settings-ir-send-policy-help"),
            choices,
            current.unwrap_or(0),
        ));
        // Login: the id and the game token are typed with the on-screen keyboard.
        // The token is never shown, only whether one is typed.
        let signed_in = !provider.provider_key.is_empty() && !provider.account_id.is_empty();
        let account = if provider.account_display_name.trim().is_empty() {
            provider.account_id.clone()
        } else {
            provider.account_display_name.clone()
        };
        items.push(text_row(
            text,
            SettingsActionKind::IrSetId,
            "profile-ir-login-id",
            "settings-ir-login-id-help",
            extras.ir_login_id.clone(),
        ));
        items.push(text_row(
            text,
            SettingsActionKind::IrSetToken,
            "profile-ir-game-token",
            "settings-ir-game-token-help",
            if extras.ir_token_typed { "********".to_string() } else { String::new() },
        ));
        items.push(text_row(
            text,
            SettingsActionKind::IrLogin,
            "profile-ir-login",
            "settings-ir-login-help",
            if signed_in { account } else { String::new() },
        ));
    }
    items.push(toggle_row(text, SettingsToggle::IrPrefetchGlobal, app, profile));
    items.push(toggle_row(text, SettingsToggle::IrPrefetchRival, app, profile));
    items
}

pub fn system_folder_items(
    locale: AppLocale,
    app: &AppConfig,
    profile: &ProfileConfig,
) -> Vec<SelectItem> {
    let text = Localizer::new(locale);
    let choices =
        LOG_LEVELS.iter().map(|(_, name)| SettingsChoice::new(*name, name.to_string())).collect();
    let current = LOG_LEVELS.iter().position(|(level, _)| *level == app.logging.level);
    vec![
        choice_row(
            SettingsChoiceTarget::LogLevel,
            text.text("settings-logging-level"),
            text.text("settings-logging-help"),
            choices,
            current.unwrap_or(2),
        ),
        toggle_row(text, SettingsToggle::LogFile, app, profile),
        toggle_row(text, SettingsToggle::ScreenshotClipboard, app, profile),
        toggle_row(text, SettingsToggle::SkipTitle, app, profile),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::app_config::{DifficultyTableSource, PathEntry};

    fn configs() -> (AppConfig, ProfileConfig) {
        (AppConfig::default(), ProfileConfig::new_default("default", "Default", 0))
    }

    fn choices(items: &[SelectItem]) -> Vec<&SettingsChoiceRow> {
        items
            .iter()
            .filter_map(|item| match item {
                SelectItem::SettingsChoice(row) => Some(row),
                _ => None,
            })
            .collect()
    }

    fn judge_row(profile: &ProfileConfig, plugins: &[&str]) -> SettingsChoiceRow {
        let extras = SettingsFolderExtras {
            judge_plugins: plugins.iter().map(|id| id.to_string()).collect(),
            ..SettingsFolderExtras::default()
        };
        match judge_choice_row(Localizer::new(AppLocale::En), profile, &extras) {
            SelectItem::SettingsChoice(row) => row,
            other => panic!("expected a choice row: {other:?}"),
        }
    }

    #[test]
    fn judge_row_lists_builtin_rules_then_plugins() {
        let (_, mut profile) = configs();
        let row = judge_row(&profile, &["iidx-like", "osu"]);
        assert_eq!(row.target, SettingsChoiceTarget::Judge);
        let keys: Vec<&str> = row.choices.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys, ["beatoraja", "lr2oraja", "dx", "plugin:iidx-like", "plugin:osu"]);
        assert_eq!(row.value_text(), "beatoraja");

        profile.play.set_judge_selection(crate::config::profile_config::JudgeSelection::Plugin(
            "osu".into(),
        ));
        let row = judge_row(&profile, &["iidx-like", "osu"]);
        assert_eq!(row.value_text(), "[osu]");
        assert_eq!(row.current, 4);
    }

    #[test]
    fn judge_row_keeps_a_missing_plugin_visible() {
        let (_, mut profile) = configs();
        profile.play.judge_plugin = Some("gone".into());
        let row = judge_row(&profile, &["osu"]);
        assert_eq!(row.choices.len(), 5, "3 built-in + 1 installed + the missing one");
        assert_eq!(row.value_text(), "[gone] (missing)");
    }

    #[test]
    fn judge_row_writes_the_same_fields_as_the_menu() {
        let (mut app, mut profile) = configs();
        profile.play.additional_rules = vec![bmz_gameplay::rule::RuleMode::Dx];
        let mut apply =
            |key| apply_choice_to_config(&mut app, &mut profile, SettingsChoiceTarget::Judge, key);
        assert_eq!(apply("plugin:osu"), Some(ChangedConfig::Profile));
        assert_eq!(profile.play.judge_plugin.as_deref(), Some("osu"));
        // 同じ値・不正な値は何も変えない。
        let mut apply =
            |key| apply_choice_to_config(&mut app, &mut profile, SettingsChoiceTarget::Judge, key);
        assert_eq!(apply("plugin:osu"), None);
        assert_eq!(apply("plugin:Bad_ID"), None);
        assert_eq!(apply("nonsense"), None);
        assert_eq!(apply("lr2oraja"), Some(ChangedConfig::Profile));
        assert_eq!(profile.play.judge_plugin, None);
        assert_eq!(profile.play.rule_mode, bmz_gameplay::rule::RuleMode::Lr2Oraja);
    }

    #[test]
    fn song_root_and_table_rows_write_the_menu_fields() {
        let (mut app, mut profile) = configs();
        app.songs.roots = vec![
            PathEntry { path: "/songs/a".into(), enabled: true, recursive: true },
            PathEntry { path: "/songs/b".into(), enabled: true, recursive: false },
        ];
        app.tables.sources =
            vec![DifficultyTableSource { url: "https://t/".into(), enabled: true }];

        let rows = song_folder_items(AppLocale::En, &app, &profile);
        let rows = choices(&rows);
        assert_eq!(rows.len(), 4 + 2, "two rows per folder and two scan toggles");
        assert_eq!(rows[0].label, "a: Enabled");
        assert_eq!(rows[3].current, 0, "folder b is not recursive");

        let apply = |app: &mut AppConfig, profile: &mut ProfileConfig, target, key| {
            apply_choice_to_config(app, profile, target, key)
        };
        assert_eq!(
            apply(&mut app, &mut profile, SettingsChoiceTarget::SongRootEnabled(1), "off"),
            Some(ChangedConfig::App)
        );
        assert!(!app.songs.roots[1].enabled);
        assert!(app.songs.roots[0].enabled, "other folders stay");
        assert_eq!(
            apply(&mut app, &mut profile, SettingsChoiceTarget::SongRootEnabled(1), "off"),
            None,
            "the same value is not a change"
        );
        assert_eq!(
            apply(&mut app, &mut profile, SettingsChoiceTarget::SongRootRecursive(1), "on"),
            Some(ChangedConfig::App)
        );
        assert!(app.songs.roots[1].recursive);
        assert_eq!(
            apply(&mut app, &mut profile, SettingsChoiceTarget::SongRootEnabled(9), "off"),
            None,
            "a removed folder is ignored"
        );
        assert_eq!(
            apply(&mut app, &mut profile, SettingsChoiceTarget::TableEnabled(0), "off"),
            Some(ChangedConfig::App)
        );
        assert!(!app.tables.sources[0].enabled);
        assert_eq!(
            apply(&mut app, &mut profile, SettingsChoiceTarget::TableEnabled(0), "maybe"),
            None
        );

        let extras = SettingsFolderExtras {
            table_names: vec![("https://t/".into(), "Table T".into())],
            ..Default::default()
        };
        let tables = table_folder_items(AppLocale::En, &app, &profile, &extras);
        assert_eq!(choices(&tables)[0].label, "Table T");
        assert_eq!(choices(&tables)[0].current, 0);
        assert!(matches!(
            tables.last(),
            Some(SelectItem::SettingsAction(row))
                if row.kind == SettingsActionKind::FetchEnabledTables
        ));
    }

    #[test]
    fn toggles_report_which_file_changed() {
        let (mut app, mut profile) = configs();
        let toggle = |toggle| SettingsChoiceTarget::Toggle(toggle);
        assert_eq!(
            apply_choice_to_config(
                &mut app,
                &mut profile,
                toggle(SettingsToggle::HttpEnabled),
                "on"
            ),
            Some(ChangedConfig::App)
        );
        assert!(app.downloads.http_enabled);
        assert_eq!(
            apply_choice_to_config(
                &mut app,
                &mut profile,
                toggle(SettingsToggle::IrPrefetchRival),
                "off"
            ),
            Some(ChangedConfig::Profile)
        );
        assert!(!profile.ir.prefetch_rival_ranking_on_score_submit);
        assert_eq!(
            apply_choice_to_config(
                &mut app,
                &mut profile,
                toggle(SettingsToggle::IrPrefetchRival),
                "off"
            ),
            None
        );
    }

    #[test]
    fn system_and_ir_rows_use_the_menu_values() {
        let (mut app, mut profile) = configs();
        assert_eq!(
            apply_choice_to_config(&mut app, &mut profile, SettingsChoiceTarget::LogLevel, "warn"),
            Some(ChangedConfig::App)
        );
        assert_eq!(app.logging.level, LogLevel::Warn);
        assert_eq!(
            apply_choice_to_config(&mut app, &mut profile, SettingsChoiceTarget::LogLevel, "loud"),
            None
        );
        let system = system_folder_items(AppLocale::En, &app, &profile);
        assert_eq!(choices(&system)[0].value_text(), "warn");

        // Only the BMS-IR slot has a send policy to edit.
        profile.ir.providers.clear();
        let extras = SettingsFolderExtras::EMPTY;
        assert_eq!(ir_folder_items(AppLocale::En, &app, &profile, &extras).len(), 2);
        profile.ir.providers.push(crate::config::profile_config::IrProviderConfig::bms_ir());
        let ir = ir_folder_items(AppLocale::En, &app, &profile, &extras);
        assert_eq!(ir.len(), 6, "send policy, id, token, login, then two prefetch toggles");
        assert_eq!(choices(&ir)[0].value_text(), "ALWAYS");
        assert_eq!(
            apply_choice_to_config(
                &mut app,
                &mut profile,
                SettingsChoiceTarget::IrSendPolicy,
                "complete_song"
            ),
            Some(ChangedConfig::Profile)
        );
        assert_eq!(profile.ir.providers[0].send_policy, IrSendPolicyConfig::CompleteSong);
    }

    #[test]
    fn text_rows_show_values_and_never_the_token() {
        let (app, mut profile) = configs();
        profile.ir.providers.push(crate::config::profile_config::IrProviderConfig::bms_ir());
        let mut extras = SettingsFolderExtras::EMPTY;
        let rows = |extras: &SettingsFolderExtras, profile: &ProfileConfig| {
            ir_folder_items(AppLocale::En, &app, profile, extras)
                .into_iter()
                .filter_map(|item| match item {
                    SelectItem::SettingsAction(row) => Some((row.kind, row.value)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            rows(&extras, &profile),
            vec![
                (SettingsActionKind::IrSetId, "-".to_string()),
                (SettingsActionKind::IrSetToken, "-".to_string()),
                (SettingsActionKind::IrLogin, "-".to_string()),
            ],
            "nothing typed yet"
        );
        extras.ir_login_id = "player".into();
        extras.ir_token_typed = true;
        let typed = rows(&extras, &profile);
        assert_eq!(typed[0].1, "player");
        assert_eq!(typed[1].1, "********", "only that a token is typed, never its value");

        profile.ir.providers[0].provider_key = "bms-ir".into();
        profile.ir.providers[0].account_id = "42".into();
        profile.ir.providers[0].account_display_name = "Taro".into();
        assert_eq!(rows(&extras, &profile)[2].1, "Taro", "the login row shows the account");
    }
}
