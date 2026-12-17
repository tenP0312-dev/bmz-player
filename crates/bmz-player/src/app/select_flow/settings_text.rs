//! Text rows of the settings folder. Confirming one opens the on-screen keyboard
//! (`TextInputRequest`); the typed text is checked when it is confirmed and a bad
//! value is refused with a toast. Each write goes through the same path as the BMZ menu.

use fluent_bundle::FluentArgs;

use super::text_input::{TextInputRequest, TextInputTarget};
use super::*;
use crate::config::app_config::DifficultyTableSource;
use crate::screens::settings_model::SettingsActionKind;
use crate::ui::ProfileManagerAction;
use crate::ui::soft_keyboard::SoftKeyboardFieldSpec;

const PROFILE_ID_MAX_CHARS: usize = 64;
const PROFILE_NAME_MAX_CHARS: usize = 32;
const PATH_MAX_CHARS: usize = 512;
const URL_MAX_CHARS: usize = 512;
const IR_ID_MAX_CHARS: usize = 128;
const IR_TOKEN_MAX_CHARS: usize = 256;

/// Why a typed value was refused. Each one has its own toast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TextRowError {
    Empty,
    InvalidProfileId,
    ProfileExists(String),
    PathNotFound(String),
    PathNotDirectory(String),
    SongRootDuplicate(String),
    InvalidTableUrl,
    TableDuplicate(String),
    /// A BMS-IR register field the server would refuse (name or password rule).
    IrRegister(crate::ir::bms_ir::BmsIrRegisterError),
}

impl TextRowError {
    fn toast(&self, text: Localizer) -> String {
        if let Self::IrRegister(error) = self {
            return crate::ui::register_error_text(text, error);
        }
        let mut args = FluentArgs::new();
        let (key, value) = match self {
            Self::Empty => ("toast-settings-text-empty", None),
            Self::InvalidProfileId => ("toast-settings-profile-id-invalid", None),
            Self::ProfileExists(id) => ("toast-settings-profile-exists", Some(id)),
            Self::PathNotFound(path) => ("toast-settings-path-not-found", Some(path)),
            Self::PathNotDirectory(path) => ("toast-settings-path-not-directory", Some(path)),
            Self::SongRootDuplicate(path) => ("toast-settings-song-root-duplicate", Some(path)),
            Self::InvalidTableUrl => ("toast-settings-table-url-invalid", None),
            Self::TableDuplicate(url) => ("toast-settings-table-duplicate", Some(url)),
            Self::IrRegister(_) => unreachable!("handled above"),
        };
        if let Some(value) = value {
            args.set("value", value.clone());
        }
        text.format(key, &args)
    }
}

/// The keyboard for one text row. `initial` is what the row holds now.
pub(super) fn settings_text_spec(
    kind: SettingsActionKind,
    label: String,
    initial: String,
) -> SoftKeyboardFieldSpec {
    match kind {
        SettingsActionKind::ProfileCreate => {
            SoftKeyboardFieldSpec::ascii(label).with_max_chars(PROFILE_ID_MAX_CHARS).without_space()
        }
        SettingsActionKind::ProfileRename => SoftKeyboardFieldSpec::text(label)
            .with_initial_text(initial)
            .with_max_chars(PROFILE_NAME_MAX_CHARS),
        // A folder name can hold any character, so every page is offered.
        SettingsActionKind::SongRootAdd => {
            SoftKeyboardFieldSpec::text(label).with_max_chars(PATH_MAX_CHARS)
        }
        SettingsActionKind::TableAdd => SoftKeyboardFieldSpec::ascii(label)
            .with_initial_text("https://")
            .with_max_chars(URL_MAX_CHARS)
            .without_space(),
        SettingsActionKind::IrSetId => SoftKeyboardFieldSpec::ascii(label)
            .with_initial_text(initial)
            .with_max_chars(IR_ID_MAX_CHARS)
            .without_space(),
        // The game token is a password: the typed characters are hidden.
        SettingsActionKind::IrSetToken => SoftKeyboardFieldSpec::ascii(label)
            .masked()
            .with_max_chars(IR_TOKEN_MAX_CHARS)
            .without_space(),
        // The BMS-IR player name can hold any character, so every page is offered.
        SettingsActionKind::IrRegName => SoftKeyboardFieldSpec::text(label)
            .with_initial_text(initial)
            .with_max_chars(crate::ir::bms_ir::REGISTER_NAME_MAX_CHARS),
        // Passwords are hidden and never put back into the field.
        SettingsActionKind::IrRegPassword | SettingsActionKind::IrRegConfirm => {
            SoftKeyboardFieldSpec::text(label)
                .masked()
                .with_max_chars(crate::ir::bms_ir::REGISTER_PASSWORD_MAX_CHARS)
        }
        _ => SoftKeyboardFieldSpec::text(label),
    }
}

