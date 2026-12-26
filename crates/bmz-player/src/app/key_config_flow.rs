use super::*;
use crate::config::key_config::{
    CaptureRejection, assign_key_button_slot, clear_key_button_slot, clear_key_mode,
    restore_all_action_defaults, restore_key_mode_to_defaults,
};
use crate::screens::key_config_edit::KeyConfigSnapshot;
use bmz_gameplay::input::backend::DeviceId;

impl WinitApp {
    pub(super) fn capture_egui_key_config_keyboard(&mut self, event: &Stroke) -> bool {
        let Some(egui) = self.ui.egui.as_mut() else {
            return false;
        };
        if !egui.key_config_listening() {
            return false;
        }
        let result = physical_key_name(event.physical_key)
            .map(|control| egui.capture_key_config_keyboard(&control))
            .unwrap_or(EguiKeyConfigInput::Consumed);
        self.apply_egui_key_config_input(result)
    }

    pub(super) fn capture_egui_key_config_button(
        &mut self,
        device: DeviceId,
        control: &str,
        pressed: bool,
        midi: bool,
    ) -> bool {
        let Some(egui) = self.ui.egui.as_mut() else {
            return false;
        };
        let result = if pressed {
            egui.capture_key_config_button(device, control, midi)
        } else if egui.key_config_listening() {
            EguiKeyConfigInput::Consumed
        } else {
            EguiKeyConfigInput::NotHandled
        };
        self.apply_egui_key_config_input(result)
    }

    /// 軸の回転。入力待ちでないときも、回り続けている軸を覚えるために渡す。
    pub(super) fn capture_egui_key_config_axis(&mut self, device: DeviceId, control: &str) -> bool {
        let Some(egui) = self.ui.egui.as_mut() else {
            return false;
        };
        let result = egui.capture_key_config_button(device, control, false);
        self.apply_egui_key_config_input(result)
    }

    /// キーコンフィグの鍵盤の絵を光らせるための押下状態。画面の操作とは別に記録する。
    pub(super) fn observe_key_config_input(&mut self, event: &ControlInputEvent) {
        let slots = self.input.gamepad_slots;
        if let (Some(egui), Some(control)) = (self.ui.egui.as_mut(), event.physical.as_ref()) {
            let player = slots.player_for_device(event.device);
            egui.observe_key_config_input(event.device, control.clone(), event.pressed, player);
        }
    }

    fn apply_egui_key_config_input(&mut self, input: EguiKeyConfigInput) -> bool {
        match input {
            EguiKeyConfigInput::NotHandled => false,
            EguiKeyConfigInput::Consumed => true,
            EguiKeyConfigInput::Rejected(rejection) => {
                self.show_egui_key_config_rejection(rejection);
                true
            }
            EguiKeyConfigInput::Action(action) => {
                self.apply_egui_key_config_action(action);
                true
            }
        }
    }

    pub(super) fn apply_egui_key_config_action(&mut self, action: EguiKeyConfigAction) {
        let key_mode = match &action {
            EguiKeyConfigAction::Assign { slot, .. } | EguiKeyConfigAction::Clear { slot } => {
                slot.key_mode
            }
            EguiKeyConfigAction::ToggleEightKeyHispeed { .. } => KeyMode::K8,
            EguiKeyConfigAction::RestoreKeyMode { key_mode }
            | EguiKeyConfigAction::ClearKeyMode { key_mode } => *key_mode,
            EguiKeyConfigAction::RestoreActions => KeyMode::K7,
        };
        let snapshot = KeyConfigSnapshot::capture(key_mode, &self.boot.profile_config);
        let input = &mut self.boot.profile_config.input;
        let result = match action {
            EguiKeyConfigAction::Assign { slot, key } => {
                assign_key_button_slot(input, key_mode, slot.button, slot.index, &key)
            }
            EguiKeyConfigAction::Clear { slot } => {
                clear_key_button_slot(input, key_mode, slot.button, slot.index)
            }
            EguiKeyConfigAction::ToggleEightKeyHispeed { entry_id } => {
                if !crate::config::settings_registry::adjust_settings_value(
                    &mut self.boot.profile_config,
                    entry_id,
                    1,
                ) {
                    return;
                }
                Ok(())
            }
            EguiKeyConfigAction::RestoreKeyMode { .. } => {
                restore_key_mode_to_defaults(input, key_mode);
                Ok(())
            }
            EguiKeyConfigAction::ClearKeyMode { .. } => {
                clear_key_mode(input, key_mode);
                Ok(())
            }
            EguiKeyConfigAction::RestoreActions => {
                restore_all_action_defaults(input);
                Ok(())
            }
        };
        if let Err(error) = result {
            tracing::warn!(%error, ?key_mode, "failed to apply egui key binding");
            snapshot.restore(&mut self.boot.profile_config);
            self.set_egui_key_config_status(false);
            return;
        }
        // 空の枠を空にした場合などは、何も保存しない。
        if snapshot.is_unchanged(&self.boot.profile_config) {
            return;
        }

        if self.persist_key_config_change(&snapshot) {
            self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            self.set_egui_key_config_status(true);
            tracing::info!(?key_mode, "egui key config saved");
        } else {
            self.set_egui_key_config_status(false);
            tracing::error!(?key_mode, "failed to save egui key config");
        }
    }

