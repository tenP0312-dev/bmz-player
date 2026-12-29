//! Settings folder rows that are not single profile / app config values: lists
//! built from the current state (controllers) and one-shot operations. Each
//! change goes through the same path as the BMZ menu.

use super::*;
use crate::config::app_settings_registry::AppSettingsSection;
use crate::screens::settings_edit::ChoiceEditSession;
use crate::screens::settings_library::{ChangedConfig, SettingsToggle, apply_choice_to_config};
use crate::screens::settings_model::{
    SettingsActionKind, SettingsChoice, SettingsChoiceTarget, SettingsFolderExtras, SettingsPath,
    SkinFolderExtras, in_settings_stack, parse_settings_path,
};
use crate::ui::{ProfileManagerAction, lr2_skin_item_choices};

impl WinitApp {
    /// Confirm on a list or operation row of the settings folder.
    pub(super) fn activate_selected_settings_row(&mut self) {
        let index = self.select.selected_index;
        match self.select.select_items.get(index).cloned() {
            Some(SelectItem::SettingsChoice(row)) => {
                if row.choices.is_empty() {
                    return;
                }
                tracing::info!(target = ?row.target, "settings choice edit started");
                self.select.settings_edit =
                    Some(SelectSettingsEditSession::Choice(ChoiceEditSession::begin(index, row)));
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            }
            Some(SelectItem::SettingsAction(row)) => self.run_settings_action(row.kind),
            _ => {}
        }
    }