/// A new profile id: the same rule as `profile create`, and not a profile that exists.
pub(super) fn check_new_profile_id(
    text: &str,
    existing: &[String],
) -> Result<String, TextRowError> {
    let id = text.trim();
    if id.is_empty() {
        return Err(TextRowError::Empty);
    }
    if crate::paths::validate_profile_id(id).is_err() {
        return Err(TextRowError::InvalidProfileId);
    }
    if existing.iter().any(|existing| existing.eq_ignore_ascii_case(id)) {
        return Err(TextRowError::ProfileExists(id.to_string()));
    }
    Ok(id.to_string())
}

/// A profile display name: not empty, no line breaks.
pub(super) fn check_profile_name(text: &str) -> Result<String, TextRowError> {
    let name = text.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err(TextRowError::Empty);
    }
    Ok(name.to_string())
}

/// A folder typed as text: it must exist and be a folder. Quotes pasted around it are dropped.
pub(super) fn check_song_root_path(text: &str) -> Result<String, TextRowError> {
    let path = text.trim().trim_matches(['"', '\'']).trim();
    if path.is_empty() {
        return Err(TextRowError::Empty);
    }
    let location = Path::new(path);
    if !location.exists() {
        return Err(TextRowError::PathNotFound(path.to_string()));
    }
    if !location.is_dir() {
        return Err(TextRowError::PathNotDirectory(path.to_string()));
    }
    Ok(path.to_string())
}

/// A difficulty table URL: http(s) with a host, and not one already listed.
pub(super) fn check_table_url(
    text: &str,
    sources: &[DifficultyTableSource],
) -> Result<String, TextRowError> {
    let url = text.trim();
    if url.is_empty() || url == "https://" || url == "http://" {
        return Err(TextRowError::Empty);
    }
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or(TextRowError::InvalidTableUrl)?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if host.is_empty() || url.chars().any(char::is_whitespace) {
        return Err(TextRowError::InvalidTableUrl);
    }
    if sources.iter().any(|source| source.url == url) {
        return Err(TextRowError::TableDuplicate(url.to_string()));
    }
    Ok(url.to_string())
}

impl WinitApp {
    /// Opens the keyboard for a text row of the settings folder.
    pub(super) fn open_settings_text_input(&mut self, kind: SettingsActionKind) {
        if !kind.is_text_input()
            || !in_settings_stack(&self.select.folder_stack)
            || self.jobs.profile_change.is_some()
        {
            return;
        }
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let (label_key, initial) = match kind {
            SettingsActionKind::ProfileCreate => ("settings-profile-create", String::new()),
            SettingsActionKind::ProfileRename => {
                ("settings-profile-rename", self.boot.profile_config.display_name.clone())
            }
            SettingsActionKind::SongRootAdd => ("settings-song-add", String::new()),
            SettingsActionKind::TableAdd => ("settings-tables-add", String::new()),
            SettingsActionKind::IrSetId => {
                ("profile-ir-login-id", self.ui.text_input.ir_login_id.clone())
            }
            SettingsActionKind::IrRegName => {
                let name = self
                    .ui
                    .egui
                    .as_ref()
                    .map(|egui| {
                        egui.ir_register_snapshot(self.boot.profile_config.ui.locale()).name
                    })
                    .unwrap_or_default();
                ("profile-ir-register-name", name)
            }
            SettingsActionKind::IrRegPassword => ("profile-ir-register-password", String::new()),
            SettingsActionKind::IrRegConfirm => ("profile-ir-register-confirm", String::new()),
            _ => ("profile-ir-game-token", String::new()),
        };
        let request = TextInputRequest {
            spec: settings_text_spec(kind, text.text(label_key), initial),
            target: TextInputTarget::SettingsRow(kind),
        };
        self.open_text_input(request);
    }