    /// 選んでいる割り当て行を既定へ戻す（クイックメニュー）。
    pub(super) fn restore_selected_key_binding(&mut self) {
        self.change_selected_key_binding(|input, key_mode, target| {
            crate::config::key_config::restore_play_binding_default(input, key_mode, target)
        });
    }

    /// 選んでいる割り当て行を解除する（クイックメニュー）。
    pub(super) fn clear_selected_key_binding(&mut self) {
        self.change_selected_key_binding(|input, key_mode, target| {
            clear_play_binding(input, key_mode, target)
        });
    }

    fn change_selected_key_binding(
        &mut self,
        change: impl FnOnce(
            &mut crate::config::profile_config::ProfileInputConfig,
            KeyMode,
            KeyBindingTarget,
        ) -> Result<(), crate::config::play_input::InheritError>,
    ) {
        let Some(SelectItem::KeyBinding(row)) =
            self.select.select_items.get(self.select.selected_index)
        else {
            return;
        };
        let (key_mode, target) = (row.key_mode, row.target);
        let snapshot = KeyConfigSnapshot::capture(key_mode, &self.boot.profile_config);
        if let Err(error) = change(&mut self.boot.profile_config.input, key_mode, target) {
            tracing::warn!(%error, ?key_mode, ?target, "failed to change key binding");
            snapshot.restore(&mut self.boot.profile_config);
            return;
        }
        if self.persist_key_config_change(&snapshot) {
            self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            tracing::info!(?key_mode, ?target, "key binding changed from quick menu");
        }
    }

    pub(super) fn persist_key_config_change(&mut self, snapshot: &KeyConfigSnapshot) -> bool {
        let previous_updated_at = self.boot.profile_config.updated_at;
        self.boot.profile_config.updated_at = now_unix_seconds();
        if let Err(error) = self.save_profile_config_now() {
            tracing::error!(%error, "failed to save key config");
            snapshot.restore(&mut self.boot.profile_config);
            self.boot.profile_config.updated_at = previous_updated_at;
            return false;
        }

        self.cancel_select_ir_battle_hold();
        self.select.select_keys = SceneInputResolver::from_profile(&self.boot.profile_config.input);
        // 押したままの入力元も新しい設定で解決し直し、E1〜E4 の保持状態を揃える。
        self.clear_select_hold();
        self.sync_select_holds_from_pressed_controls();
        self.invalidate_play_preload();
        self.play.play_media_cache = None;
        self.suppress_select_analog_until_idle();
        true
    }

    fn show_egui_key_config_rejection(&mut self, rejection: CaptureRejection) {
        let key = match rejection {
            CaptureRejection::Reserved => "profile-key-config-reserved",
            CaptureRejection::KeyboardOnly => "profile-key-config-hint-keyboard-only",
            CaptureRejection::ControllerOnly => "profile-key-config-hint-controller-only",
        };
        let message = Localizer::new(self.boot.profile_config.ui.locale()).text(key);
        if let Some(egui) = self.ui.egui.as_mut() {
            egui.set_key_config_status(message, true);
        }
        self.request_redraw();
    }

    fn set_egui_key_config_status(&mut self, success: bool) {
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let message = if success {
            text.text("profile-key-config-saved")
        } else {
            text.text("profile-key-config-save-failed")
        };
        if let Some(egui) = self.ui.egui.as_mut() {
            egui.set_key_config_status(message, !success);
        }
        self.request_redraw();
    }
}
