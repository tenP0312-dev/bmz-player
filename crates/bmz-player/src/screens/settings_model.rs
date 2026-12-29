use bmz_core::lane::KeyMode;
use bmz_render::scene::SelectRowKind;

use crate::config::app_config::{AppConfig, AudioBackend, AudioBufferSizeMode};
use crate::config::app_settings_registry::{AppSettingsEntryId, format_app_settings_value};
use crate::config::key_config::{
    COMMON_KEY_BINDING_SLOTS, KEY_BINDING_SLOTS, KEY_CONFIG_MODES, KeyBindingGroup,
    KeyBindingTarget, binding_row_label, binding_slots_for_group, common_select_binding_targets,
    format_play_binding, key_binding_targets_for_group, key_mode_binding_targets,
    key_mode_settings_path,
};
use crate::config::profile_config::ProfileConfig;
use crate::config::settings_catalog::{
    ASSIST_GROUP_LABEL_KEY, CatalogId, SettingsHeading, SettingsScope, SettingsTab, entries_under,
};
use crate::config::settings_registry::{
    SettingsAvailability, SettingsEntryId, format_settings_value,
};
use crate::i18n::{AppLocale, Localizer};
use crate::screens::select_model::SelectItem;
use crate::screens::settings_library as library;
pub use crate::screens::settings_library::SettingsToggle;
use crate::ui::{Lr2SkinItemChoices, Lr2SkinTarget};

pub const CONFIG_ROOT_PATH: &str = "bmz-settings:";
const CONFIG_TAB_PREFIX: &str = "bmz-settings:tab:";
const CONFIG_HEADING_PREFIX: &str = "bmz-settings:heading:";
const CONFIG_ASSIST_PATH: &str = "bmz-settings:assist";
const CONFIG_PROFILE_PATH: &str = "bmz-settings:profile";
const CONFIG_SKIN_PATH: &str = "bmz-settings:skin";
const CONFIG_SKIN_PREFIX: &str = "bmz-settings:skin:";
const CONFIG_LIBRARY_SONGS_PATH: &str = "bmz-settings:library:songs";
const CONFIG_LIBRARY_TABLES_PATH: &str = "bmz-settings:library:tables";
const CONFIG_LIBRARY_DOWNLOADS_PATH: &str = "bmz-settings:library:downloads";
pub const CONFIG_IR_PATH: &str = "bmz-settings:ir";
pub const CONFIG_KEYS_PATH: &str = "bmz-settings:keys";
const CONFIG_KEYS_COMMON_SELECT_PATH: &str = "bmz-settings:keys:common";
const CONFIG_KEYS_PLAY_PATH: &str = "bmz-settings:keys:play";
const CONFIG_KEYS_RESULT_PATH: &str = "bmz-settings:keys:result";

/// A settings folder. The tree follows the settings catalog: tab → heading → items, the
/// same order and names as the BMZ menu. Folders that hold lists (songs, tables, IR,
/// profiles, skins, key bindings) hang under the tab or root they belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPath<'a> {
    Root,
    Tab(SettingsTab),
    Heading(SettingsHeading),
    /// 「プレイオプション」の中の「アシスト」。
    Assist,
    Profile,
    Skin,
    SkinSlot(Lr2SkinTarget),
    LibrarySongs,
    LibraryTables,
    LibraryDownloads,
    Ir,
    KeysRoot,
    KeysCommonSelect,
    KeysPlay,
    KeysResult,
    KeysMode(KeyMode),
    Unknown(&'a str),
}

pub fn tab_path(tab: SettingsTab) -> String {
    format!("{CONFIG_TAB_PREFIX}{}", tab.key())
}

pub fn heading_path(heading: SettingsHeading) -> String {
    format!("{CONFIG_HEADING_PREFIX}{}", heading.key())
}

pub fn parse_settings_path(path: &str) -> Option<SettingsPath<'_>> {
    let rest = path.strip_prefix(CONFIG_ROOT_PATH)?;
    match rest {
        "" => Some(SettingsPath::Root),
        "profile" => Some(SettingsPath::Profile),
        "assist" => Some(SettingsPath::Assist),
        "skin" => Some(SettingsPath::Skin),
        _ if let Some(key) = rest.strip_prefix("tab:") => {
            Some(SettingsTab::from_key(key).map_or(SettingsPath::Unknown(rest), SettingsPath::Tab))
        }
        _ if let Some(key) = rest.strip_prefix("heading:") => Some(
            SettingsHeading::from_key(key)
                .map_or(SettingsPath::Unknown(rest), SettingsPath::Heading),
        ),
        _ if let Some(key) = rest.strip_prefix("skin:") => Some(
            Lr2SkinTarget::from_key(key)
                .map_or(SettingsPath::Unknown(rest), SettingsPath::SkinSlot),
        ),
        "library:songs" => Some(SettingsPath::LibrarySongs),
        "library:tables" => Some(SettingsPath::LibraryTables),
        "library:downloads" => Some(SettingsPath::LibraryDownloads),
        "ir" => Some(SettingsPath::Ir),
        "keys" => Some(SettingsPath::KeysRoot),
        "keys:common" | "keys:select" => Some(SettingsPath::KeysCommonSelect),
        "keys:play" => Some(SettingsPath::KeysPlay),
        "keys:result" => Some(SettingsPath::KeysResult),
        _ if let Some(mode_key) = rest.strip_prefix("keys:") => {
            KeyMode::from_play_map_key(mode_key).map(SettingsPath::KeysMode)
        }
        other => Some(SettingsPath::Unknown(other)),
    }
}

pub fn in_settings_stack(stack: &[String]) -> bool {
    stack.last().is_some_and(|path| path.starts_with(CONFIG_ROOT_PATH))
}

pub fn settings_breadcrumb(path: &str) -> String {
    settings_breadcrumb_for_locale(path, AppLocale::DEFAULT)
}

/// The folder names from just under the root down to `path`.
fn settings_path_names(path: &str, locale: AppLocale) -> Vec<String> {
    let text = Localizer::new(locale);
    let tab = |tab: SettingsTab| text.text(tab.label_key());
    match parse_settings_path(path) {
        Some(SettingsPath::Root | SettingsPath::Unknown(_)) | None => Vec::new(),
        Some(SettingsPath::Tab(t)) => vec![tab(t)],
        Some(SettingsPath::Heading(heading)) => {
            vec![tab(heading.tab()), text.text(heading.label_key())]
        }
        Some(SettingsPath::Assist) => {
            let heading = SettingsHeading::PlayOptions;
            vec![
                tab(heading.tab()),
                text.text(heading.label_key()),
                text.text(ASSIST_GROUP_LABEL_KEY),
            ]
        }
        Some(SettingsPath::Profile) => {
            vec![tab(SettingsTab::System), text.text("settings-category-profile")]
        }
        Some(SettingsPath::Skin) => vec![text.text("settings-category-skin")],
        Some(SettingsPath::SkinSlot(target)) => {
            vec![text.text("settings-category-skin"), target.scene_label(text).to_string()]
        }
        Some(SettingsPath::LibrarySongs) => {
            vec![tab(SettingsTab::Songs), text.text("settings-song-folders")]
        }
        Some(SettingsPath::LibraryTables) => {
            vec![tab(SettingsTab::Songs), text.text("settings-tables-title")]
        }
        Some(SettingsPath::LibraryDownloads) => {
            vec![tab(SettingsTab::Songs), text.text("settings-downloads-title")]
        }
        Some(SettingsPath::Ir) => {
            vec![tab(SettingsTab::Ir), text.text("profile-ir-title")]
        }
        Some(SettingsPath::KeysRoot) => vec![text.text("settings-category-keys")],
        Some(SettingsPath::KeysCommonSelect) => {
            vec![text.text("settings-category-keys"), text.text("profile-key-config-common-select")]
        }
        Some(SettingsPath::KeysPlay) => {
            vec![text.text("settings-category-keys"), text.text("settings-nav-play")]
        }
        Some(SettingsPath::KeysResult) => {
            vec![text.text("settings-category-keys"), text.text("settings-nav-result")]
        }
        Some(SettingsPath::KeysMode(key_mode)) => {
            vec![text.text("settings-category-keys"), key_mode.as_str().to_string()]
        }
    }
}

pub fn settings_breadcrumb_for_locale(path: &str, locale: AppLocale) -> String {
    let mut names = vec![Localizer::new(locale).text("settings-category-root")];
    names.extend(settings_path_names(path, locale));
    names.join(" > ")
}

/// The settings folder's own name, as its bar shows it in the parent list.
pub fn settings_folder_name_for_locale(path: &str, locale: AppLocale) -> String {
    let name = settings_path_names(path, locale)
        .pop()
        .unwrap_or_else(|| Localizer::new(locale).text("settings-category-root"));
    // 一覧の棒の名前と同じく、保存先の印を付ける（パンくずには付けない）。
    match folder_scope(path) {
        Some(scope) => with_scope(Localizer::new(locale), name, scope),
        None => name,
    }
}

/// The saved-to mark of a heading-like folder. Tabs, key config and skin folders have none.
fn folder_scope(path: &str) -> Option<SettingsScope> {
    match parse_settings_path(path)? {
        SettingsPath::Heading(heading) => Some(heading.scope()),
        SettingsPath::Assist => Some(SettingsHeading::PlayOptions.scope()),
        SettingsPath::LibrarySongs
        | SettingsPath::LibraryTables
        | SettingsPath::LibraryDownloads
        | SettingsPath::Profile => Some(SettingsScope::App),
        SettingsPath::Ir => Some(SettingsScope::Profile),
        _ => None,
    }
}

