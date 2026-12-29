//! Library / IR / system folders of the settings folder. Every row is a
//! `SettingsChoice` or `SettingsAction`: nothing is written until the edit is
//! confirmed, and the write goes through the same config fields as the BMZ menu.
//! Rows that need typed text (adding a folder or table, login) stay in the BMZ menu.

use std::path::Path;

use crate::config::app_config::{AppConfig, LogLevel, ScreenshotFormat};
use crate::config::profile_config::{
    IrJudgeChoice, IrSendPolicyConfig, ProfileConfig, SelectJudgeChoice,
};
use crate::config::settings_registry::{
    SettingsAvailability, SettingsEntryId, ir_judge_choice_name, select_judge_choice_name,
};
use crate::i18n::{AppLocale, FluentArgs, Localizer};
use crate::screens::select_model::SelectItem;
use crate::screens::settings_model::{
    IrRegisterExtras, SettingsActionKind, SettingsActionRow, SettingsChoice, SettingsChoiceRow,
    SettingsChoiceTarget, SettingsFolderExtras,
};

/// An ON / OFF setting. The key of the confirmed choice is `"on"` or `"off"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsToggle {
    ScanFollowSymlinks,
    ScanOnStartup,
    TablesFetchOnStartup,
    TablesHideMissing,
    IpfsEnabled,
    HttpEnabled,
    HttpKeepArchive,
    ScreenshotClipboard,
    ScreenshotSound,
    LogFile,
    SkipTitle,
    DailyResult,
    UpdatesEnabled,
    UpdatesOnStartup,
    DiscordEnabled,
    DiscordSongDetails,
    IrPrefetchGlobal,
    IrPrefetchRival,
    IrConnectHint,
    /// Shown only while the send check of the BMS-IR slot is OFF.
    IrSendScores,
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
            Self::TablesHideMissing => "settings-tables-hide-missing",
            Self::IpfsEnabled => "settings-downloads-ipfs-enable",
            Self::HttpEnabled => "settings-downloads-http-enable",
            Self::HttpKeepArchive => "settings-downloads-keep-archive",
            Self::ScreenshotClipboard => "settings-screenshot-copy-clipboard",
            Self::ScreenshotSound => "settings-screenshot-sound",
            Self::LogFile => "settings-logging-file",
            Self::SkipTitle => "settings-skip-title",
            Self::DailyResult => "profile-daily-result",
            Self::UpdatesEnabled => "settings-updates-notifications",
            Self::UpdatesOnStartup => "settings-updates-on-startup",
            Self::DiscordEnabled => "settings-discord-rich-presence",
            Self::DiscordSongDetails => "settings-discord-song-details",
            Self::IrPrefetchGlobal => "profile-ir-prefetch-global",
            Self::IrPrefetchRival => "profile-ir-prefetch-rival",
            Self::IrConnectHint => "profile-ir-connect-hint",
            Self::IrSendScores => "profile-ir-send-scores",
        }
    }

    fn help_key(self) -> &'static str {
        match self {
            Self::HttpKeepArchive => "settings-downloads-keep-archive-help",
            Self::TablesHideMissing => "settings-info-tables-hide-missing",
            Self::ScreenshotSound => "settings-info-screenshot-sound",
            Self::LogFile => "settings-logging-help",
            Self::SkipTitle => "settings-skip-title-help",
            Self::DailyResult => "profile-daily-result-help",
            Self::UpdatesEnabled => "settings-info-updates-notifications",
            Self::UpdatesOnStartup => "settings-info-updates-on-startup",
            Self::DiscordEnabled => "settings-discord-rich-presence-help",
            Self::DiscordSongDetails => "settings-info-discord-song-details",
            Self::IrConnectHint => "profile-ir-connect-hint-help",
            Self::IrSendScores => "profile-ir-send-scores-help",
            _ => "settings-folder-toggle-help",
        }
    }

    fn value(self, app: &AppConfig, profile: &ProfileConfig) -> bool {
        match self {
            Self::ScanFollowSymlinks => app.scan.follow_symlinks,
            Self::ScanOnStartup => app.scan.auto_rescan_on_startup,
            Self::TablesFetchOnStartup => app.tables.auto_fetch_on_startup,
            Self::TablesHideMissing => app.tables.hide_missing_charts,
            Self::IpfsEnabled => app.downloads.ipfs_enabled,
            Self::HttpEnabled => app.downloads.http_enabled,
            Self::HttpKeepArchive => app.downloads.http_keep_archive,
            Self::ScreenshotClipboard => app.screenshot.copy_to_clipboard,
            Self::ScreenshotSound => app.screenshot.sound,
            Self::LogFile => app.logging.file_logging,
            Self::SkipTitle => app.skip_title,
            Self::DailyResult => profile.daily_result.show,
            Self::UpdatesEnabled => app.updates.enabled,
            Self::UpdatesOnStartup => app.updates.check_on_startup,
            Self::DiscordEnabled => app.discord.enabled,
            Self::DiscordSongDetails => app.discord.show_song_details,
            Self::IrPrefetchGlobal => profile.ir.prefetch_global_ranking_on_score_submit,
            Self::IrPrefetchRival => profile.ir.prefetch_rival_ranking_on_score_submit,
            Self::IrConnectHint => profile.ui.ir_connect_hint,
            Self::IrSendScores => profile
                .ir
                .providers
                .iter()
                .any(|p| crate::ir::bms_ir::is_bms_ir_config(p) && p.enabled),
        }
    }

    fn set(self, app: &mut AppConfig, profile: &mut ProfileConfig, value: bool) -> ChangedConfig {
        match self {
            Self::ScanFollowSymlinks => app.scan.follow_symlinks = value,
            Self::ScanOnStartup => app.scan.auto_rescan_on_startup = value,
            Self::TablesFetchOnStartup => app.tables.auto_fetch_on_startup = value,
            Self::TablesHideMissing => app.tables.hide_missing_charts = value,
            Self::IpfsEnabled => app.downloads.ipfs_enabled = value,
            Self::HttpEnabled => app.downloads.http_enabled = value,
            Self::HttpKeepArchive => app.downloads.http_keep_archive = value,
            Self::ScreenshotClipboard => app.screenshot.copy_to_clipboard = value,
            Self::ScreenshotSound => app.screenshot.sound = value,
            Self::LogFile => app.logging.file_logging = value,
            Self::SkipTitle => app.skip_title = value,
            Self::DailyResult => profile.daily_result.show = value,
            Self::UpdatesEnabled => app.updates.enabled = value,
            Self::UpdatesOnStartup => app.updates.check_on_startup = value,
            Self::DiscordEnabled => app.discord.enabled = value,
            Self::DiscordSongDetails => app.discord.show_song_details = value,
            Self::IrPrefetchGlobal => profile.ir.prefetch_global_ranking_on_score_submit = value,
            Self::IrPrefetchRival => profile.ir.prefetch_rival_ranking_on_score_submit = value,
            Self::IrConnectHint => profile.ui.ir_connect_hint = value,
            Self::IrSendScores => {
                if let Some(provider) = bms_ir_provider_mut(profile) {
                    provider.enabled = value;
                }
            }
        }
        match self {
            Self::IrPrefetchGlobal
            | Self::IrPrefetchRival
            | Self::IrConnectHint
            | Self::IrSendScores
            | Self::DailyResult => ChangedConfig::Profile,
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

const SEND_POLICIES: [(IrSendPolicyConfig, &str); 3] = [
    (IrSendPolicyConfig::UpdateScore, "update_score"),
    (IrSendPolicyConfig::Always, "always"),
    (IrSendPolicyConfig::CompleteSong, "complete_song"),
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
        SettingsChoiceTarget::ScreenshotSoundVolume => {
            let volume: u32 = key.parse().ok().filter(|volume| *volume <= 100)?;
            (app.screenshot.sound_volume != volume)
                .then(|| app.screenshot.sound_volume = volume)?;
            Some(ChangedConfig::App)
        }
        SettingsChoiceTarget::ScreenshotFormat => {
            let format = *ScreenshotFormat::ALL.iter().find(|format| format.label() == key)?;
            (app.screenshot.format != format).then(|| app.screenshot.format = format)?;
            Some(ChangedConfig::App)
        }
        SettingsChoiceTarget::LogLevel => {
            let level = LOG_LEVELS.iter().find(|(_, name)| *name == key)?.0;
            (app.logging.level != level).then(|| app.logging.level = level)?;
            Some(ChangedConfig::App)
        }
        SettingsChoiceTarget::Judge => {
            let mode = BUILTIN_JUDGES.iter().find(|(name, _)| *name == key)?.1;
            (profile.play.rule_mode != mode).then(|| profile.play.rule_mode = mode)?;
            Some(ChangedConfig::Profile)
        }
        SettingsChoiceTarget::IrJudge => {
            let index = IR_JUDGE_KEYS.iter().position(|&name| name == key)?;
            let choice = IrJudgeChoice::ALL[index];
            (profile.play.ir_judge != choice).then(|| profile.play.ir_judge = choice)?;
            Some(ChangedConfig::Profile)
        }
        SettingsChoiceTarget::SelectJudge => {
            let index = SELECT_JUDGE_KEYS.iter().position(|&name| name == key)?;
            let choice = SelectJudgeChoice::ALL[index];
            (profile.play.select_judge != choice).then(|| profile.play.select_judge = choice)?;
            Some(ChangedConfig::Profile)
        }
        SettingsChoiceTarget::IrSendPolicy => {
            let policy = SEND_POLICIES.iter().find(|(_, name)| *name == key)?.0;
            let provider = bms_ir_provider_mut(profile)?;
            (provider.send_policy != policy).then(|| provider.send_policy = policy)?;
            Some(ChangedConfig::Profile)
        }
        _ => None,
    }
}

/// Play フォルダの「IR に送る判定」。
pub fn ir_judge_choice_row(text: Localizer, profile: &ProfileConfig) -> SelectItem {
    let choices = IrJudgeChoice::ALL
        .into_iter()
        .zip(IR_JUDGE_KEYS)
        .map(|(choice, key)| SettingsChoice::new(key, ir_judge_choice_name(text, choice)))
        .collect();
    let current = IrJudgeChoice::ALL.iter().position(|&c| c == profile.play.ir_judge);
    judge_row(
        SettingsChoiceTarget::IrJudge,
        SettingsEntryId::IrJudge,
        text,
        profile,
        choices,
        current.unwrap_or_default(),
    )
}

/// Play フォルダの「選曲画面でスコアとランプを表示する判定」。
pub fn select_judge_choice_row(text: Localizer, profile: &ProfileConfig) -> SelectItem {
    let choices = SelectJudgeChoice::ALL
        .into_iter()
        .zip(SELECT_JUDGE_KEYS)
        .map(|(choice, key)| SettingsChoice::new(key, select_judge_choice_name(text, choice)))
        .collect();
    let current = SelectJudgeChoice::ALL.iter().position(|&c| c == profile.play.select_judge);
    judge_row(
        SettingsChoiceTarget::SelectJudge,
        SettingsEntryId::SelectJudge,
        text,
        profile,
        choices,
        current.unwrap_or_default(),
    )
}

/// 項目の説明の後ろに、今の組み合わせで送らない・記録しない理由を足す。
fn judge_row(
    target: SettingsChoiceTarget,
    entry: SettingsEntryId,
    text: Localizer,
    profile: &ProfileConfig,
    choices: Vec<SettingsChoice>,
    current: usize,
) -> SelectItem {
    let (label, mut description) = match entry {
        SettingsEntryId::IrJudge => ("profile-play-ir-judge", String::new()),
        _ => ("profile-play-select-judge", String::new()),
    };
    description.push_str(&text.text(entry.description_key()));
    if let SettingsAvailability::AvailableWithNote { note_key } = entry.availability(profile) {
        description.push(' ');
        description.push_str(&text.text(note_key));
    }
    choice_row(target, text.text(label), description, choices, current)
}

const IR_JUDGE_KEYS: [&str; 4] = ["display", "beatoraja", "lr2oraja", "off"];
const SELECT_JUDGE_KEYS: [&str; 5] = ["display", "beatoraja", "lr2oraja", "nantoka-mania", "lr2"];

const BUILTIN_JUDGES: [(&str, bmz_gameplay::rule::RuleMode); 4] = [
    ("beatoraja", bmz_gameplay::rule::RuleMode::Beatoraja),
    ("lr2oraja", bmz_gameplay::rule::RuleMode::Lr2Oraja),
    ("nantoka-mania", bmz_gameplay::rule::RuleMode::NantokaMania),
    ("lr2", bmz_gameplay::rule::RuleMode::Lr2),
];

/// Play フォルダの「プレイ中に表示する判定」。内蔵 4 ルールを並べる。
/// 選択肢のキーは CLI の `--judge` の内蔵ルールと同じ
/// （`beatoraja` / `lr2oraja` / `nantoka-mania` / `lr2`）。
pub fn judge_choice_row(text: Localizer, profile: &ProfileConfig) -> SelectItem {
    let choices: Vec<SettingsChoice> = BUILTIN_JUDGES
        .iter()
        .map(|(key, mode)| SettingsChoice::new(*key, mode.display_name()))
        .collect();
    let current = BUILTIN_JUDGES
        .iter()
        .position(|(_, mode)| *mode == profile.play.rule_mode)
        .unwrap_or_default();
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
        SettingsActionKind::LibraryScanCancel => {
            ("settings-song-scan-cancel", "settings-song-scan-cancel-help")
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
    items.push(action_row(text, SettingsActionKind::LibraryScanCancel));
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
    items.push(toggle_row(text, SettingsToggle::TablesHideMissing, app, profile));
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
    // Same order as the three tabs of the BMZ menu: account, in game, sending.
    let provider =
        profile.ir.providers.iter().find(|provider| crate::ir::bms_ir::is_bms_ir_config(provider));
    if let Some(provider) = provider {
        // Login: the id and the password are typed with the on-screen keyboard.
        // The password is never shown, only whether one is typed.
        let signed_in = !provider.provider_key.is_empty() && !provider.account_id.is_empty();
        let account = profile.ir.bms_ir_account_name().unwrap_or_default();
        if signed_in && !extras.ir_login_rejected {
            let mut args = FluentArgs::new();
            args.set("display_name", account);
            items.push(text_row(
                text,
                SettingsActionKind::IrOpenSite,
                "profile-ir-open-site",
                "settings-ir-open-site-help",
                text.format("profile-ir-logged-in", &args),
            ));
        } else {
            items.push(text_row(
                text,
                SettingsActionKind::IrSetId,
                "profile-ir-login-id",
                "settings-ir-login-id-help",
                extras.ir_login_id.clone(),
            ));
            items.push(text_row(
                text,
                SettingsActionKind::IrSetPassword,
                "profile-ir-password",
                "settings-ir-password-help",
                if extras.ir_password_typed { "********".to_string() } else { String::new() },
            ));
            items.push(text_row(
                text,
                SettingsActionKind::IrLogin,
                "profile-ir-login",
                "settings-ir-login-help",
                if signed_in { text.text("profile-ir-login-again") } else { String::new() },
            ));
            if !signed_in {
                items.extend(ir_register_rows(text, &extras.ir_register));
            }
        }
    }
    items.push(toggle_row(text, SettingsToggle::IrConnectHint, app, profile));
    if let Some(provider) = provider {
        if !provider.enabled && !provider.provider_key.is_empty() {
            items.push(toggle_row(text, SettingsToggle::IrSendScores, app, profile));
        }
        let choices = SEND_POLICIES
            .iter()
            .map(|(policy, key)| SettingsChoice::new(*key, text.text(ir_send_policy_key(*policy))))
            .collect();
        let current = SEND_POLICIES.iter().position(|(policy, _)| *policy == provider.send_policy);
        items.push(choice_row(
            SettingsChoiceTarget::IrSendPolicy,
            text.text("profile-ir-send-policy"),
            text.text("settings-ir-send-policy-help"),
            choices,
            current.unwrap_or(0),
        ));
    }
    items.push(toggle_row(text, SettingsToggle::IrPrefetchGlobal, app, profile));
    items.push(toggle_row(text, SettingsToggle::IrPrefetchRival, app, profile));
    items
}

fn ir_send_policy_key(policy: IrSendPolicyConfig) -> &'static str {
    match policy {
        IrSendPolicyConfig::UpdateScore => "profile-ir-send-policy-update-score",
        IrSendPolicyConfig::Always => "profile-ir-send-policy-always",
        IrSendPolicyConfig::CompleteSong => "profile-ir-send-policy-complete-song",
    }
}

/// Rows to register a new BMS-IR account from the controller. Passwords are never shown.
fn ir_register_rows(text: Localizer, register: &IrRegisterExtras) -> Vec<SelectItem> {
    let masked = |typed: bool| if typed { "********".to_string() } else { String::new() };
    let on_off = |on: bool| if on { "ON" } else { "OFF" }.to_string();
    let terms_loaded = !register.terms_version.is_empty();
    vec![
        text_row(
            text,
            SettingsActionKind::IrRegName,
            "profile-ir-register-name",
            "settings-ir-register-name-help",
            register.name.clone(),
        ),
        text_row(
            text,
            SettingsActionKind::IrRegPassword,
            "profile-ir-register-password",
            "settings-ir-register-password-help",
            masked(register.password_typed),
        ),
        text_row(
            text,
            SettingsActionKind::IrRegConfirm,
            "profile-ir-register-confirm",
            "settings-ir-register-confirm-help",
            masked(register.confirm_typed),
        ),
        // The summary of the terms is the help text once loaded; pressing again opens the full text.
        SelectItem::SettingsAction(SettingsActionRow {
            kind: SettingsActionKind::IrRegTerms,
            label: text.text("profile-ir-register-terms"),
            description: if terms_loaded {
                format!(
                    "{}\n{}",
                    register.terms_summary,
                    text.text("settings-ir-register-terms-open-help")
                )
            } else {
                text.text("settings-ir-register-terms-load-help")
            },
            value: if terms_loaded { register.terms_version.clone() } else { "-".to_string() },
        }),
        text_row(
            text,
            SettingsActionKind::IrRegAgree,
            "profile-ir-register-agree",
            "settings-ir-register-agree-help",
            on_off(register.agreed),
        ),
        text_row(
            text,
            SettingsActionKind::IrRegSubmit,
            "profile-ir-register-submit",
            "settings-ir-register-submit-help",
            String::new(),
        ),
    ]
}

/// 撮影音の音量。0〜100 を 10 刻みで並べ、設定ファイルの値が刻みに無いときはその値も並べる。
fn screenshot_volume_row(text: Localizer, app: &AppConfig) -> SelectItem {
    let current_volume = app.screenshot.sound_volume.min(100);
    let mut volumes: Vec<u32> = (0..=10).map(|step| step * 10).collect();
    if !volumes.contains(&current_volume) {
        volumes.push(current_volume);
        volumes.sort_unstable();
    }
    let choices = volumes
        .iter()
        .map(|volume| SettingsChoice::new(volume.to_string(), volume.to_string()))
        .collect();
    let current = volumes.iter().position(|volume| *volume == current_volume).unwrap_or_default();
    choice_row(
        SettingsChoiceTarget::ScreenshotSoundVolume,
        text.text("settings-screenshot-sound-volume"),
        text.text("settings-info-screenshot-sound-volume"),
        choices,
        current,
    )
}

fn screenshot_format_row(text: Localizer, app: &AppConfig) -> SelectItem {
    let choices = ScreenshotFormat::ALL
        .iter()
        .map(|format| SettingsChoice::new(format.label(), format.label().to_string()))
        .collect();
    let current = ScreenshotFormat::ALL.iter().position(|format| *format == app.screenshot.format);
    choice_row(
        SettingsChoiceTarget::ScreenshotFormat,
        text.text("settings-screenshot-format"),
        text.text("settings-info-screenshot-format"),
        choices,
        current.unwrap_or_default(),
    )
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
        toggle_row(text, SettingsToggle::SkipTitle, app, profile),
        toggle_row(text, SettingsToggle::DailyResult, app, profile),
        toggle_row(text, SettingsToggle::UpdatesEnabled, app, profile),
        toggle_row(text, SettingsToggle::UpdatesOnStartup, app, profile),
    ]
}