    pub(super) fn adjust_settings_choice_edit(&mut self, direction: i32) {
        let Some(SelectSettingsEditSession::Choice(session)) = self.select.settings_edit.as_mut()
        else {
            return;
        };
        if !session.adjust(direction) {
            return;
        }
        let (index, target, current) =
            (session.item_index, session.row.target, session.row.current);
        self.show_settings_choice_draft(index, target, current);
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    /// The row in the list shows the draft value; the edit session keeps its own copy.
    fn show_settings_choice_draft(
        &mut self,
        index: usize,
        target: SettingsChoiceTarget,
        current: usize,
    ) {
        if let Some(SelectItem::SettingsChoice(row)) = self.select.select_items.get_mut(index)
            && row.target == target
        {
            row.current = current;
        }
    }

    pub(super) fn cancel_settings_choice_edit(&mut self, session: ChoiceEditSession) {
        self.show_settings_choice_draft(session.item_index, session.row.target, session.original());
        tracing::info!(target = ?session.row.target, "settings choice edit cancelled");
    }

    pub(super) fn commit_settings_choice_edit(&mut self, session: ChoiceEditSession) {
        let target = session.row.target;
        let Some(choice) = session.changed_choice().cloned() else {
            self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            return;
        };
        if self.apply_settings_choice(target, &choice) {
            self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            tracing::info!(?target, value = %choice.key, "settings choice applied");
        } else {
            self.show_settings_choice_draft(session.item_index, target, session.original());
        }
        self.reload_select_items();
    }

    /// Applies a confirmed choice. Returns false when nothing changed or saving failed.
    fn apply_settings_choice(
        &mut self,
        target: SettingsChoiceTarget,
        choice: &SettingsChoice,
    ) -> bool {
        match target {
            SettingsChoiceTarget::GamepadSlot(_) => {
                let before = self.boot.app_config.input.clone();
                if !apply_settings_choice_to_input(&mut self.boot.app_config.input, target, choice)
                {
                    return false;
                }
                self.save_input_settings_from_folder(before)
            }
            // Same request as the BMZ menu's switch button. The switch runs in the
            // background and returns to the select root when it is ready.
            SettingsChoiceTarget::Profile => {
                if choice.key == self.boot.profile_config.id {
                    return false;
                }
                self.request_profile_change(ProfileManagerAction::Switch(choice.key.clone()));
                true
            }
            SettingsChoiceTarget::Skin(skin_target) => {
                self.set_settings_folder_skin(skin_target, &choice.key)
            }
            SettingsChoiceTarget::SkinItem(skin_target, index) => {
                self.set_settings_folder_skin_item(skin_target, index, &choice.key)
            }
            SettingsChoiceTarget::Toggle(_)
            | SettingsChoiceTarget::SongRootEnabled(_)
            | SettingsChoiceTarget::SongRootRecursive(_)
            | SettingsChoiceTarget::TableEnabled(_)
            | SettingsChoiceTarget::LogLevel
            | SettingsChoiceTarget::ScreenshotSoundVolume
            | SettingsChoiceTarget::ScreenshotFormat
            | SettingsChoiceTarget::IrSendPolicy
            | SettingsChoiceTarget::Judge
            | SettingsChoiceTarget::IrJudge
            | SettingsChoiceTarget::SelectJudge => self.apply_config_choice(target, &choice.key),
        }
    }

    /// Library / IR / system rows: write the config field the BMZ menu edits, save the
    /// file, and run what the menu runs after the same change. Restores on a failed save.
    fn apply_config_choice(&mut self, target: SettingsChoiceTarget, key: &str) -> bool {
        let app_before = self.boot.app_config.clone();
        let ir_before = self.boot.profile_config.ir.clone();
        let judge_target = matches!(
            target,
            SettingsChoiceTarget::Judge
                | SettingsChoiceTarget::IrJudge
                | SettingsChoiceTarget::SelectJudge
        );
        let play_before = judge_target.then(|| self.boot.profile_config.play.clone());
        let score_context_before = SelectScoreContext::from_profile(&self.boot.profile_config);
        let Some(changed) = apply_choice_to_config(
            &mut self.boot.app_config,
            &mut self.boot.profile_config,
            target,
            key,
        ) else {
            return false;
        };
        let saved = match changed {
            ChangedConfig::App => self.save_app_config_now(),
            ChangedConfig::Profile => self.save_profile_config_now(),
        };
        if let Err(error) = saved {
            tracing::error!(%error, ?target, "failed to save settings folder choice");
            self.boot.app_config = app_before;
            self.boot.profile_config.ir = ir_before;
            if let Some(play) = play_before {
                self.boot.profile_config.play = play;
            }
            return false;
        }
        match target {
            SettingsChoiceTarget::SongRootEnabled(_)
            | SettingsChoiceTarget::SongRootRecursive(_) => {
                if let Err(error) = self.publish_song_scope() {
                    tracing::error!(%error, "failed to update library song scope");
                }
                self.invalidate_select_folder_summaries();
            }
            SettingsChoiceTarget::TableEnabled(_) => {
                self.invalidate_difficulty_table_memberships();
                self.invalidate_select_folder_summaries();
            }
            SettingsChoiceTarget::Judge
            | SettingsChoiceTarget::IrJudge
            | SettingsChoiceTarget::SelectJudge => {
                self.invalidate_play_preload();
                // BMZ メニューと同じく、選曲画面の成績の見え方を判定に合わせる。
                self.sync_changed_select_score_context(score_context_before);
            }
            SettingsChoiceTarget::Toggle(
                SettingsToggle::DiscordEnabled | SettingsToggle::DiscordSongDetails,
            ) => self.sync_discord_presence_config(),
            _ => {}
        }
        true
    }

    fn save_input_settings_from_folder(&mut self, before: GlobalInputConfig) -> bool {
        if let Err(error) = self.save_app_config_now() {
            tracing::error!(%error, "failed to save input settings");
            self.boot.app_config.input = before;
            return false;
        }
        if let Some(window) = self.window.clone() {
            self.apply_egui_input_config(&window, &before);
        }
        true
    }

    pub(super) fn run_settings_action(&mut self, kind: SettingsActionKind) {
        tracing::info!(?kind, "settings action");
        match kind {
            SettingsActionKind::GamepadAutoAssign
            | SettingsActionKind::GamepadSwap
            | SettingsActionKind::GamepadClearAssignment => {}
            SettingsActionKind::LibraryRescan | SettingsActionKind::LibraryReparseAll => {
                // Same requests as the BMZ menu's rescan buttons.
                self.load_songs_and_reload(kind == SettingsActionKind::LibraryReparseAll);
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
                return;
            }
            SettingsActionKind::LibraryScanCancel => {
                self.cancel_song_scan();
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
                return;
            }
            SettingsActionKind::FetchEnabledTables => {
                let urls: Vec<String> = enabled_table_urls(&self.boot.app_config);
                self.spawn_table_fetches(urls, "settings folder table fetch".to_string());
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
                return;
            }
            SettingsActionKind::ProfileCreate
            | SettingsActionKind::ProfileRename
            | SettingsActionKind::SongRootAdd
            | SettingsActionKind::TableAdd
            | SettingsActionKind::IrSetId
            | SettingsActionKind::IrSetPassword
            | SettingsActionKind::IrRegName
            | SettingsActionKind::IrRegPassword
            | SettingsActionKind::IrRegConfirm => {
                self.open_settings_text_input(kind);
                return;
            }
            SettingsActionKind::IrRegTerms => {
                self.run_ir_register_terms();
                return;
            }
            SettingsActionKind::IrRegAgree => {
                self.run_ir_register_agree();
                return;
            }
            SettingsActionKind::IrRegSubmit => {
                self.start_settings_ir_register();
                return;
            }
            SettingsActionKind::IrLogin => {
                self.start_settings_ir_login();
                return;
            }
            SettingsActionKind::IrOpenSite => {
                let url = crate::ir::bms_ir::BMS_IR_DEFAULT_BASE_URL.to_string();
                self.open_url_from_window(url, |app, result| {
                    if let Err(error) = result {
                        tracing::warn!(%error, "failed to open the BMS-IR site");
                        let text = Localizer::new(app.boot.profile_config.ui.locale());
                        app.show_left_overlay_toast(text.text("toast-primary-ir-open-failed"));
                    }
                });
                return;
            }
            SettingsActionKind::OpenDataMigration => {
                if let Some(egui) = self.ui.egui.as_mut() {
                    egui.open_data_migration();
                }
                self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
                return;
            }
        }
        let connected: Vec<String> = self
            .gamepad
            .as_ref()
            .map(|gamepad| gamepad.connected_gamepads())
            .unwrap_or_default()
            .into_iter()
            .filter(|pad| pad.is_connected)
            .map(|pad| pad.stable_id)
            .collect();
        let before = self.boot.app_config.input.clone();
        apply_gamepad_assignment_action(&mut self.boot.app_config.input, kind, &connected);
        if !self.save_input_settings_from_folder(before) {
            return;
        }
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
        self.reload_select_items();
    }

    /// Effects of a confirmed `config.toml` edit beyond saving it.
    pub(super) fn apply_committed_app_setting(&mut self, session: &AppSettingsEditSession) {
        match session.entry_id.section() {
            AppSettingsSection::Video => {
                if let Some(window) = self.window.clone() {
                    self.apply_egui_video_config(&window);
                }
            }
            AppSettingsSection::Input => {
                if let (Some(before), Some(window)) =
                    (session.input_baseline().cloned(), self.window.clone())
                {
                    self.apply_egui_input_config(&window, &before);
                }
            }
            AppSettingsSection::Select => {
                // Same as a change from the BMZ menu.
                if session.select_baseline().is_some_and(|before| {
                    before.experimental_detail_options
                        != self.boot.app_config.select.experimental_detail_options
                }) {
                    self.cancel_select_option_session();
                    self.reload_skins(SkinReloadRequest { select: true, ..Default::default() });
                }
            }
            AppSettingsSection::Audio => {}
        }
    }

    /// Lists the settings folder rows need, for the folder the list action shows.
    pub(in crate::app) fn settings_folder_extras(
        &self,
        action: &SelectListAction,
    ) -> SettingsFolderExtras {
        let stack = &self.select.folder_stack;
        let entering_settings = matches!(
            action,
            SelectListAction::Enter(path) if in_settings_stack(std::slice::from_ref(path))
        );
        if !entering_settings && !in_settings_stack(stack) {
            return SettingsFolderExtras::default();
        }
        // The folder the list will show.
        let shown = match action {
            SelectListAction::Enter(path) => Some(path.as_str()),
            SelectListAction::Exit => {
                stack.len().checked_sub(2).and_then(|index| stack.get(index)).map(String::as_str)
            }
            _ => stack.last().map(String::as_str),
        };
        let gamepads = self
            .gamepad
            .as_ref()
            .map(|gamepad| gamepad.connected_gamepads())
            .unwrap_or_default()
            .into_iter()
            .map(|pad| (pad.stable_id, format!("#{} {}", pad.backend_id, pad.name)))
            .collect();
        let mut extras = SettingsFolderExtras {
            gamepads,
            ir_login_id: self.ui.text_input.ir_login_id.clone(),
            ir_password_typed: !self.ui.text_input.ir_login_password.is_empty(),
            ir_login_rejected: crate::ir::login_rejection::profile_rejected(
                &self.boot.profile_config.ir,
                &self.boot.profile_paths.root_dir,
            ),
            ir_register: self
                .ui
                .egui
                .as_ref()
                .map(|egui| egui.ir_register_snapshot(self.boot.profile_config.ui.locale()))
                .unwrap_or_default(),
            ..Default::default()
        };
        match shown.and_then(parse_settings_path) {
            Some(SettingsPath::Profile) => extras.profiles = self.settings_folder_profiles(),
            Some(SettingsPath::LibraryTables) => {
                extras.table_names = self
                    .select
                    .difficulty_tables
                    .iter()
                    .filter(|table| !table.name.trim().is_empty())
                    .map(|table| (table.source_url.clone(), table.name.clone()))
                    .collect();
            }
            Some(SettingsPath::SkinSlot(target)) => {
                extras.skin = Some(self.settings_folder_skin(target));
            }
            _ => {}
        }
        extras
    }

    fn settings_folder_profiles(&self) -> Vec<(String, String)> {
        match crate::profile_cmd::profile_summaries(&self.boot.app_paths) {
            Ok(profiles) => profiles
                .into_iter()
                .map(|profile| {
                    (profile.id.clone(), format!("{} ({})", profile.display_name, profile.id))
                })
                .collect(),
            Err(error) => {
                tracing::warn!(%error, "failed to list profiles for the settings folder");
                Vec::new()
            }
        }
    }

    /// The installed skins and the customize rows of the skin now selected for `target`.
    fn settings_folder_skin(&self, target: crate::ui::Lr2SkinTarget) -> SkinFolderExtras {
        let locale = self.boot.profile_config.ui.locale();
        let skin = &self.boot.profile_config.skin;
        let (path, options) = target.settings_key(skin);
        let defs = skin_defs_from_path(
            &self.boot.app_paths,
            skin,
            &path,
            target.is_play(),
            Some(&options),
        );
        SkinFolderExtras {
            target,
            skins: target.skin_choices(skin, self.skin.skin_catalog.get(), Localizer::new(locale)),
            items: lr2_skin_item_choices(
                target,
                &defs,
                skin,
                &self.boot.app_paths,
                Localizer::new(locale),
            ),
        }
    }
}

/// URLs of the enabled difficulty tables, in list order.
fn enabled_table_urls(config: &crate::config::app_config::AppConfig) -> Vec<String> {
    config
        .tables
        .sources
        .iter()
        .filter(|source| source.enabled)
        .map(|source| source.url.clone())
        .collect()
}

/// Writes a confirmed choice into the input config, the same fields the BMZ menu
/// edits. Returns false when nothing changed.
pub(super) fn apply_settings_choice_to_input(
    input: &mut GlobalInputConfig,
    target: SettingsChoiceTarget,
    choice: &SettingsChoice,
) -> bool {
    match target {
        SettingsChoiceTarget::GamepadSlot(slot) if slot < 2 => {
            let device = (!choice.key.is_empty()).then(|| choice.key.clone());
            if input.gamepad_slot_device_ids[slot] == device {
                return false;
            }
            input.gamepad_slot_device_ids[slot] = device;
            input.gamepad_slot_gilrs_ids[slot] = None;
            true
        }
        _ => false,
    }
}

/// Same changes as the BMZ menu's controller assignment buttons.
pub(super) fn apply_gamepad_assignment_action(
    input: &mut GlobalInputConfig,
    kind: SettingsActionKind,
    connected: &[String],
) {
    match kind {
        SettingsActionKind::GamepadAutoAssign => {
            input.gamepad_slot_device_ids[0] = connected.first().cloned();
            input.gamepad_slot_device_ids[1] = connected.get(1).cloned();
            input.gamepad_slot_gilrs_ids = [None, None];
        }
        SettingsActionKind::GamepadSwap => {
            input.gamepad_slot_device_ids.swap(0, 1);
            input.gamepad_slot_gilrs_ids.swap(0, 1);
        }
        SettingsActionKind::GamepadClearAssignment => {
            input.gamepad_slot_device_ids = [None, None];
            input.gamepad_slot_gilrs_ids = [None, None];
        }
        // Handled in `run_settings_action`.
        SettingsActionKind::LibraryRescan
        | SettingsActionKind::LibraryReparseAll
        | SettingsActionKind::LibraryScanCancel
        | SettingsActionKind::FetchEnabledTables
        | SettingsActionKind::OpenDataMigration
        | SettingsActionKind::ProfileCreate
        | SettingsActionKind::ProfileRename
        | SettingsActionKind::SongRootAdd
        | SettingsActionKind::TableAdd
        | SettingsActionKind::IrSetId
        | SettingsActionKind::IrSetPassword
        | SettingsActionKind::IrLogin
        | SettingsActionKind::IrOpenSite
        | SettingsActionKind::IrRegName
        | SettingsActionKind::IrRegPassword
        | SettingsActionKind::IrRegConfirm
        | SettingsActionKind::IrRegTerms
        | SettingsActionKind::IrRegAgree
        | SettingsActionKind::IrRegSubmit => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_assignment_matches_the_menu_buttons() {
        let mut input = crate::config::app_config::AppConfig::default().input;
        input.gamepad_slot_gilrs_ids = [Some(3), Some(4)];
        let connected = vec!["pad-a".to_string(), "pad-b".to_string()];

        // Choosing a device clears the legacy id of that slot only.
        assert!(apply_settings_choice_to_input(
            &mut input,
            SettingsChoiceTarget::GamepadSlot(1),
            &SettingsChoice::new("pad-a", "A"),
        ));
        assert_eq!(input.gamepad_slot_device_ids, [None, Some("pad-a".to_string())]);
        assert_eq!(input.gamepad_slot_gilrs_ids, [Some(3), None]);
        assert!(
            !apply_settings_choice_to_input(
                &mut input,
                SettingsChoiceTarget::GamepadSlot(1),
                &SettingsChoice::new("pad-a", "A"),
            ),
            "the same device is not a change"
        );

        apply_gamepad_assignment_action(&mut input, SettingsActionKind::GamepadSwap, &[]);
        assert_eq!(input.gamepad_slot_device_ids, [Some("pad-a".to_string()), None]);
        assert_eq!(input.gamepad_slot_gilrs_ids, [None, Some(3)]);

        apply_gamepad_assignment_action(
            &mut input,
            SettingsActionKind::GamepadAutoAssign,
            &connected,
        );
        assert_eq!(
            input.gamepad_slot_device_ids,
            [Some("pad-a".to_string()), Some("pad-b".to_string())]
        );
        assert_eq!(input.gamepad_slot_gilrs_ids, [None, None]);

        apply_gamepad_assignment_action(
            &mut input,
            SettingsActionKind::GamepadClearAssignment,
            &[],
        );
        assert_eq!(input.gamepad_slot_device_ids, [None, None]);

        // An empty key is "auto order".
        input.gamepad_slot_device_ids[0] = Some("pad-a".into());
        assert!(apply_settings_choice_to_input(
            &mut input,
            SettingsChoiceTarget::GamepadSlot(0),
            &SettingsChoice::new("", "AUTO"),
        ));
        assert_eq!(input.gamepad_slot_device_ids[0], None);
    }
}