fn with_scope(text: Localizer, name: String, scope: SettingsScope) -> String {
    format!("{name} ({})", text.text(scope.label_key()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigSelectRow {
    pub entry_id: SettingsEntryId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppConfigSelectRow {
    pub entry_id: AppSettingsEntryId,
}

impl AppConfigSelectRow {
    pub fn label(self) -> &'static str {
        self.entry_id.label()
    }

    pub fn value_text(self, config: &AppConfig, locale: AppLocale) -> String {
        format_app_settings_value(config, self.entry_id, locale)
    }

    pub fn description_text(self, profile: &ProfileConfig) -> String {
        Localizer::new(profile.ui.locale()).text(self.entry_id.description_key())
    }
}

impl ConfigSelectRow {
    pub fn label(self) -> &'static str {
        self.entry_id.label()
    }

    pub fn value_text(self, profile: &ProfileConfig) -> String {
        format_settings_value(profile, self.entry_id)
    }

    pub fn availability(self, profile: &ProfileConfig) -> SettingsAvailability {
        self.entry_id.availability(profile)
    }

    pub fn description_text(self, profile: &ProfileConfig) -> String {
        let text = Localizer::new(profile.ui.locale());
        // 1行の説明欄では適用範囲の補足や操作できない理由を優先する。
        text.text(
            self.availability(profile)
                .message_key()
                .unwrap_or_else(|| self.entry_id.description_key()),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyBindingSelectRow {
    pub key_mode: KeyMode,
    pub target: KeyBindingTarget,
}

impl KeyBindingSelectRow {
    pub fn label(self) -> String {
        binding_row_label(self.key_mode, self.target)
    }

    pub fn value_text(self, profile: &ProfileConfig) -> String {
        format_play_binding(profile, self.key_mode, self.target)
    }

    pub fn description_text(self, profile: &ProfileConfig) -> String {
        Localizer::new(profile.ui.locale()).text("settings-key-binding-description")
    }
}

/// One value of a [`SettingsChoiceRow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsChoice {
    /// The stored value (device id, ...). Empty means "default" where the setting has one.
    pub key: String,
    pub label: String,
}

impl SettingsChoice {
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self { key: key.into(), label: label.into() }
    }
}

/// What a [`SettingsChoiceRow`] changes. The values are listed when the folder
/// is built; the app applies the confirmed one through the same path as the BMZ menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsChoiceTarget {
    /// 0 = 1P, 1 = 2P.
    GamepadSlot(usize),
    /// The profile to switch to.
    Profile,
    /// The skin of one skin type.
    Skin(Lr2SkinTarget),
    /// One customize row (option or file selection) of a skin type's current skin.
    /// The index is the row's position in the skin's customize list.
    SkinItem(Lr2SkinTarget, usize),
    /// An ON / OFF setting of the library, IR or system folder.
    Toggle(SettingsToggle),
    /// The song folder / difficulty table at this index of the config list.
    /// The index is the row's position when the folder was built.
    SongRootEnabled(usize),
    SongRootRecursive(usize),
    TableEnabled(usize),
    LogLevel,
    ScreenshotSoundVolume,
    ScreenshotFormat,
    IrSendPolicy,
    /// プレイ中に表示する判定（内蔵ルール）。
    Judge,
    /// IR に送る判定。
    IrJudge,
    /// 選曲画面でスコアとランプを表示する判定。
    SelectJudge,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsChoiceRow {
    pub target: SettingsChoiceTarget,
    pub label: String,
    pub description: String,
    pub choices: Vec<SettingsChoice>,
    pub current: usize,
}

impl SettingsChoiceRow {
    pub fn value_text(&self) -> String {
        self.choices
            .get(self.current)
            .map_or_else(|| "-".to_string(), |choice| choice.label.clone())
    }

    /// Moves to the next / previous value, wrapping around.
    pub fn step(&mut self, direction: i32) -> bool {
        let len = self.choices.len();
        if len < 2 || direction == 0 {
            return false;
        }
        let next = (self.current as i64 + i64::from(direction.signum())).rem_euclid(len as i64);
        self.current = next as usize;
        true
    }
}

/// A row that runs an operation when confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsActionKind {
    GamepadAutoAssign,
    GamepadSwap,
    GamepadClearAssignment,
    /// Rescan the library (changed charts only).
    LibraryRescan,
    /// Re-parse every chart.
    LibraryReparseAll,
    /// Stop the running song scan. Does nothing while no scan runs.
    LibraryScanCancel,
    /// Fetch every enabled difficulty table.
    FetchEnabledTables,
    /// Open the BMZ menu's data migration page.
    OpenDataMigration,
    /// Text rows: confirming opens the on-screen keyboard (`TextInputRequest`).
    ProfileCreate,
    ProfileRename,
    SongRootAdd,
    TableAdd,
    /// BMS-IR login id and password (kept in memory until the login runs).
    IrSetId,
    IrSetPassword,
    /// Log in to BMS-IR with the id and password typed above.
    IrLogin,
    /// Shown instead of the login rows while logged in: opens the BMS-IR site.
    IrOpenSite,
    /// Register a new BMS-IR account (name and password are typed with the keyboard).
    IrRegName,
    IrRegPassword,
    IrRegConfirm,
    /// Load the terms (first press), then open the full text (later presses).
    IrRegTerms,
    /// Agree to the loaded terms (toggle).
    IrRegAgree,
    /// Send the registration and log in.
    IrRegSubmit,
}

impl SettingsActionKind {
    /// True when confirming the row opens the on-screen keyboard.
    pub fn is_text_input(self) -> bool {
        matches!(
            self,
            Self::ProfileCreate
                | Self::ProfileRename
                | Self::SongRootAdd
                | Self::TableAdd
                | Self::IrSetId
                | Self::IrSetPassword
                | Self::IrRegName
                | Self::IrRegPassword
                | Self::IrRegConfirm
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsActionRow {
    pub kind: SettingsActionKind,
    pub label: String,
    pub description: String,
    /// Shown as the row's value (text rows). Empty for plain operations.
    pub value: String,
}

/// Data the settings folder needs besides the two configs. The app collects it
/// on the window thread before the list is built.
#[derive(Debug, Clone, Default)]
pub struct SettingsFolderExtras {
    /// Connected controllers as `(stable id, label)`.
    pub gamepads: Vec<(String, String)>,
    /// Existing profiles as `(id, label)`.
    pub profiles: Vec<(String, String)>,
    /// The skin type folder being shown.
    pub skin: Option<SkinFolderExtras>,
    /// Fetched difficulty tables as `(source url, name)`.
    pub table_names: Vec<(String, String)>,
    /// The BMS-IR id typed in the IR folder (not yet logged in), and whether a password is typed.
    pub ir_login_id: String,
    pub ir_password_typed: bool,
    /// BMS-IR refused the stored login (401): ask to log in again.
    pub ir_login_rejected: bool,
    /// The "register a new account" rows of the IR folder.
    pub ir_register: IrRegisterExtras,
}

/// What the BMS-IR "register" rows show. Passwords are never held here, only whether typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IrRegisterExtras {
    pub name: String,
    pub password_typed: bool,
    pub confirm_typed: bool,
    /// Empty until the terms are loaded.
    pub terms_version: String,
    pub terms_summary: String,
    pub agreed: bool,
    pub busy: bool,
}

impl IrRegisterExtras {
    pub const EMPTY: Self = Self {
        name: String::new(),
        password_typed: false,
        confirm_typed: false,
        terms_version: String::new(),
        terms_summary: String::new(),
        agreed: false,
        busy: false,
    };
}

/// What the folder of one skin type needs from the installed skins.
#[derive(Debug, Clone)]
pub struct SkinFolderExtras {
    pub target: Lr2SkinTarget,
    /// The default skin and the installed candidates as `(path, label)`.
    pub skins: Vec<(String, String)>,
    /// The customize rows of the skin now selected.
    pub items: Vec<Lr2SkinItemChoices>,
}

impl SettingsFolderExtras {
    pub const EMPTY: Self = Self {
        gamepads: Vec::new(),
        profiles: Vec::new(),
        skin: None,
        table_names: Vec::new(),
        ir_login_id: String::new(),
        ir_password_typed: false,
        ir_login_rejected: false,
        ir_register: IrRegisterExtras::EMPTY,
    };
}

pub fn settings_root_item() -> SelectItem {
    settings_root_item_for_locale(AppLocale::DEFAULT)
}

pub fn settings_root_item_for_locale(locale: AppLocale) -> SelectItem {
    SelectItem::Folder {
        path: CONFIG_ROOT_PATH.to_string(),
        name: Localizer::new(locale).text("settings-category-root"),
        kind: SelectRowKind::SettingsRoot,
        summary: None,
    }
}

pub fn load_settings_items(path: &str) -> Vec<SelectItem> {
    load_settings_items_for_locale(path, AppLocale::DEFAULT)
}

pub fn load_settings_items_for_locale(path: &str, locale: AppLocale) -> Vec<SelectItem> {
    load_settings_items_for_config(
        path,
        locale,
        &AppConfig::default(),
        &ProfileConfig::new_default("default", "Default", 0),
        &SettingsFolderExtras::EMPTY,
    )
}

pub fn load_settings_items_for_config(
    path: &str,
    locale: AppLocale,
    app_config: &AppConfig,
    profile_config: &ProfileConfig,
    extras: &SettingsFolderExtras,
) -> Vec<SelectItem> {
    let text = Localizer::new(locale);
    let settings_path = parse_settings_path(path);
    let mut items = match settings_path {
        Some(SettingsPath::Root) => {
            let mut items: Vec<SelectItem> = SettingsTab::ALL
                .into_iter()
                .map(|tab| settings_folder(&tab_path(tab), text.text(tab.label_key())))
                .collect();
            items.push(settings_folder(CONFIG_KEYS_PATH, text.text("settings-category-keys")));
            items.push(settings_folder(CONFIG_SKIN_PATH, text.text("settings-category-skin")));
            items.push(SelectItem::AdvancedSettings);
            items
        }
        // 見出しが大見出しと同じ1つだけのタブは、開くと項目が直接並ぶ。
        Some(SettingsPath::Tab(SettingsTab::HispeedLane)) => {
            heading_items(SettingsHeading::HispeedLane, locale, app_config, profile_config, extras)
        }
        Some(SettingsPath::Tab(tab)) => tab_items(tab, locale, app_config, profile_config),
        Some(SettingsPath::Heading(heading)) => {
            heading_items(heading, locale, app_config, profile_config, extras)
        }
        Some(SettingsPath::Assist) => entries_under(SettingsHeading::PlayOptions)
            .filter(|entry| entry.folder && entry.assist)
            .filter_map(|entry| match entry.id {
                CatalogId::Profile(entry_id) => {
                    Some(SelectItem::Config(ConfigSelectRow { entry_id }))
                }
                CatalogId::App(_) => None,
            })
            .collect(),
        Some(SettingsPath::Profile) => profile_items(locale, profile_config, extras),
        Some(SettingsPath::Skin) => skin_folder_items(locale),
        Some(SettingsPath::SkinSlot(target)) => {
            skin_slot_items(locale, target, profile_config, extras)
        }
        Some(SettingsPath::LibrarySongs) => {
            library::song_folder_items(locale, app_config, profile_config)
        }
        Some(SettingsPath::LibraryTables) => {
            library::table_folder_items(locale, app_config, profile_config, extras)
        }
        Some(SettingsPath::LibraryDownloads) => {
            library::download_folder_items(locale, app_config, profile_config)
        }
        Some(SettingsPath::Ir) => {
            library::ir_folder_items(locale, app_config, profile_config, extras)
        }
        Some(SettingsPath::KeysRoot) => key_mode_folder_items(locale),
        Some(SettingsPath::KeysCommonSelect) => {
            common_select_binding_targets(COMMON_KEY_BINDING_SLOTS)
                .into_iter()
                .map(|target| {
                    SelectItem::KeyBinding(KeyBindingSelectRow { key_mode: KeyMode::K7, target })
                })
                .collect()
        }
        Some(SettingsPath::KeysPlay) => key_group_binding_items(KeyBindingGroup::Play),
        Some(SettingsPath::KeysResult) => key_group_binding_items(KeyBindingGroup::Result),
        Some(SettingsPath::KeysMode(key_mode)) => key_binding_items(key_mode),
        Some(SettingsPath::Unknown(_)) | None => Vec::new(),
    };
    if !items.is_empty() {
        let action = if settings_path == Some(SettingsPath::Root) {
            SelectItem::SettingsClose
        } else {
            SelectItem::SettingsBack
        };
        items.insert(0, action);
    }
    items
}

fn settings_folder(path: &str, name: String) -> SelectItem {
    SelectItem::Folder {
        path: path.to_string(),
        name,
        kind: SelectRowKind::SettingsFolder,
        summary: None,
    }
}

/// A folder name followed by where its settings are saved, like the BMZ menu's heading mark.
fn scoped_name(text: Localizer, label_key: &str, scope: SettingsScope) -> String {
    with_scope(text, text.text(label_key), scope)
}

/// A tab folder: its catalog headings in the BMZ menu's order, then the lists and
/// actions that are not catalog entries (songs, tables, IR, profiles, ...).
fn tab_items(
    tab: SettingsTab,
    locale: AppLocale,
    app_config: &AppConfig,
    profile_config: &ProfileConfig,
) -> Vec<SelectItem> {
    let text = Localizer::new(locale);
    let mut items: Vec<SelectItem> = SettingsHeading::ALL
        .iter()
        .copied()
        .filter(|heading| heading.tab() == tab)
        .map(|heading| {
            settings_folder(
                &heading_path(heading),
                scoped_name(text, heading.label_key(), heading.scope()),
            )
        })
        .collect();
    match tab {
        SettingsTab::Songs => {
            for (path, label) in [
                (CONFIG_LIBRARY_SONGS_PATH, "settings-song-folders"),
                (CONFIG_LIBRARY_TABLES_PATH, "settings-tables-title"),
                (CONFIG_LIBRARY_DOWNLOADS_PATH, "settings-downloads-title"),
            ] {
                items.push(settings_folder(path, scoped_name(text, label, SettingsScope::App)));
            }
            items.extend(library::library_root_actions(locale));
        }
        SettingsTab::Ir => {
            items.push(settings_folder(
                CONFIG_IR_PATH,
                scoped_name(text, "profile-ir-title", SettingsScope::Profile),
            ));
        }
        SettingsTab::Integrations => {
            items.extend(library::integration_folder_items(locale, app_config, profile_config));
        }
        SettingsTab::System => {
            items.push(settings_folder(
                CONFIG_PROFILE_PATH,
                scoped_name(text, "settings-category-profile", SettingsScope::App),
            ));
            items.extend(library::system_folder_items(locale, app_config, profile_config));
        }
        _ => {}
    }
    items
}

/// The items of one catalog heading, in the catalog's order. Rows that depend on another
/// setting (audio backend, hi-speed preset) follow the same conditions as the BMZ menu.
fn heading_items(
    heading: SettingsHeading,
    locale: AppLocale,
    app_config: &AppConfig,
    profile_config: &ProfileConfig,
    extras: &SettingsFolderExtras,
) -> Vec<SelectItem> {
    let text = Localizer::new(locale);
    let preset = profile_config.lane.hispeed_config();
    let mut items = Vec::new();
    for entry in entries_under(heading).filter(|entry| entry.folder && !entry.assist) {
        match entry.id {
            CatalogId::Profile(SettingsEntryId::RuleMode) => {
                items.push(library::judge_choice_row(text, profile_config));
            }
            CatalogId::Profile(SettingsEntryId::IrJudge) => {
                items.push(library::ir_judge_choice_row(text, profile_config));
            }
            CatalogId::Profile(SettingsEntryId::SelectJudge) => {
                items.push(library::select_judge_choice_row(text, profile_config));
            }
            CatalogId::Profile(entry_id) => {
                if heading == SettingsHeading::HispeedLane
                    && !entry_id.visible_for_hispeed_config(preset)
                {
                    continue;
                }
                items.push(SelectItem::Config(ConfigSelectRow { entry_id }));
            }
            CatalogId::App(entry_id) => {
                if audio_entry_hidden(entry_id, app_config) {
                    continue;
                }
                items.push(SelectItem::AppConfig(AppConfigSelectRow { entry_id }));
            }
        }
    }
    match heading {
        SettingsHeading::PlayOptions => items.push(settings_folder(
            CONFIG_ASSIST_PATH,
            scoped_name(text, ASSIST_GROUP_LABEL_KEY, heading.scope()),
        )),
        SettingsHeading::AudioOutput => items.push(SelectItem::ApplyAudioSettings),
        SettingsHeading::InputDevices => items.extend(controller_rows(locale, app_config, extras)),
        _ => {}
    }
    items
}

/// The audio rows that apply only to some backends or buffer modes.
fn audio_entry_hidden(entry_id: AppSettingsEntryId, app_config: &AppConfig) -> bool {
    let audio = &app_config.audio;
    match entry_id {
        AppSettingsEntryId::AudioOutputMode => audio.backend != AudioBackend::Wasapi,
        AppSettingsEntryId::AudioBufferSize => audio.buffer_size_mode != AudioBufferSizeMode::Fixed,
        AppSettingsEntryId::AudioAsioDriver | AppSettingsEntryId::AudioOutputChannelPair => {
            audio.backend != AudioBackend::Asio
        }
        AppSettingsEntryId::AudioOutputDevice => audio.backend == AudioBackend::Asio,
        _ => false,
    }
}

fn key_mode_folder_items(locale: AppLocale) -> Vec<SelectItem> {
    let text = Localizer::new(locale);
    [
        (CONFIG_KEYS_COMMON_SELECT_PATH, "profile-key-config-common-select"),
        (CONFIG_KEYS_PLAY_PATH, "settings-nav-play"),
        (CONFIG_KEYS_RESULT_PATH, "settings-nav-result"),
    ]
    .into_iter()
    .map(|(path, label)| SelectItem::Folder {
        path: path.to_string(),
        name: text.text(label),
        kind: SelectRowKind::SettingsFolder,
        summary: None,
    })
    .chain(KEY_CONFIG_MODES.iter().copied().map(|key_mode| SelectItem::Folder {
        path: key_mode_settings_path(CONFIG_KEYS_PATH, key_mode),
        name: key_mode.as_str().to_string(),
        kind: SelectRowKind::SettingsFolder,
        summary: None,
    }))
    .collect()
}

fn key_group_binding_items(group: KeyBindingGroup) -> Vec<SelectItem> {
    binding_slots_for_group(group)
        .iter()
        .copied()
        .flat_map(|slot| {
            key_binding_targets_for_group(group, slot).into_iter().map(|target| {
                SelectItem::KeyBinding(KeyBindingSelectRow { key_mode: KeyMode::K7, target })
            })
        })
        .collect()
}

fn key_binding_items(key_mode: KeyMode) -> Vec<SelectItem> {
    let hispeed_rows = (key_mode == KeyMode::K8)
        .then_some(SettingsEntryId::HISPEED_8K_ENTRIES)
        .into_iter()
        .flatten()
        .copied()
        .map(|entry_id| SelectItem::Config(ConfigSelectRow { entry_id }));
    let binding_rows = KEY_BINDING_SLOTS.iter().copied().flat_map(|slot| {
        key_mode_binding_targets(key_mode, slot)
            .into_iter()
            .map(move |target| SelectItem::KeyBinding(KeyBindingSelectRow { key_mode, target }))
    });
    hispeed_rows.chain(binding_rows).collect()
}

/// Controller assignment rows of the input devices heading.
fn controller_rows(
    locale: AppLocale,
    app_config: &AppConfig,
    extras: &SettingsFolderExtras,
) -> Vec<SelectItem> {
    let text = Localizer::new(locale);
    let mut items = Vec::new();
    for (slot, label_key) in
        [(0usize, "settings-input-controller-1p"), (1usize, "settings-input-controller-2p")]
    {
        let mut choices = vec![SettingsChoice::new("", text.text("settings-input-auto-order"))];
        choices.extend(
            extras
                .gamepads
                .iter()
                .map(|(id, label)| SettingsChoice::new(id.clone(), label.clone())),
        );
        let configured = app_config.input.gamepad_slot_device_ids[slot].clone().unwrap_or_default();
        if !configured.is_empty() && !choices.iter().any(|choice| choice.key == configured) {
            // A disconnected device stays selectable so the row shows the saved value.
            let short: String = configured.chars().take(20).collect();
            choices.push(SettingsChoice::new(configured.clone(), format!("{short}...")));
        }
        let current = choices.iter().position(|choice| choice.key == configured).unwrap_or(0);
        items.push(SelectItem::SettingsChoice(SettingsChoiceRow {
            target: SettingsChoiceTarget::GamepadSlot(slot),
            label: text.text(label_key),
            description: text.text("settings-entry-description-gamepad-slot"),
            choices,
            current,
        }));
    }
    let help = text.text("settings-input-assignment-help");
    for (kind, label_key) in [
        (SettingsActionKind::GamepadAutoAssign, "settings-input-auto-assign"),
        (SettingsActionKind::GamepadSwap, "settings-input-swap"),
        (SettingsActionKind::GamepadClearAssignment, "settings-input-clear-assignment"),
    ] {
        items.push(SelectItem::SettingsAction(SettingsActionRow {
            kind,
            label: text.text(label_key),
            description: help.clone(),
            value: String::new(),
        }));
    }
    items
}

fn profile_items(
    locale: AppLocale,
    profile_config: &ProfileConfig,
    extras: &SettingsFolderExtras,
) -> Vec<SelectItem> {
    let text = Localizer::new(locale);
    let mut choices: Vec<SettingsChoice> = extras
        .profiles
        .iter()
        .map(|(id, label)| SettingsChoice::new(id.clone(), label.clone()))
        .collect();
    if !choices.iter().any(|choice| choice.key == profile_config.id) {
        choices.push(SettingsChoice::new(profile_config.id.clone(), profile_config.id.clone()));
    }
    let current = choices.iter().position(|choice| choice.key == profile_config.id).unwrap_or(0);
    vec![
        SelectItem::SettingsChoice(SettingsChoiceRow {
            target: SettingsChoiceTarget::Profile,
            label: text.text("settings-profile-switch"),
            description: text.text("settings-profile-switch-help"),
            choices,
            current,
        }),
        library::text_row(
            text,
            SettingsActionKind::ProfileCreate,
            "settings-profile-create",
            "settings-profile-create-help",
            String::new(),
        ),
        library::text_row(
            text,
            SettingsActionKind::ProfileRename,
            "settings-profile-rename",
            "settings-profile-rename-help",
            profile_config.display_name.clone(),
        ),
    ]
}

fn skin_folder_items(locale: AppLocale) -> Vec<SelectItem> {
    let text = Localizer::new(locale);
    Lr2SkinTarget::ALL
        .into_iter()
        .map(|target| {
            settings_folder(
                &format!("{CONFIG_SKIN_PREFIX}{}", target.key()),
                target.scene_label(text),
            )
        })
        .collect()
}

fn skin_slot_items(
    locale: AppLocale,
    target: Lr2SkinTarget,
    profile_config: &ProfileConfig,
    extras: &SettingsFolderExtras,
) -> Vec<SelectItem> {
    let text = Localizer::new(locale);
    let current_path = target.skin_path(&profile_config.skin);
    let listed = extras.skin.as_ref().filter(|skin| skin.target == target);
    let mut choices: Vec<SettingsChoice> = listed
        .map(|skin| {
            skin.skins
                .iter()
                .map(|(path, label)| SettingsChoice::new(path.clone(), label.clone()))
                .collect()
        })
        .unwrap_or_default();
    if !choices.iter().any(|choice| choice.key == current_path) {
        let label = if current_path.is_empty() {
            text.text("skin-default")
        } else {
            current_path.to_string()
        };
        choices.push(SettingsChoice::new(current_path, label));
    }
    let current = choices.iter().position(|choice| choice.key == current_path).unwrap_or(0);
    let mut items = vec![SelectItem::SettingsChoice(SettingsChoiceRow {
        target: SettingsChoiceTarget::Skin(target),
        label: text.text("settings-skin-select"),
        description: text.text("settings-skin-select-help"),
        choices,
        current,
    })];
    for item in listed.map(|skin| skin.items.as_slice()).unwrap_or_default() {
        items.push(SelectItem::SettingsChoice(SettingsChoiceRow {
            target: SettingsChoiceTarget::SkinItem(target, item.index),
            label: item.name.clone(),
            description: text.text("settings-skin-option-help"),
            choices: item
                .choices
                .iter()
                .map(|(value, label)| SettingsChoice::new(value.clone(), label.clone()))
                .collect(),
            current: item.current,
        }));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::key_config::{KeyBindingSlot, ScratchDirection};
    use crate::config::profile_config::{InputActionConfig, LaneConfig};

    fn heading_path_of(heading: SettingsHeading) -> String {
        heading_path(heading)
    }

    fn items_of(heading: SettingsHeading) -> Vec<SelectItem> {
        load_settings_items(&heading_path_of(heading))
    }

    fn config_ids(items: &[SelectItem]) -> Vec<SettingsEntryId> {
        items
            .iter()
            .filter_map(|item| match item {
                SelectItem::Config(row) => Some(row.entry_id),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn judge_algorithm_row_explains_lr2_and_stays_listed() {
        use bmz_gameplay::rule::RuleMode;

        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        profile.play.rule_mode = RuleMode::Lr2;
        let items = load_settings_items_for_config(
            &heading_path(SettingsHeading::Judge),
            AppLocale::DEFAULT,
            &AppConfig::default(),
            &profile,
            &Default::default(),
        );
        assert!(items.iter().any(|item| matches!(
            item,
            SelectItem::Config(row) if row.entry_id == SettingsEntryId::JudgeAlgorithm
        )));
        let row = ConfigSelectRow { entry_id: SettingsEntryId::JudgeAlgorithm };
        let reason_key = "settings-entry-unavailable-judge-algorithm-lr2";
        let note_key = "settings-entry-note-judge-algorithm-lr2";
        for locale in AppLocale::SUPPORTED {
            profile.ui.language = locale.code().to_string();
            profile.play.rule_mode = RuleMode::Dx;
            let normal = row.description_text(&profile);
            profile.play.rule_mode = RuleMode::Lr2;
            let description = row.description_text(&profile);
            assert_eq!(description, Localizer::new(locale).text(reason_key));
            assert!(description.contains("LR2"), "{}", locale.code());
            assert_ne!(description, normal, "{}", locale.code());
            profile.play.additional_rules.push(RuleMode::Dx.into());
            let note = row.description_text(&profile);
            assert_eq!(note, Localizer::new(locale).text(note_key));
            assert!(note.contains("LR2"), "{}", locale.code());
            assert_ne!(note, description, "{}", locale.code());
            profile.play.additional_rules.clear();
        }
        profile.ui.language = AppLocale::Ja.code().to_string();
        assert!(row.description_text(&profile).contains("LR2のみ"));
        profile.play.rule_mode = RuleMode::Dx;
        assert_eq!(
            row.description_text(&profile),
            Localizer::new(AppLocale::Ja).text(SettingsEntryId::JudgeAlgorithm.description_key())
        );
    }

    #[test]
    fn parse_settings_paths() {
        assert_eq!(parse_settings_path(CONFIG_ROOT_PATH), Some(SettingsPath::Root));
        for tab in SettingsTab::ALL {
            assert_eq!(parse_settings_path(&tab_path(tab)), Some(SettingsPath::Tab(tab)));
        }
        for heading in SettingsHeading::ALL {
            assert_eq!(
                parse_settings_path(&heading_path(*heading)),
                Some(SettingsPath::Heading(*heading))
            );
        }
        assert!(matches!(
            parse_settings_path("bmz-settings:heading:nope"),
            Some(SettingsPath::Unknown(_))
        ));
        assert_eq!(parse_settings_path(CONFIG_KEYS_PATH), Some(SettingsPath::KeysRoot));
        assert_eq!(
            parse_settings_path(CONFIG_KEYS_COMMON_SELECT_PATH),
            Some(SettingsPath::KeysCommonSelect)
        );
        assert_eq!(
            parse_settings_path("bmz-settings:keys:select"),
            Some(SettingsPath::KeysCommonSelect)
        );
        assert_eq!(
            parse_settings_path("bmz-settings:keys:7k"),
            Some(SettingsPath::KeysMode(KeyMode::K7))
        );
        assert!(parse_settings_path("/songs").is_none());
    }

    #[test]
    fn settings_root_lists_the_catalog_tabs_then_keys_and_skin() {
        let items = load_settings_items(CONFIG_ROOT_PATH);
        // close + 10 tabs + key bindings + skin + advanced settings
        assert_eq!(items.len(), 1 + SettingsTab::ALL.len() + 3);
        assert!(matches!(items.first(), Some(SelectItem::SettingsClose)));
        assert!(matches!(
            settings_root_item(),
            SelectItem::Folder { kind: SelectRowKind::SettingsRoot, .. }
        ));
        assert!(matches!(items.last(), Some(SelectItem::AdvancedSettings)));
        for (index, tab) in SettingsTab::ALL.into_iter().enumerate() {
            assert!(matches!(
                &items[1 + index],
                SelectItem::Folder { path, .. } if *path == tab_path(tab)
            ));
        }
        let english = load_settings_items_for_locale(CONFIG_ROOT_PATH, AppLocale::En);
        assert!(matches!(
            &english[1],
            SelectItem::Folder { name, .. } if name == "Gameplay"
        ));
        assert!(matches!(
            &english[11],
            SelectItem::Folder { path, .. } if path == CONFIG_KEYS_PATH
        ));
        assert_eq!(
            settings_breadcrumb_for_locale(CONFIG_KEYS_COMMON_SELECT_PATH, AppLocale::Ko),
            "설정 > 키 설정 > 공통 / 곡 선택"
        );
        assert_eq!(
            settings_breadcrumb_for_locale(&heading_path(SettingsHeading::Volume), AppLocale::En),
            "Settings > Audio > Volume"
        );
    }

    #[test]
    fn heading_folders_show_where_their_settings_are_saved() {
        let text = Localizer::new(AppLocale::En);
        let (app, profile) =
            (AppConfig::default(), ProfileConfig::new_default("default", "Default", 0));
        for tab in SettingsTab::ALL {
            let items = load_settings_items_for_config(
                &tab_path(tab),
                AppLocale::En,
                &app,
                &profile,
                &SettingsFolderExtras::EMPTY,
            );
            for item in items {
                let SelectItem::Folder { path, name, .. } = item else { continue };
                let scope = folder_scope(&path)
                    .unwrap_or_else(|| panic!("folder {path:?} in {tab:?} has no mark"));
                let mark = format!("({})", text.text(scope.label_key()));
                assert!(name.ends_with(&mark), "{name:?} in {tab:?}");
                // 開いたフォルダの題名も、一覧の棒と同じ名前。
                assert_eq!(settings_folder_name_for_locale(&path, AppLocale::En), name);
            }
        }
        // パンくずには付けない。
        assert_eq!(
            settings_breadcrumb_for_locale(&heading_path(SettingsHeading::Judge), AppLocale::En),
            "Settings > Gameplay > Timing"
        );
    }

    #[test]
    fn settings_tab_folders_list_their_headings_in_catalog_order() {
        // 「ハイスピード・レーン」は、開くと項目が直接並ぶ。
        let hispeed = load_settings_items(&tab_path(SettingsTab::HispeedLane));
        assert_eq!(config_ids(&hispeed), config_ids(&items_of(SettingsHeading::HispeedLane)),);
        assert!(config_ids(&hispeed).contains(&SettingsEntryId::HsFix));
        for tab in SettingsTab::ALL {
            if tab == SettingsTab::HispeedLane {
                continue;
            }
            let items = load_settings_items(&tab_path(tab));
            assert!(matches!(items.first(), Some(SelectItem::SettingsBack)));
            let headings: Vec<_> = items
                .iter()
                .filter_map(|item| match item {
                    SelectItem::Folder { path, .. } => match parse_settings_path(path) {
                        Some(SettingsPath::Heading(heading)) => Some(heading),
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            let expected: Vec<_> = SettingsHeading::ALL
                .iter()
                .copied()
                .filter(|heading| heading.tab() == tab)
                .collect();
            assert_eq!(headings, expected, "{tab:?}");
        }
        let songs = load_settings_items(&tab_path(SettingsTab::Songs));
        for path in
            [CONFIG_LIBRARY_SONGS_PATH, CONFIG_LIBRARY_TABLES_PATH, CONFIG_LIBRARY_DOWNLOADS_PATH]
        {
            assert!(songs.iter().any(|item| matches!(
                item,
                SelectItem::Folder { path: found, .. } if found == path
            )));
        }
        let ir = load_settings_items(&tab_path(SettingsTab::Ir));
        assert!(ir.iter().any(|item| matches!(
            item,
            SelectItem::Folder { path, .. } if path == CONFIG_IR_PATH
        )));
        assert!(songs.iter().any(|item| matches!(
            item,
            SelectItem::SettingsAction(row) if row.kind == SettingsActionKind::OpenDataMigration
        )));
        let system = load_settings_items(&tab_path(SettingsTab::System));
        assert!(system.iter().any(|item| matches!(
            item,
            SelectItem::Folder { path, .. } if path == CONFIG_PROFILE_PATH
        )));
        assert!(system.iter().any(|item| matches!(
            item,
            SelectItem::SettingsChoice(row) if row.target == SettingsChoiceTarget::LogLevel
        )));
    }

    #[test]
    fn heading_folders_list_exactly_the_catalog_entries() {
        // Rows that depend on another setting are checked by their own tests below.
        let conditional = [SettingsHeading::AudioOutput, SettingsHeading::HispeedLane];
        for heading in SettingsHeading::ALL {
            if conditional.contains(heading) {
                continue;
            }
            let items = items_of(*heading);
            assert!(matches!(items.first(), Some(SelectItem::SettingsBack)), "{heading:?}");
            let listed: Vec<CatalogId> = items
                .iter()
                .filter_map(|item| match item {
                    SelectItem::Config(row) => Some(CatalogId::Profile(row.entry_id)),
                    SelectItem::AppConfig(row) => Some(CatalogId::App(row.entry_id)),
                    _ => None,
                })
                .collect();
            // 「アシスト」は下のフォルダにある（別のテストで確かめる）。
            let mut expected: Vec<CatalogId> = entries_under(*heading)
                .filter(|entry| entry.folder && !entry.assist)
                .map(|entry| entry.id)
                .collect();
            if *heading == SettingsHeading::Judge {
                // The three judges are choice rows.
                expected.retain(|id| {
                    !matches!(
                        id,
                        CatalogId::Profile(
                            SettingsEntryId::RuleMode
                                | SettingsEntryId::IrJudge
                                | SettingsEntryId::SelectJudge
                        )
                    )
                });
            }
            assert_eq!(listed, expected, "{heading:?}");
        }
    }

    /// Every catalog entry that has a folder row is reached from the root by folder rows
    /// alone (the controller can enter a folder and go back, nothing else), under any
    /// audio backend and hi-speed preset.
    #[test]
    fn every_folder_catalog_entry_is_reachable_from_the_root() {
        use crate::config::profile_config::HispeedConfigPreset;
        use std::collections::HashSet;

        let mut reached: HashSet<CatalogId> = HashSet::new();
        let presets = [
            HispeedConfigPreset::Normal,
            HispeedConfigPreset::Classic,
            HispeedConfigPreset::Floating,
            HispeedConfigPreset::NormalFloating,
        ];
        for preset in presets {
            for asio in [false, true] {
                let mut app_config = AppConfig::default();
                app_config.audio.backend =
                    if asio { AudioBackend::Asio } else { AudioBackend::Wasapi };
                app_config.audio.buffer_size_mode = AudioBufferSizeMode::Fixed;
                let mut profile = ProfileConfig::new_default("default", "Default", 0);
                profile.lane.set_hispeed_config(preset);
                let mut pending = vec![CONFIG_ROOT_PATH.to_string()];
                let mut visited = HashSet::new();
                while let Some(path) = pending.pop() {
                    if !visited.insert(path.clone()) {
                        continue;
                    }
                    for item in load_settings_items_for_config(
                        &path,
                        AppLocale::Ja,
                        &app_config,
                        &profile,
                        &SettingsFolderExtras::EMPTY,
                    ) {
                        match item {
                            SelectItem::Folder { path, .. } => pending.push(path),
                            SelectItem::Config(row) => {
                                reached.insert(CatalogId::Profile(row.entry_id));
                            }
                            SelectItem::AppConfig(row) => {
                                reached.insert(CatalogId::App(row.entry_id));
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        // The judges are choice rows in the judge heading, not the raw entries.
        for id in
            [SettingsEntryId::RuleMode, SettingsEntryId::IrJudge, SettingsEntryId::SelectJudge]
        {
            reached.insert(CatalogId::Profile(id));
        }
        for entry in crate::config::settings_catalog::CATALOG.iter().filter(|entry| entry.folder) {
            assert!(reached.contains(&entry.id), "{:?} is not reachable in the folder", entry.id);
        }
    }

    #[test]
    fn settings_audio_lists_backend_specific_entries_and_apply_action() {
        let mut app_config = AppConfig::default();
        app_config.audio.backend = AudioBackend::Wasapi;
        let profile = ProfileConfig::new_default("default", "Default", 0);
        let path = heading_path(SettingsHeading::AudioOutput);
        let wasapi = load_settings_items_for_config(
            &path,
            AppLocale::Ja,
            &app_config,
            &profile,
            &SettingsFolderExtras::EMPTY,
        );
        assert!(wasapi.iter().any(|item| matches!(
            item,
            SelectItem::AppConfig(row)
                if row.entry_id == AppSettingsEntryId::AudioOutputMode
        )));
        assert!(matches!(wasapi.last(), Some(SelectItem::ApplyAudioSettings)));

        app_config.audio.backend = AudioBackend::Asio;
        let asio = load_settings_items_for_config(
            &path,
            AppLocale::Ja,
            &app_config,
            &profile,
            &SettingsFolderExtras::EMPTY,
        );
        assert!(asio.iter().any(|item| matches!(
            item,
            SelectItem::AppConfig(row)
                if row.entry_id == AppSettingsEntryId::AudioAsioDriver
        )));
        assert!(asio.iter().any(|item| matches!(
            item,
            SelectItem::AppConfig(row)
                if row.entry_id == AppSettingsEntryId::AudioOutputChannelPair
        )));
        assert!(!asio.iter().any(|item| matches!(
            item,
            SelectItem::AppConfig(row)
                if row.entry_id == AppSettingsEntryId::AudioOutputDevice
        )));
    }

    #[test]
    fn settings_video_headings_list_every_video_entry() {
        let mut listed = Vec::new();
        for heading in [SettingsHeading::Window, SettingsHeading::Rendering] {
            for item in items_of(heading) {
                if let SelectItem::AppConfig(row) = item {
                    listed.push(row.entry_id);
                }
            }
        }
        assert_eq!(listed, AppSettingsEntryId::VIDEO_ENTRIES);
    }

    #[test]
    fn settings_select_lists_random_select_and_random_mix_options() {
        let items = items_of(SettingsHeading::SelectSongs);
        assert!(matches!(items.first(), Some(SelectItem::SettingsBack)));
        let ids = config_ids(&items);
        assert!(ids.contains(&SettingsEntryId::SelectRandomSelect));
        assert!(ids.contains(&SettingsEntryId::RandomMixTargetLevel));
        assert!(ids.contains(&SettingsEntryId::RandomMixStages));
        let rivals = config_ids(&items_of(SettingsHeading::Rivals));
        assert_eq!(rivals, [SettingsEntryId::ChartReplicationMode]);
        let behavior = items_of(SettingsHeading::SelectBehavior);
        assert_eq!(behavior.len(), AppSettingsEntryId::SELECT_ENTRIES.len() + 1);
    }

    #[test]
    fn settings_volume_folder_includes_auto_keysound_entries() {
        let items = items_of(SettingsHeading::Volume);
        for id in [
            SettingsEntryId::AutoKeysound,
            SettingsEntryId::AutoKeysoundFallback,
            SettingsEntryId::AutoKeysoundMine,
        ] {
            assert!(
                items
                    .iter()
                    .any(|item| matches!(item, SelectItem::Config(row) if row.entry_id == id)),
                "{id:?} must be listed in the volume folder"
            );
        }
    }

    /// Every row of the tab folders (settings, lists and operations) is in exactly one tab,
    /// exactly once, whatever the audio backend and hi-speed preset show (Issue #209).
    #[test]
    fn every_folder_row_appears_in_exactly_one_tab() {
        use crate::config::profile_config::{HispeedConfigPreset, IrProviderConfig};
        use std::collections::{BTreeMap, BTreeSet};

        let mut seen: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
        for preset in HispeedConfigPreset::ORDER {
            for asio in [false, true] {
                let mut app = AppConfig::default();
                app.audio.backend = if asio { AudioBackend::Asio } else { AudioBackend::Wasapi };
                app.audio.buffer_size_mode = AudioBufferSizeMode::Fixed;
                let mut profile = ProfileConfig::new_default("default", "Default", 0);
                profile.lane.set_hispeed_config(preset);
                profile.ir.providers = vec![IrProviderConfig::bms_ir()];
                let mut rows: BTreeMap<String, Vec<&str>> = BTreeMap::new();
                for tab in SettingsTab::ALL {
                    let mut pending = vec![tab_path(tab)];
                    while let Some(path) = pending.pop() {
                        for item in load_settings_items_for_config(
                            &path,
                            AppLocale::Ja,
                            &app,
                            &profile,
                            &SettingsFolderExtras::EMPTY,
                        ) {
                            let row = match item {
                                SelectItem::Folder { path, .. } => {
                                    pending.push(path);
                                    continue;
                                }
                                SelectItem::Config(row) => format!("{:?}", row.entry_id),
                                SelectItem::AppConfig(row) => format!("{:?}", row.entry_id),
                                SelectItem::SettingsChoice(row) => format!("{:?}", row.target),
                                SelectItem::SettingsAction(row) => format!("{:?}", row.kind),
                                SelectItem::ApplyAudioSettings => "ApplyAudio".to_string(),
                                _ => continue,
                            };
                            rows.entry(row).or_default().push(tab.key());
                        }
                    }
                }
                for (row, tabs) in rows {
                    assert_eq!(tabs.len(), 1, "{row} is listed more than once: {tabs:?}");
                    seen.entry(row).or_default().insert(tabs[0]);
                }
            }
        }
        for (row, tabs) in &seen {
            assert_eq!(tabs.len(), 1, "{row} moves between tabs: {tabs:?}");
        }
        for entry in crate::config::settings_catalog::CATALOG.iter().filter(|entry| entry.folder) {
            // The rule is the `Judge` choice row.
            let row = match entry.id {
                CatalogId::Profile(SettingsEntryId::RuleMode) => "Judge".to_string(),
                CatalogId::Profile(id) => format!("{id:?}"),
                CatalogId::App(id) => format!("{id:?}"),
            };
            let expected = BTreeSet::from([entry.tab().key()]);
            assert_eq!(seen.get(&row), Some(&expected), "{row}");
        }
    }

    #[test]
    fn settings_volume_lists_entries() {
        let items = items_of(SettingsHeading::Volume);
        // SONG PREVIEW is a song select setting.
        let expected: Vec<_> = SettingsEntryId::VOLUME_ENTRIES
            .iter()
            .copied()
            .filter(|id| *id != SettingsEntryId::SongPreviewMode)
            .collect();
        assert_eq!(items.len(), expected.len() + 1);
        assert!(matches!(items.first(), Some(SelectItem::SettingsBack)));
        assert_eq!(config_ids(&items), expected);
        assert!(
            config_ids(&items_of(SettingsHeading::SelectSongs))
                .contains(&SettingsEntryId::SongPreviewMode)
        );
    }

    #[test]
    fn settings_keys_lists_key_mode_folders() {
        let items = load_settings_items(CONFIG_KEYS_PATH);
        assert_eq!(items.len(), KEY_CONFIG_MODES.len() + 4);
        assert!(matches!(items.first(), Some(SelectItem::SettingsBack)));
        assert!(matches!(
            &items[1],
            SelectItem::Folder { name, path, .. }
                if name == "共通・選曲" && path == CONFIG_KEYS_COMMON_SELECT_PATH
        ));
        assert!(matches!(
            &items[2],
            SelectItem::Folder { name, path, .. }
                if name == "プレイ" && path == CONFIG_KEYS_PLAY_PATH
        ));
        assert!(matches!(
            &items[3],
            SelectItem::Folder { name, path, .. }
                if name == "リザルト" && path == CONFIG_KEYS_RESULT_PATH
        ));
        assert!(matches!(
            &items[4],
            SelectItem::Folder { name, path, .. }
                if name == "4K" && path == "bmz-settings:keys:4k"
        ));
        for key_mode in [KeyMode::K4, KeyMode::K6, KeyMode::K8, KeyMode::K9] {
            let expected_path = format!("bmz-settings:keys:{}", key_mode.play_map_key());
            assert!(items.iter().any(|item| matches!(
                item,
                SelectItem::Folder { name, path, .. }
                    if name == key_mode.as_str() && path == &expected_path
            )));
        }
    }

    #[test]
    fn settings_keys_common_select_lists_bindings_in_default_key_order() {
        let items = load_settings_items(CONFIG_KEYS_COMMON_SELECT_PATH);
        assert!(matches!(items.first(), Some(SelectItem::SettingsBack)));
        let rows: Vec<_> = items[1..]
            .iter()
            .map(|item| match item {
                SelectItem::KeyBinding(row) => *row,
                _ => panic!("expected a key binding row"),
            })
            .collect();
        let profile = ProfileConfig::new_default("default", "Player", 0);
        let keyboard_keys: Vec<_> = rows
            .iter()
            .filter(|row| row.target.slot() == KeyBindingSlot::KeyboardPrimary)
            .map(|row| row.value_text(&profile))
            .collect();
        assert_eq!(
            keyboard_keys,
            [
                "Q", "W", "E", "R", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "F3", "F5",
                "F8", "F9", "F10", "F11", "F12", "(none)", "(none)",
            ]
        );
        let slots_for = |action| {
            rows.iter()
                .filter_map(|row| match row.target {
                    KeyBindingTarget::Action { action: candidate, slot } if action == candidate => {
                        Some(slot)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(slots_for(InputActionConfig::OpenRandomTrainer), KEY_BINDING_SLOTS);
        assert_eq!(slots_for(InputActionConfig::SelectExportVideo), KEY_BINDING_SLOTS);
    }

    #[test]
    fn settings_keys_7k_lists_lanes() {
        let items = load_settings_items("bmz-settings:keys:7k");
        assert_eq!(items.len(), 9 * KEY_BINDING_SLOTS.len() + 1);
        assert!(matches!(items.first(), Some(SelectItem::SettingsBack)));
        assert!(matches!(
            &items[1],
            SelectItem::KeyBinding(row)
                if row.key_mode == KeyMode::K7
                    && row.target == KeyBindingTarget::Scratch {
                        lane: LaneConfig::Scratch,
                        direction: ScratchDirection::Up,
                        slot: KeyBindingSlot::KeyboardPrimary,
                    }
        ));
        assert!(matches!(
            &items[2],
            SelectItem::KeyBinding(row)
                if row.key_mode == KeyMode::K7
                    && row.target == KeyBindingTarget::Scratch {
                        lane: LaneConfig::Scratch,
                        direction: ScratchDirection::Down,
                        slot: KeyBindingSlot::KeyboardPrimary,
                    }
        ));
        assert!(matches!(
            &items[10],
            SelectItem::KeyBinding(row)
                if row.key_mode == KeyMode::K7
                    && row.target == KeyBindingTarget::Scratch {
                        lane: LaneConfig::Scratch,
                        direction: ScratchDirection::Up,
                        slot: KeyBindingSlot::KeyboardSecondary,
                    }
        ));
        assert!(matches!(
            &items[19],
            SelectItem::KeyBinding(row)
                if row.key_mode == KeyMode::K7
                    && row.target == KeyBindingTarget::Scratch {
                        lane: LaneConfig::Scratch,
                        direction: ScratchDirection::Up,
                        slot: KeyBindingSlot::Controller,
                    }
        ));
    }

    #[test]
    fn settings_keys_14k_lists_lanes() {
        let items = load_settings_items("bmz-settings:keys:14k");
        assert_eq!(items.len(), 18 * KEY_BINDING_SLOTS.len() + 1);
        assert!(matches!(items.first(), Some(SelectItem::SettingsBack)));
        assert!(items.iter().any(|item| matches!(
            item,
            SelectItem::KeyBinding(row)
                if row.target == KeyBindingTarget::Key {
                    lane: LaneConfig::Key1,
                    slot: KeyBindingSlot::Controller1P,
                }
        )));
        assert!(items.iter().any(|item| matches!(
            item,
            SelectItem::KeyBinding(row)
                if row.target == KeyBindingTarget::Key {
                    lane: LaneConfig::Key8,
                    slot: KeyBindingSlot::Controller2P,
                }
        )));
        assert!(items.iter().any(|item| matches!(
            item,
            SelectItem::KeyBinding(row)
                if row.target == KeyBindingTarget::Scratch {
                    lane: LaneConfig::Scratch2,
                    direction: ScratchDirection::Up,
                    slot: KeyBindingSlot::Controller2P,
                }
        )));
    }

    #[test]
    fn settings_keys_extension_modes_list_lanes() {
        for (key_mode, rows_per_slot) in
            [(KeyMode::K4, 4), (KeyMode::K6, 6), (KeyMode::K8, 8), (KeyMode::K9, 9)]
        {
            let items =
                load_settings_items(&format!("bmz-settings:keys:{}", key_mode.play_map_key()));
            let hispeed_rows =
                if key_mode == KeyMode::K8 { SettingsEntryId::HISPEED_8K_ENTRIES.len() } else { 0 };
            assert_eq!(items.len(), rows_per_slot * KEY_BINDING_SLOTS.len() + hispeed_rows + 1);
            assert!(matches!(items.first(), Some(SelectItem::SettingsBack)));
            assert!(items.iter().any(|item| matches!(
                item,
                SelectItem::KeyBinding(row) if row.key_mode == key_mode
            )));
        }
    }

    #[test]
    fn settings_keys_8k_lists_each_hispeed_direction() {
        let items = load_settings_items("bmz-settings:keys:8k");
        let entries: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                SelectItem::Config(row)
                    if SettingsEntryId::HISPEED_8K_ENTRIES.contains(&row.entry_id) =>
                {
                    Some(row.entry_id)
                }
                _ => None,
            })
            .collect();

        assert_eq!(entries, SettingsEntryId::HISPEED_8K_ENTRIES);
    }

    #[test]
    fn settings_play_headings_list_gauge_rule_and_layout_entries() {
        let judge = items_of(SettingsHeading::Judge);
        // The rule is a choice row, never the raw RULE MODE entry.
        assert!(judge.iter().any(|item| matches!(
            item,
            SelectItem::SettingsChoice(row) if row.target == SettingsChoiceTarget::Judge
        )));
        assert!(!config_ids(&judge).contains(&SettingsEntryId::RuleMode));
        let options = config_ids(&items_of(SettingsHeading::PlayOptions));
        for id in [
            SettingsEntryId::Gauge,
            SettingsEntryId::GaugeAutoShift,
            SettingsEntryId::BottomShiftableGauge,
            SettingsEntryId::Random,
            SettingsEntryId::Random2,
            SettingsEntryId::DoubleOption,
            SettingsEntryId::Target,
            SettingsEntryId::Ghost2Target,
            SettingsEntryId::Ghost3Target,
        ] {
            assert!(options.contains(&id), "{id:?}");
        }
        let layout = config_ids(&items_of(SettingsHeading::Layout));
        for id in [
            SettingsEntryId::LnModePolicy,
            SettingsEntryId::SessionMode,
            SettingsEntryId::SevenToNineRuleMode,
        ] {
            assert!(layout.contains(&id), "{id:?}");
        }
        for heading in SettingsHeading::ALL {
            assert!(
                !config_ids(&items_of(*heading)).contains(&SettingsEntryId::Assist),
                "the legacy ASSIST row is on no surface"
            );
        }
    }

    #[test]
    fn settings_assist_heading_lists_every_assist_field() {
        // 「プレイオプション」の中のフォルダにまとまる。
        assert!(items_of(SettingsHeading::PlayOptions).iter().any(|item| matches!(
            item,
            SelectItem::Folder { path, .. } if path == CONFIG_ASSIST_PATH
        )));
        assert_eq!(
            settings_breadcrumb_for_locale(CONFIG_ASSIST_PATH, AppLocale::En),
            "Settings > Gameplay > Play options > Assist"
        );
        let assist = config_ids(&load_settings_items(CONFIG_ASSIST_PATH));
        let mut expected = SettingsEntryId::ASSIST_ENTRIES.to_vec();
        expected.extend(SettingsEntryId::ASSIST_NOTE_ENTRIES);
        expected.extend(SettingsEntryId::ASSIST_JUDGE_ENTRIES);
        // FREQ / FREQ AUDIO are playback speed; the catalog files them under "during play".
        let in_play = config_ids(&items_of(SettingsHeading::InPlay));
        for id in expected {
            let heading_list = if matches!(id, SettingsEntryId::Freq | SettingsEntryId::FreqAudio) {
                &in_play
            } else {
                &assist
            };
            assert!(heading_list.contains(&id), "{id:?}");
        }
    }

    #[test]
    fn settings_hispeed_heading_starts_with_hispeed_config_and_hides_unused_entries() {
        let app_config = AppConfig::default();
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        let common = [
            SettingsEntryId::SuddenEnabled,
            SettingsEntryId::Sudden,
            SettingsEntryId::LiftEnabled,
            SettingsEntryId::Lift,
            SettingsEntryId::HiddenEnabled,
            SettingsEntryId::Hidden,
            SettingsEntryId::Constant,
            SettingsEntryId::ConstantFadeMs,
            SettingsEntryId::HispeedTransitionMs,
            SettingsEntryId::InvertE2KeyGreenNumber,
        ];
        let cases = [
            (
                crate::config::profile_config::HispeedConfigPreset::Normal,
                vec![SettingsEntryId::HispeedMode, SettingsEntryId::NormalHispeedLevel],
            ),
            (
                crate::config::profile_config::HispeedConfigPreset::Classic,
                vec![
                    SettingsEntryId::HispeedMode,
                    SettingsEntryId::Hispeed,
                    SettingsEntryId::ClassicHispeedStep,
                    SettingsEntryId::HispeedChangeType,
                    SettingsEntryId::HispeedChangeRatio,
                ],
            ),
            (
                crate::config::profile_config::HispeedConfigPreset::Lr2,
                vec![
                    SettingsEntryId::HispeedMode,
                    SettingsEntryId::Hispeed,
                    SettingsEntryId::ClassicHispeedStep,
                    SettingsEntryId::HispeedChangeType,
                    SettingsEntryId::HispeedChangeRatio,
                ],
            ),
            (
                crate::config::profile_config::HispeedConfigPreset::Floating,
                vec![
                    SettingsEntryId::HispeedMode,
                    SettingsEntryId::FloatingHispeedStep,
                    SettingsEntryId::HispeedChangeType,
                    SettingsEntryId::HispeedChangeRatio,
                    SettingsEntryId::TargetGreenNumber,
                    SettingsEntryId::NoteDisplayDurationMs,
                    SettingsEntryId::HispeedAutoAdjust,
                ],
            ),
            (
                crate::config::profile_config::HispeedConfigPreset::NormalFloating,
                vec![
                    SettingsEntryId::HispeedMode,
                    SettingsEntryId::NormalHispeedLevel,
                    SettingsEntryId::FloatingHispeedStep,
                    SettingsEntryId::HispeedChangeType,
                    SettingsEntryId::HispeedChangeRatio,
                    SettingsEntryId::TargetGreenNumber,
                    SettingsEntryId::NoteDisplayDurationMs,
                    SettingsEntryId::HispeedAutoAdjust,
                ],
            ),
            (
                crate::config::profile_config::HispeedConfigPreset::ClassicFloating,
                vec![
                    SettingsEntryId::HispeedMode,
                    SettingsEntryId::Hispeed,
                    SettingsEntryId::ClassicHispeedStep,
                    SettingsEntryId::FloatingHispeedStep,
                    SettingsEntryId::HispeedChangeType,
                    SettingsEntryId::HispeedChangeRatio,
                    SettingsEntryId::TargetGreenNumber,
                    SettingsEntryId::NoteDisplayDurationMs,
                    SettingsEntryId::HispeedAutoAdjust,
                ],
            ),
        ];

        for (preset, mut expected) in cases {
            profile.lane.set_hispeed_config(preset);
            let items = load_settings_items_for_config(
                &heading_path(SettingsHeading::HispeedLane),
                AppLocale::Ja,
                &app_config,
                &profile,
                &SettingsFolderExtras::EMPTY,
            );
            let actual = items
                .iter()
                .filter_map(|item| match item {
                    SelectItem::Config(row) => Some(row.entry_id),
                    _ => None,
                })
                .collect::<Vec<_>>();
            expected.push(SettingsEntryId::HsFix);
            expected.extend(common);
            expected.extend(SettingsEntryId::HISPEED_8K_ENTRIES);
            assert_eq!(actual, expected, "{preset:?}");
        }
    }

    #[test]
    fn settings_input_headings_list_supported_entries() {
        let mut profile_ids = Vec::new();
        for heading in [
            SettingsHeading::SelectInput,
            SettingsHeading::AnalogScratch,
            SettingsHeading::LaneCoverControl,
            SettingsHeading::Chatter,
        ] {
            profile_ids.extend(config_ids(&items_of(heading)));
        }
        // The analog scroll rows are song select settings.
        let moved = [SettingsEntryId::AnalogTicksPerScroll, SettingsEntryId::AnalogScrollEnabled];
        let expected: Vec<_> = SettingsEntryId::INPUT_ENTRIES
            .iter()
            .copied()
            .filter(|id| !moved.contains(id))
            .collect();
        assert_eq!(profile_ids, expected);
        let select = config_ids(&items_of(SettingsHeading::SelectSongs));
        assert!(moved.iter().all(|id| select.contains(id)));
        let devices = items_of(SettingsHeading::InputDevices);
        // back + app entries + 1P / 2P controller + 3 operations
        assert_eq!(devices.len(), AppSettingsEntryId::INPUT_ENTRIES.len() + 6);
        assert!(matches!(devices.first(), Some(SelectItem::SettingsBack)));
    }

    #[test]
    fn settings_replay_lists_slot_rules() {
        let items = items_of(SettingsHeading::Replay);
        assert_eq!(items.len(), SettingsEntryId::REPLAY_ENTRIES.len() + 1);
        assert!(matches!(items.first(), Some(SelectItem::SettingsBack)));
        assert!(items.iter().any(|item| matches!(
            item,
            SelectItem::Config(row) if row.entry_id == SettingsEntryId::ReplaySlot4Rule
        )));
    }

    #[test]
    fn settings_ui_lists_language_fps_and_mouse_cursor() {
        let items = items_of(SettingsHeading::LanguageUi);
        assert_eq!(items.len(), SettingsEntryId::UI_ENTRIES.len() + 1);
        assert!(items.iter().any(|item| matches!(
            item,
            SelectItem::Config(row) if row.entry_id == SettingsEntryId::Language
        )));
        assert!(items.iter().any(|item| matches!(
            item,
            SelectItem::Config(row) if row.entry_id == SettingsEntryId::ShowFps
        )));
        assert!(items.iter().any(|item| matches!(
            item,
            SelectItem::Config(row) if row.entry_id == SettingsEntryId::MouseCursorMode
        )));
    }

    #[test]
    fn every_setting_entry_has_a_localized_item_description() {
        let entry_sets = [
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
        let mut profile = ProfileConfig::new_default("default", "Default", 0);

        for locale in AppLocale::SUPPORTED {
            profile.ui.language = locale.code().to_string();
            for entry_id in entry_sets
                .into_iter()
                .flatten()
                .copied()
                .chain(std::iter::once(SettingsEntryId::Assist))
            {
                let key = entry_id.description_key();
                let description = ConfigSelectRow { entry_id }.description_text(&profile);
                assert_ne!(description, key, "{}: {entry_id:?}", locale.code());
                assert!(!description.is_empty(), "{}: {entry_id:?}", locale.code());
            }
        }
    }

    #[test]
    fn every_app_setting_entry_has_a_localized_item_description() {
        let profile = ProfileConfig::new_default("default", "Default", 0);
        let mut entries = AppSettingsEntryId::VIDEO_ENTRIES.to_vec();
        entries.extend_from_slice(AppSettingsEntryId::MIDI_ENTRIES);
        entries.extend([
            AppSettingsEntryId::AudioBackend,
            AppSettingsEntryId::AudioOutputMode,
            AppSettingsEntryId::AudioSampleRate,
            AppSettingsEntryId::AudioBufferMode,
            AppSettingsEntryId::AudioBufferSize,
            AppSettingsEntryId::AudioOutputDevice,
            AppSettingsEntryId::AudioAsioDriver,
            AppSettingsEntryId::AudioOutputChannelPair,
        ]);
        for locale in AppLocale::SUPPORTED {
            let mut localized = profile.clone();
            localized.ui.language = locale.code().to_string();
            for entry_id in &entries {
                let description =
                    AppConfigSelectRow { entry_id: *entry_id }.description_text(&localized);
                assert_ne!(description, entry_id.description_key());
            }
        }
    }

    #[test]
    fn settings_input_lists_controller_slots_and_keeps_a_disconnected_device() {
        let mut app_config = AppConfig::default();
        app_config.input.gamepad_slot_device_ids[1] = Some("saved-but-unplugged-device-id".into());
        let profile = ProfileConfig::new_default("default", "Default", 0);
        let extras = SettingsFolderExtras {
            gamepads: vec![("pad-a".to_string(), "#1 Pad A".to_string())],
            ..Default::default()
        };
        let items = load_settings_items_for_config(
            &heading_path(SettingsHeading::InputDevices),
            AppLocale::Ja,
            &app_config,
            &profile,
            &extras,
        );
        let slot = |index: usize| {
            items.iter().find_map(|item| match item {
                SelectItem::SettingsChoice(row)
                    if row.target == SettingsChoiceTarget::GamepadSlot(index) =>
                {
                    Some(row)
                }
                _ => None,
            })
        };
        let first = slot(0).expect("1P row");
        assert_eq!(first.choices.len(), 2, "auto + connected pad");
        assert_eq!(first.current, 0, "unassigned is auto");
        let second = slot(1).expect("2P row");
        assert_eq!(second.choices.len(), 3, "the saved device stays selectable");
        assert_eq!(second.choices[second.current].key, "saved-but-unplugged-device-id");
        let actions: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                SelectItem::SettingsAction(row) => Some(row.kind),
                _ => None,
            })
            .collect();
        assert_eq!(
            actions,
            [
                SettingsActionKind::GamepadAutoAssign,
                SettingsActionKind::GamepadSwap,
                SettingsActionKind::GamepadClearAssignment,
            ]
        );
        // The controller input ON / OFF switch is not in the folder.
        assert!(items.iter().all(|item| !matches!(
            item,
            SelectItem::AppConfig(row) if row.label().contains("CONTROLLER INPUT")
        )));
    }

    #[test]
    fn settings_profile_lists_profiles_and_keeps_the_active_one_current() {
        let profile = ProfileConfig::new_default("beta", "Beta", 0);
        let extras = SettingsFolderExtras {
            profiles: vec![
                ("alpha".to_string(), "Alpha (alpha)".to_string()),
                ("beta".to_string(), "Beta (beta)".to_string()),
            ],
            ..Default::default()
        };
        let items = load_settings_items_for_config(
            "bmz-settings:profile",
            AppLocale::En,
            &AppConfig::default(),
            &profile,
            &extras,
        );
        assert!(matches!(items[0], SelectItem::SettingsBack));
        let Some(SelectItem::SettingsChoice(row)) = items.get(1) else {
            panic!("expected the profile row: {items:?}");
        };
        assert_eq!(row.target, SettingsChoiceTarget::Profile);
        assert_eq!(row.current, 1);
        assert_eq!(row.value_text(), "Beta (beta)");

        // A profile missing from the list is still shown as the current value.
        let items = load_settings_items_for_config(
            "bmz-settings:profile",
            AppLocale::En,
            &AppConfig::default(),
            &profile,
            &SettingsFolderExtras::EMPTY,
        );
        let Some(SelectItem::SettingsChoice(row)) = items.get(1) else { panic!() };
        assert_eq!(row.value_text(), "beta");
    }

    #[test]
    fn settings_skin_lists_every_skin_type_with_a_folder() {
        let items = load_settings_items("bmz-settings:skin");
        assert_eq!(items.len(), 1 + Lr2SkinTarget::ALL.len());
        for target in Lr2SkinTarget::ALL {
            let path = format!("bmz-settings:skin:{}", target.key());
            assert_eq!(parse_settings_path(&path), Some(SettingsPath::SkinSlot(target)));
            assert!(
                items
                    .iter()
                    .any(|item| matches!(item, SelectItem::Folder { path: p, .. } if *p == path)),
                "{path}"
            );
        }
        assert_eq!(
            parse_settings_path("bmz-settings:skin:nope"),
            Some(SettingsPath::Unknown("skin:nope"))
        );
        assert_eq!(
            settings_breadcrumb_for_locale("bmz-settings:skin:play7", AppLocale::En),
            "Settings > Skin > Play 7K"
        );
    }

    #[test]
    fn settings_skin_slot_lists_the_skin_and_its_customize_rows() {
        let target = Lr2SkinTarget::from_key("play7").unwrap();
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        profile.skin.play7 = "skins/gone/play.json".to_string();
        let extras = SettingsFolderExtras {
            skin: Some(SkinFolderExtras {
                target,
                skins: vec![
                    (String::new(), "Default".to_string()),
                    ("skins/a/play.json".to_string(), "A".to_string()),
                ],
                items: vec![Lr2SkinItemChoices {
                    index: 2,
                    name: "Color".to_string(),
                    choices: vec![("red".into(), "Red".into()), ("blue".into(), "Blue".into())],
                    current: 1,
                }],
            }),
            ..Default::default()
        };
        let items = load_settings_items_for_config(
            "bmz-settings:skin:play7",
            AppLocale::En,
            &AppConfig::default(),
            &profile,
            &extras,
        );
        let rows: Vec<&SettingsChoiceRow> = items
            .iter()
            .filter_map(|item| match item {
                SelectItem::SettingsChoice(row) => Some(row),
                _ => None,
            })
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].target, SettingsChoiceTarget::Skin(target));
        // A saved skin that is not installed stays selectable as the current value.
        assert_eq!(rows[0].choices.len(), 3);
        assert_eq!(rows[0].value_text(), "skins/gone/play.json");
        assert_eq!(rows[1].target, SettingsChoiceTarget::SkinItem(target, 2));
        assert_eq!(rows[1].label, "Color");
        assert_eq!(rows[1].value_text(), "Blue");

        // Extras for another skin type are ignored.
        let other = load_settings_items_for_config(
            "bmz-settings:skin:select",
            AppLocale::En,
            &AppConfig::default(),
            &profile,
            &extras,
        );
        assert_eq!(
            other.iter().filter(|item| matches!(item, SelectItem::SettingsChoice(_))).count(),
            1
        );
    }

    #[test]
    fn choice_row_steps_and_wraps() {
        let mut row = SettingsChoiceRow {
            target: SettingsChoiceTarget::GamepadSlot(0),
            label: String::new(),
            description: String::new(),
            choices: vec![SettingsChoice::new("a", "A"), SettingsChoice::new("b", "B")],
            current: 1,
        };
        assert!(row.step(1));
        assert_eq!(row.value_text(), "A");
        row.choices.truncate(1);
        assert!(!row.step(1), "one value cannot move");
    }
}