/// The rows of the integrations tab: Discord and screenshots.
pub fn integration_folder_items(
    locale: AppLocale,
    app: &AppConfig,
    profile: &ProfileConfig,
) -> Vec<SelectItem> {
    let text = Localizer::new(locale);
    vec![
        toggle_row(text, SettingsToggle::DiscordEnabled, app, profile),
        toggle_row(text, SettingsToggle::DiscordSongDetails, app, profile),
        screenshot_format_row(text, app),
        toggle_row(text, SettingsToggle::ScreenshotClipboard, app, profile),
        toggle_row(text, SettingsToggle::ScreenshotSound, app, profile),
        screenshot_volume_row(text, app),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::app_config::{DifficultyTableSource, PathEntry};

    fn configs() -> (AppConfig, ProfileConfig) {
        (AppConfig::default(), ProfileConfig::new_default("default", "Default", 0))
    }

    #[test]
    fn screenshot_format_row_writes_the_app_config() {
        let (mut app, mut profile) = configs();
        assert_eq!(app.screenshot.format, ScreenshotFormat::Png);
        let target = SettingsChoiceTarget::ScreenshotFormat;

        assert_eq!(
            apply_choice_to_config(&mut app, &mut profile, target, "JPEG"),
            Some(ChangedConfig::App)
        );
        assert_eq!(app.screenshot.format, ScreenshotFormat::Jpeg);
        assert_eq!(apply_choice_to_config(&mut app, &mut profile, target, "JPEG"), None);
        assert_eq!(apply_choice_to_config(&mut app, &mut profile, target, "BMP"), None);
        assert_eq!(app.screenshot.format, ScreenshotFormat::Jpeg);
    }

    #[test]
    fn screenshot_sound_rows_write_the_app_config() {
        let (mut app, mut profile) = configs();
        assert!(!app.screenshot.sound);
        assert_eq!(
            apply_choice_to_config(
                &mut app,
                &mut profile,
                SettingsChoiceTarget::Toggle(SettingsToggle::ScreenshotSound),
                "on",
            ),
            Some(ChangedConfig::App)
        );
        assert!(app.screenshot.sound);
        assert_eq!(
            apply_choice_to_config(
                &mut app,
                &mut profile,
                SettingsChoiceTarget::ScreenshotSoundVolume,
                "80",
            ),
            Some(ChangedConfig::App)
        );
        assert_eq!(app.screenshot.sound_volume, 80);
        // 同じ値・範囲外・数字でない値は何も変えない。
        for key in ["80", "101", "loud"] {
            assert_eq!(
                apply_choice_to_config(
                    &mut app,
                    &mut profile,
                    SettingsChoiceTarget::ScreenshotSoundVolume,
                    key,
                ),
                None
            );
        }
        assert_eq!(app.screenshot.sound_volume, 80);
    }

    #[test]
    fn screenshot_volume_row_keeps_an_unlisted_saved_value() {
        let (mut app, _) = configs();
        app.screenshot.sound_volume = 55;
        let SelectItem::SettingsChoice(row) =
            screenshot_volume_row(Localizer::new(AppLocale::En), &app)
        else {
            panic!("expected a choice row");
        };
        assert_eq!(row.choices[row.current].key, "55");
        assert_eq!(row.choices.len(), 12);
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

    fn judge_row(profile: &ProfileConfig) -> SettingsChoiceRow {
        match judge_choice_row(Localizer::new(AppLocale::En), profile) {
            SelectItem::SettingsChoice(row) => row,
            other => panic!("expected a choice row: {other:?}"),
        }
    }

    #[test]
    fn judge_row_lists_only_builtin_rules() {
        let (_, mut profile) = configs();
        let row = judge_row(&profile);
        assert_eq!(row.target, SettingsChoiceTarget::Judge);
        let keys: Vec<&str> = row.choices.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(
            keys,
            ["beatoraja", "lr2oraja", "nantoka-mania", "lr2"],
            "judge plugins are not offered"
        );
        assert_eq!(row.value_text(), "beatoraja");

        profile.play.rule_mode = bmz_gameplay::rule::RuleMode::NantokaMania;
        let row = judge_row(&profile);
        assert_eq!(row.value_text(), "ナントカマニア");
        assert_eq!(row.current, 2);
    }

    #[test]
    fn judge_row_writes_the_builtin_rule_only() {
        let (mut app, mut profile) = configs();
        profile.play.additional_rules = vec![bmz_gameplay::rule::RuleMode::Dx.into()];
        let mut apply =
            |key| apply_choice_to_config(&mut app, &mut profile, SettingsChoiceTarget::Judge, key);
        // プラグインはここでは選べない。同じ値・不正な値は何も変えない。
        assert_eq!(apply("plugin:osu"), None);
        assert_eq!(apply("nonsense"), None);
        assert_eq!(apply("beatoraja"), None);
        assert_eq!(apply("lr2oraja"), Some(ChangedConfig::Profile));
        assert_eq!(profile.play.rule_mode, bmz_gameplay::rule::RuleMode::Lr2Oraja);
        assert_eq!(profile.play.active_judge_plugin, None);
    }

    #[test]
    fn judge_rows_follow_the_display_judge_and_offer_no_plugin() {
        use bmz_gameplay::rule::RuleMode;
        let (mut app, mut profile) = configs();
        let text = Localizer::new(AppLocale::En);
        let row = |item| match item {
            SelectItem::SettingsChoice(row) => row,
            _ => panic!("choice row"),
        };
        profile.play.rule_mode = RuleMode::NantokaMania;
        let ir = row(ir_judge_choice_row(text, &profile));
        let keys: Vec<&str> = ir.choices.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys, ["display", "beatoraja", "lr2oraja", "off"]);
        assert!(ir.description.contains(&text.text("settings-entry-note-ir-judge-not-eligible")));
        let select = row(select_judge_choice_row(text, &profile));
        assert_eq!(select.choices.len(), 5);
        assert!(select.choices.iter().all(|c| !c.key.contains("plugin")));

        let mut apply = |target, key| apply_choice_to_config(&mut app, &mut profile, target, key);
        assert_eq!(apply(SettingsChoiceTarget::IrJudge, "display"), None);
        assert_eq!(apply(SettingsChoiceTarget::IrJudge, "plugin:osu"), None);
        assert_eq!(apply(SettingsChoiceTarget::IrJudge, "off"), Some(ChangedConfig::Profile));
        assert_eq!(apply(SettingsChoiceTarget::SelectJudge, "lr2"), Some(ChangedConfig::Profile));
        assert_eq!(profile.play.ir_judge, IrJudgeChoice::Off);
        assert_eq!(profile.play.select_judge, SelectJudgeChoice::Lr2);
        assert_eq!(profile.play.rule_mode, RuleMode::NantokaMania);
        let select = row(select_judge_choice_row(text, &profile));
        assert!(select.description.contains(&text.text("settings-entry-note-judge-lr2-mix")));
    }

    #[test]
    fn song_root_and_table_rows_write_the_menu_fields() {
        let (mut app, mut profile) = configs();
        app.songs.roots = vec![
            PathEntry {
                path: "/songs/a".into(),
                enabled: true,
                recursive: true,
                disable_ir: false,
            },
            PathEntry {
                path: "/songs/b".into(),
                enabled: true,
                recursive: false,
                disable_ir: false,
            },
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
    fn update_and_discord_toggles_write_the_menu_fields() {
        let (mut app, mut profile) = configs();
        let target = |toggle| SettingsChoiceTarget::Toggle(toggle);
        for toggle in [
            SettingsToggle::UpdatesEnabled,
            SettingsToggle::UpdatesOnStartup,
            SettingsToggle::DiscordEnabled,
            SettingsToggle::DiscordSongDetails,
        ] {
            let flipped = if toggle.value(&app, &profile) { "off" } else { "on" };
            assert_eq!(
                apply_choice_to_config(&mut app, &mut profile, target(toggle), flipped),
                Some(ChangedConfig::App),
                "{toggle:?}"
            );
            assert_eq!(toggle.value(&app, &profile), flipped == "on", "{toggle:?}");
        }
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
        assert_eq!(ir_folder_items(AppLocale::En, &app, &profile, &extras).len(), 3);
        profile.ir.providers.push(crate::config::profile_config::IrProviderConfig::bms_ir());
        let ir = ir_folder_items(AppLocale::En, &app, &profile, &extras);
        assert_eq!(
            ir.len(),
            13,
            "id, token, login, six register rows, the hint, send policy, two prefetch toggles"
        );
        assert_eq!(
            choices(&ir).iter().map(|row| row.value_text()).find(|value| value == "Every play"),
            Some("Every play".into())
        );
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
    fn text_rows_show_values_and_never_the_password() {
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
                (SettingsActionKind::IrSetPassword, "-".to_string()),
                (SettingsActionKind::IrLogin, "-".to_string()),
                (SettingsActionKind::IrRegName, "-".to_string()),
                (SettingsActionKind::IrRegPassword, "-".to_string()),
                (SettingsActionKind::IrRegConfirm, "-".to_string()),
                (SettingsActionKind::IrRegTerms, "-".to_string()),
                (SettingsActionKind::IrRegAgree, "OFF".to_string()),
                (SettingsActionKind::IrRegSubmit, "-".to_string()),
            ],
            "nothing typed yet"
        );
        extras.ir_login_id = "player".into();
        extras.ir_password_typed = true;
        let typed = rows(&extras, &profile);
        assert_eq!(typed[0].1, "player");
        assert_eq!(typed[1].1, "********", "only that a password is typed, never its value");

        profile.ir.providers[0].provider_key = "bms-ir".into();
        profile.ir.providers[0].account_id = "42".into();
        profile.ir.providers[0].account_display_name = "Taro".into();
        let logged_in = rows(&extras, &profile);
        assert_eq!(logged_in.len(), 1, "no login or register rows once logged in");
        assert_eq!(logged_in[0].0, SettingsActionKind::IrOpenSite);
        assert!(logged_in[0].1.contains("Taro"), "{}", logged_in[0].1);

        extras.ir_login_rejected = true;
        let rejected = rows(&extras, &profile);
        assert_eq!(
            rejected.iter().map(|row| row.0).collect::<Vec<_>>(),
            [
                SettingsActionKind::IrSetId,
                SettingsActionKind::IrSetPassword,
                SettingsActionKind::IrLogin
            ]
        );
        assert_eq!(rejected[2].1, "Please log in again.");
    }

    #[test]
    fn send_toggle_appears_only_while_sending_is_off() {
        let (mut app, mut profile) = configs();
        profile.ir.providers = vec![crate::config::profile_config::IrProviderConfig::bms_ir()];
        let extras = SettingsFolderExtras::EMPTY;
        let target = SettingsChoiceTarget::Toggle(SettingsToggle::IrSendScores);
        let shown = |app: &AppConfig, profile: &ProfileConfig| {
            choices(&ir_folder_items(AppLocale::En, app, profile, &extras))
                .iter()
                .any(|row| row.target == target)
        };
        assert!(!shown(&app, &profile), "never logged in");
        profile.ir.providers[0].provider_key = "bms-ir".into();
        profile.ir.providers[0].account_id = "42".into();
        assert!(shown(&app, &profile));
        assert_eq!(
            apply_choice_to_config(&mut app, &mut profile, target, "on"),
            Some(ChangedConfig::Profile)
        );
        assert!(profile.ir.providers[0].enabled);
        assert!(!shown(&app, &profile));
    }

    #[test]
    fn register_rows_hide_passwords_and_vanish_once_logged_in() {
        let (app, mut profile) = configs();
        profile.ir.providers.push(crate::config::profile_config::IrProviderConfig::bms_ir());
        let mut extras = SettingsFolderExtras::EMPTY;
        extras.ir_register = IrRegisterExtras {
            name: "Taro".into(),
            password_typed: true,
            confirm_typed: true,
            terms_version: "2026-12".into(),
            terms_summary: "the summary".into(),
            agreed: true,
            busy: false,
        };
        let rows: Vec<_> = ir_folder_items(AppLocale::En, &app, &profile, &extras)
            .into_iter()
            .filter_map(|item| match item {
                SelectItem::SettingsAction(row) => Some(row),
                _ => None,
            })
            .collect();
        let value = |kind| rows.iter().find(|row| row.kind == kind).unwrap();
        assert_eq!(value(SettingsActionKind::IrRegName).value, "Taro");
        assert_eq!(value(SettingsActionKind::IrRegPassword).value, "********");
        assert_eq!(value(SettingsActionKind::IrRegConfirm).value, "********");
        assert_eq!(value(SettingsActionKind::IrRegTerms).value, "2026-12");
        assert!(value(SettingsActionKind::IrRegTerms).description.contains("the summary"));
        assert_eq!(value(SettingsActionKind::IrRegAgree).value, "ON");
        assert!(SettingsActionKind::IrRegName.is_text_input());
        assert!(SettingsActionKind::IrRegPassword.is_text_input());
        assert!(!SettingsActionKind::IrRegSubmit.is_text_input());

        profile.ir.providers[0].provider_key = "bms-ir".into();
        profile.ir.providers[0].account_id = "42".into();
        let signed_in = ir_folder_items(AppLocale::En, &app, &profile, &extras);
        assert!(signed_in.iter().all(|item| !matches!(
            item,
            SelectItem::SettingsAction(row) if row.kind == SettingsActionKind::IrRegName
        )));
    }
}