    /// Checks and writes the text confirmed on the keyboard.
    pub(super) fn commit_settings_text(&mut self, kind: SettingsActionKind, typed: &str) {
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let result = match kind {
            SettingsActionKind::ProfileCreate => self.commit_new_profile(typed),
            SettingsActionKind::ProfileRename => self.commit_profile_name(typed),
            SettingsActionKind::SongRootAdd => self.commit_song_root(typed),
            SettingsActionKind::TableAdd => self.commit_table_url(typed),
            SettingsActionKind::IrSetId => self.commit_ir_login_id(typed),
            SettingsActionKind::IrSetToken => self.commit_ir_login_token(typed),
            SettingsActionKind::IrRegName
            | SettingsActionKind::IrRegPassword
            | SettingsActionKind::IrRegConfirm => self.commit_ir_register_field(kind, typed),
            _ => return,
        };
        match result {
            Ok(Some(done_key)) => self.show_left_overlay_toast(text.text(done_key)),
            Ok(None) => {}
            Err(error) => self.show_left_overlay_toast(error.toast(text)),
        }
        self.reload_select_items();
    }

    fn commit_new_profile(&mut self, typed: &str) -> Result<Option<&'static str>, TextRowError> {
        let existing: Vec<String> = crate::profile_cmd::profile_summaries(&self.boot.app_paths)
            .map(|profiles| profiles.into_iter().map(|profile| profile.id).collect())
            .unwrap_or_default();
        let id = check_new_profile_id(typed, &existing)?;
        // Same request as the BMZ menu's create button, without switching to it.
        // The result is shown when the request finishes (`finish_profile_change`).
        self.request_profile_change(ProfileManagerAction::Create {
            id,
            display_name: None,
            activate: false,
        });
        Ok(None)
    }

    fn commit_profile_name(&mut self, typed: &str) -> Result<Option<&'static str>, TextRowError> {
        let name = check_profile_name(typed)?;
        let before = std::mem::replace(&mut self.boot.profile_config.display_name, name);
        if let Err(error) = self.save_profile_config_now() {
            tracing::error!(%error, "failed to save the profile name");
            self.boot.profile_config.display_name = before;
            return Ok(Some("toast-settings-save-failed"));
        }
        tracing::info!("profile display name changed from the settings folder");
        Ok(Some("toast-settings-profile-renamed"))
    }

    fn commit_song_root(&mut self, typed: &str) -> Result<Option<&'static str>, TextRowError> {
        let path = check_song_root_path(typed)?;
        let before = self.boot.app_config.songs.roots.clone();
        if crate::songs_cmd::add_song_root_entry(
            &mut self.boot.app_config.songs.roots,
            &path,
            true,
            true,
        )
        .is_err()
        {
            return Err(TextRowError::SongRootDuplicate(path));
        }
        if let Err(error) = self.save_app_config_now() {
            tracing::error!(%error, "failed to save the song folder list");
            self.boot.app_config.songs.roots = before;
            return Ok(Some("toast-settings-save-failed"));
        }
        if let Err(error) = self.publish_song_scope() {
            tracing::error!(%error, "failed to update library song scope");
        }
        // Same scan request as the BMZ menu's add button.
        if let Some(added) = self.boot.app_config.songs.roots.last().cloned() {
            self.spawn_song_scan_request(SongScanRequest {
                roots: vec![added],
                force: false,
                label: "settings folder song load".to_string(),
            });
        }
        self.invalidate_select_folder_summaries();
        Ok(Some("toast-settings-song-root-added"))
    }

    fn commit_table_url(&mut self, typed: &str) -> Result<Option<&'static str>, TextRowError> {
        let url = check_table_url(typed, &self.boot.app_config.tables.sources)?;
        self.boot
            .app_config
            .tables
            .sources
            .push(DifficultyTableSource { url: url.clone(), enabled: true });
        if let Err(error) = self.save_app_config_now() {
            tracing::error!(%error, "failed to save the difficulty table list");
            self.boot.app_config.tables.sources.pop();
            return Ok(Some("toast-settings-save-failed"));
        }
        self.invalidate_difficulty_table_memberships();
        self.invalidate_select_folder_summaries();
        self.spawn_table_fetches(vec![url], "settings folder table add".to_string());
        Ok(Some("toast-settings-table-added"))
    }

    fn commit_ir_login_id(&mut self, typed: &str) -> Result<Option<&'static str>, TextRowError> {
        let id = typed.trim();
        if id.is_empty() {
            return Err(TextRowError::Empty);
        }
        self.ui.text_input.ir_login_id = id.to_string();
        Ok(None)
    }

    fn commit_ir_login_token(&mut self, typed: &str) -> Result<Option<&'static str>, TextRowError> {
        let token = typed.trim();
        if token.is_empty() {
            return Err(TextRowError::Empty);
        }
        self.ui.text_input.ir_login_token = token.to_string();
        Ok(None)
    }

    /// Keeps a typed registration field in memory (only the egui state holds it).
    /// The name and password are checked with the server's rules before they are kept.
    fn commit_ir_register_field(
        &mut self,
        kind: SettingsActionKind,
        typed: &str,
    ) -> Result<Option<&'static str>, TextRowError> {
        use crate::ir::bms_ir::{validate_register_name, validate_register_password};
        let value = if kind == SettingsActionKind::IrRegName { typed.trim() } else { typed };
        if value.is_empty() {
            return Err(TextRowError::Empty);
        }
        match kind {
            SettingsActionKind::IrRegName => {
                validate_register_name(value).map_err(TextRowError::IrRegister)?
            }
            SettingsActionKind::IrRegPassword => {
                validate_register_password(value).map_err(TextRowError::IrRegister)?
            }
            _ => {}
        }
        if let Some(egui) = self.ui.egui.as_mut() {
            match kind {
                SettingsActionKind::IrRegName => egui.set_ir_register_name(value),
                SettingsActionKind::IrRegPassword => egui.set_ir_register_password(value),
                _ => egui.set_ir_register_confirm(value),
            }
        }
        Ok(None)
    }

    /// Loads the terms (the first press) or opens their full text in the browser.
    pub(super) fn run_ir_register_terms(&mut self) {
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let Some(egui) = self.ui.egui.as_mut() else {
            self.show_left_overlay_toast(text.text("toast-settings-ir-login-unavailable"));
            return;
        };
        if let Some(url) = egui.ir_register_terms_url() {
            // Only a web page is opened, whatever the server returned.
            if !url.starts_with("https://") {
                self.show_left_overlay_toast(text.text("ir-register-terms-failed"));
                return;
            }
            self.open_url_from_window(url, move |app, result| {
                if let Err(error) = result {
                    tracing::warn!(%error, "failed to open the BMS-IR terms page");
                    let text = Localizer::new(app.boot.profile_config.ui.locale());
                    app.show_left_overlay_toast(text.text("ir-register-terms-failed"));
                }
            });
            return;
        }
        if egui.start_settings_ir_fetch_terms(&self.boot.profile_config) {
            self.ui.text_input.ir_register_terms_pending = true;
            self.show_left_overlay_toast(text.text("toast-settings-ir-register-terms-loading"));
        } else {
            self.show_left_overlay_toast(text.text("toast-settings-ir-login-unavailable"));
        }
        self.reload_select_items();
    }

    /// Toggles the agreement. It is only possible after the terms are loaded.
    pub(super) fn run_ir_register_agree(&mut self) {
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let toggled = self.ui.egui.as_mut().is_some_and(|egui| egui.toggle_ir_register_agree());
        if !toggled {
            self.show_left_overlay_toast(text.text("toast-settings-ir-register-terms-first"));
        }
        self.reload_select_items();
    }

    /// Registers and logs in. The password is taken out of memory when the request starts.
    pub(super) fn start_settings_ir_register(&mut self) {
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let started = match self.ui.egui.as_mut() {
            Some(egui) => egui.start_settings_ir_register(
                &self.boot.profile_config,
                &self.boot.profile_paths.root_dir,
            ),
            None => Err(text.text("toast-settings-ir-login-unavailable")),
        };
        match started {
            Ok(()) => {
                self.ui.text_input.ir_register_pending = true;
                self.show_left_overlay_toast(text.text("toast-settings-ir-register-started"));
            }
            Err(message) => self.show_left_overlay_toast(message),
        }
        self.reload_select_items();
    }

    /// Shows the result of the terms fetch and the registration started from the settings folder.
    pub(super) fn poll_settings_ir_register(&mut self) {
        if !self.ui.text_input.ir_register_pending && !self.ui.text_input.ir_register_terms_pending
        {
            return;
        }
        let Some(egui) = self.ui.egui.as_ref() else {
            self.ui.text_input.ir_register_pending = false;
            self.ui.text_input.ir_register_terms_pending = false;
            return;
        };
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        if self.ui.text_input.ir_register_terms_pending && !egui.ir_register_terms_busy() {
            self.ui.text_input.ir_register_terms_pending = false;
            let failure = egui.ir_register_message();
            match failure {
                Some(message) => self.show_left_overlay_toast(message),
                None => self
                    .show_left_overlay_toast(text.text("toast-settings-ir-register-terms-loaded")),
            }
            self.reload_select_items();
            return;
        }
        if self.ui.text_input.ir_register_pending && !egui.ir_login_busy() {
            self.ui.text_input.ir_register_pending = false;
            let result = egui.ir_login_result();
            match result {
                Some((true, _)) => {
                    self.show_left_overlay_toast(text.text("toast-settings-ir-register-ok"))
                }
                Some((false, message)) => {
                    let mut args = FluentArgs::new();
                    args.set("value", message);
                    self.show_left_overlay_toast(
                        text.format("toast-settings-ir-register-failed", &args),
                    );
                }
                None => {}
            }
            self.reload_select_items();
        }
    }

    /// Logs in to BMS-IR with the typed id and token. The token is dropped from memory
    /// as soon as the request starts, and the result is shown by `poll_settings_ir_login`.
    pub(super) fn start_settings_ir_login(&mut self) {
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let runtime = &mut self.ui.text_input;
        if runtime.ir_login_id.is_empty() || runtime.ir_login_token.is_empty() {
            self.show_left_overlay_toast(text.text("toast-settings-ir-input-missing"));
            return;
        }
        let token = std::mem::take(&mut runtime.ir_login_token);
        let login_id = runtime.ir_login_id.clone();
        let started = self.ui.egui.as_mut().is_some_and(|egui| {
            egui.start_settings_ir_login(
                &self.boot.profile_config,
                &self.boot.profile_paths.root_dir,
                &login_id,
                &token,
            )
        });
        if started {
            self.ui.text_input.ir_login_pending = true;
            self.show_left_overlay_toast(text.text("toast-settings-ir-login-started"));
        } else {
            self.show_left_overlay_toast(text.text("toast-settings-ir-login-unavailable"));
        }
        self.reload_select_items();
    }

    /// Shows the result of a login started from the settings folder, once it finishes.
    pub(super) fn poll_settings_ir_login(&mut self) {
        if !self.ui.text_input.ir_login_pending {
            return;
        }
        let Some(egui) = self.ui.egui.as_ref() else {
            self.ui.text_input.ir_login_pending = false;
            return;
        };
        if egui.ir_login_busy() {
            return;
        }
        let result = egui.ir_login_result();
        self.ui.text_input.ir_login_pending = false;
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        match result {
            Some((true, _)) => {
                self.ui.text_input.ir_login_id.clear();
                self.show_left_overlay_toast(text.text("toast-settings-ir-login-ok"));
            }
            Some((false, message)) => {
                let mut args = FluentArgs::new();
                args.set("value", message);
                self.show_left_overlay_toast(text.format("toast-settings-ir-login-failed", &args));
            }
            None => {}
        }
        self.reload_select_items();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::soft_keyboard::SoftKeyboardMode;

    fn source(url: &str) -> DifficultyTableSource {
        DifficultyTableSource { url: url.to_string(), enabled: true }
    }

    #[test]
    fn profile_id_follows_the_create_rule() {
        let existing = vec!["default".to_string(), "Alt".to_string()];
        assert_eq!(check_new_profile_id(" new_1 ", &existing), Ok("new_1".to_string()));
        assert_eq!(check_new_profile_id("  ", &existing), Err(TextRowError::Empty));
        assert_eq!(check_new_profile_id("a/b", &existing), Err(TextRowError::InvalidProfileId));
        assert_eq!(
            check_new_profile_id("ALT", &existing),
            Err(TextRowError::ProfileExists("ALT".to_string())),
            "ids that differ only by case are the same folder on some systems"
        );
    }

    #[test]
    fn profile_name_must_not_be_empty() {
        assert_eq!(check_profile_name("  Taro "), Ok("Taro".to_string()));
        assert_eq!(check_profile_name("   "), Err(TextRowError::Empty));
    }

    #[test]
    fn song_root_must_be_an_existing_folder() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().to_string_lossy().into_owned();
        assert_eq!(check_song_root_path(&format!("  \"{folder}\" ")), Ok(folder.clone()));

        let missing = dir.path().join("missing").to_string_lossy().into_owned();
        assert_eq!(
            check_song_root_path(&missing),
            Err(TextRowError::PathNotFound(missing)),
            "a path that does not exist is refused when confirmed"
        );

        let file = dir.path().join("a.txt");
        std::fs::write(&file, b"x").unwrap();
        let file = file.to_string_lossy().into_owned();
        assert_eq!(check_song_root_path(&file), Err(TextRowError::PathNotDirectory(file)));
        assert_eq!(check_song_root_path(" "), Err(TextRowError::Empty));
    }

    #[test]
    fn table_url_needs_http_host_and_is_not_a_duplicate() {
        let sources = vec![source("https://example.com/table.html")];
        assert_eq!(
            check_table_url(" https://example.org/t.json ", &sources),
            Ok("https://example.org/t.json".to_string())
        );
        assert_eq!(check_table_url("https://", &sources), Err(TextRowError::Empty));
        assert_eq!(
            check_table_url("ftp://example.org/t", &sources),
            Err(TextRowError::InvalidTableUrl)
        );
        assert_eq!(check_table_url("https:///path", &sources), Err(TextRowError::InvalidTableUrl));
        assert_eq!(check_table_url("https://a b/t", &sources), Err(TextRowError::InvalidTableUrl));
        assert_eq!(
            check_table_url("https://example.com/table.html", &sources),
            Err(TextRowError::TableDuplicate("https://example.com/table.html".to_string()))
        );
    }

    #[test]
    fn keyboards_match_each_field() {
        let token =
            settings_text_spec(SettingsActionKind::IrSetToken, "token".into(), "ignored".into());
        assert!(token.masked, "the game token is shown as mask characters");
        assert!(token.initial_text.is_empty(), "a typed token is never put back in the field");
        assert!(!token.allow_space);

        let url = settings_text_spec(SettingsActionKind::TableAdd, "url".into(), String::new());
        assert_eq!(url.initial_text, "https://");
        assert_eq!(url.modes, SoftKeyboardMode::ASCII.to_vec(), "no kana pages for a URL");

        let path =
            settings_text_spec(SettingsActionKind::SongRootAdd, "path".into(), String::new());
        assert!(path.allow_space, "folder names can hold spaces");
        assert_eq!(path.modes, SoftKeyboardMode::ALL.to_vec(), "folder names can hold kana");

        let name =
            settings_text_spec(SettingsActionKind::ProfileRename, "name".into(), "Taro".into());
        assert_eq!(name.initial_text, "Taro");

        let id = settings_text_spec(SettingsActionKind::IrSetId, "id".into(), "player".into());
        assert_eq!(id.initial_text, "player");
        assert!(!id.masked);
    }

    #[test]
    fn only_text_rows_open_the_keyboard() {
        use SettingsActionKind::*;
        for kind in [ProfileCreate, ProfileRename, SongRootAdd, TableAdd, IrSetId, IrSetToken] {
            assert!(kind.is_text_input(), "{kind:?}");
        }
        for kind in [IrLogin, LibraryRescan, FetchEnabledTables, GamepadSwap] {
            assert!(!kind.is_text_input(), "{kind:?}");
        }
    }
}
