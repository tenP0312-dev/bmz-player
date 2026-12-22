//! クイックメニュー（E4 短押しで開く）。
//!
//! E4の短押し・長押し・同時押しの判定は [`super::system_button`] が行い、
//! 短押しを受けたときにここで開く。表示はアプリが動かす egui の重ね表示（`quick_menu_ui`）で、
//! 操作はコントローラー入力だけで行う（egui にパッド入力は足さない）。
//!
//! - 皿: カーソル移動（端では反対の端へ回り込む）
//! - 奇数鍵（KEY1 / 3 / 5 / 7）: 実行
//! - 偶数鍵・E2・E4: 閉じる（確認ページでは前のページへ戻る）
//! - BMZ メニュー表示中のE4短押し: BMZ メニューを閉じる

use super::system_button::{SystemButtonScreen, SystemInput, classify_system_input};
use super::*;

mod menu;
mod registry;
#[cfg(test)]
mod tests;

pub(super) use menu::{QuickMenu, QuickMenuCommand, QuickMenuInput, QuickMenuPage};
pub(super) use registry::{
    QuickMenuAction, QuickMenuContext, ViewerWaitingAction, quick_menu_shortcuts,
    shortcut_action_for,
};

pub(super) use menu::AnalogStepper;

/// クイックメニューの表示状態。
#[derive(Debug, Default)]
pub(super) struct QuickMenuRuntime {
    pub(super) menu: Option<QuickMenu>,
    menu_analog: AnalogStepper,
}

impl QuickMenuRuntime {
    pub(super) fn is_open(&self) -> bool {
        self.menu.is_some()
    }
}

/// メニュー表示中の入力。皿で選び、奇数鍵で実行、偶数鍵・E2・E4で閉じる。
pub(super) fn quick_menu_input_for(input: SystemInput) -> Option<QuickMenuInput> {
    match input {
        SystemInput::ScratchUp => Some(QuickMenuInput::Up),
        SystemInput::ScratchDown => Some(QuickMenuInput::Down),
        SystemInput::Key(
            bmz_core::lane::Lane::Key1
            | bmz_core::lane::Lane::Key3
            | bmz_core::lane::Lane::Key5
            | bmz_core::lane::Lane::Key7,
        ) => Some(QuickMenuInput::Run),
        SystemInput::Key(_) | SystemInput::E2 | SystemInput::E4 => Some(QuickMenuInput::Close),
        SystemInput::E1 | SystemInput::E3 | SystemInput::Other => None,
    }
}

/// キーボードの入力をメニュー操作へ変える。矢印の上・左を「上」、下・右を「下」とし、
/// Enter・Space で実行、Escape で閉じる。皿・鍵盤・E2・E4 の決まりはコントローラーと同じ。
pub(super) fn quick_menu_keyboard_input(
    standard: Option<StandardKey>,
    system: SystemInput,
) -> Option<QuickMenuInput> {
    match standard {
        Some(StandardKey::ArrowUp | StandardKey::ArrowLeft) => Some(QuickMenuInput::Up),
        Some(StandardKey::ArrowDown | StandardKey::ArrowRight) => Some(QuickMenuInput::Down),
        Some(StandardKey::Enter | StandardKey::Space) => Some(QuickMenuInput::Run),
        Some(StandardKey::Escape) => Some(QuickMenuInput::Close),
        _ => quick_menu_input_for(system),
    }
}

pub(super) fn shortcut_label(lane: bmz_core::lane::Lane) -> String {
    format!("E4+KEY{}", lane as u8)
}

impl WinitApp {
    /// E4短押しの入口。BMZ メニュー表示中は閉じ、そうでなければクイックメニューを開く。
    pub(super) fn on_system_button_tap(&mut self, screen: SystemButtonScreen) {
        if let Some(egui) = self.ui.egui.as_mut()
            && egui.is_menu_visible()
        {
            egui.close_menu();
            self.update_select_option_panel();
            return;
        }
        let blocked = match screen {
            SystemButtonScreen::SettingsFolder => {
                self.select.settings_edit.is_some() || self.select.key_config_edit.is_some()
            }
            SystemButtonScreen::Result => self.result.result_exit.is_some(),
            SystemButtonScreen::Select
            | SystemButtonScreen::ViewerWaiting
            | SystemButtonScreen::ModeSelect => false,
        };
        if blocked {
            return;
        }
        let context = QuickMenuContext {
            key_binding_row: matches!(
                self.select.select_items.get(self.select.selected_index),
                Some(SelectItem::KeyBinding(_))
            ),
        };
        let Some(menu) = QuickMenu::open(screen, context) else {
            return;
        };
        self.ui.quick_menu.menu = Some(menu);
        self.ui.quick_menu.menu_analog.reset();
        // 開く前に動いていた一覧の長押し移動・回転量を止める。
        self.clear_select_hold();
        self.reset_select_analog_scroll();
        self.sync_select_holds_from_pressed_controls();
        self.play_system_sound(crate::system_sound::SoundType::OptionOpen);
        tracing::info!(?screen, "quick menu opened");
    }

    /// クイックメニューを開いている間のキーボード入力。処理したら true（ほかの画面へ流さない）。
    /// Escape は、確認ページでもメニュー全体を閉じる。
    pub(super) fn route_quick_menu_keyboard(&mut self, event: &Stroke) -> bool {
        if !self.ui.quick_menu.is_open() {
            return false;
        }
        if event.state != ElementState::Pressed {
            return true;
        }
        let control_event = ControlInputEvent::keyboard(event);
        self.input.track_control(&control_event);
        let input = self.resolve_control_event(control_event);
        let standard = input.scene().standard();
        if standard == Some(StandardKey::Escape) {
            if !event.repeat {
                self.close_quick_menu(true);
            }
            return true;
        }
        let system = classify_system_input(input.scene());
        if let Some(menu_input) = quick_menu_keyboard_input(standard, system) {
            // 長押しの繰り返しは、カーソル移動だけ受け付ける。
            if !event.repeat || matches!(menu_input, QuickMenuInput::Up | QuickMenuInput::Down) {
                self.apply_quick_menu_input(menu_input);
            }
        }
        true
    }

    /// E4 hold + KEY の近道。
    pub(super) fn run_quick_menu_shortcut(
        &mut self,
        screen: SystemButtonScreen,
        lane: bmz_core::lane::Lane,
    ) {
        if let Some(action) = shortcut_action_for(quick_menu_shortcuts(screen), lane) {
            self.execute_quick_menu_action(action);
        }
    }

    pub(super) fn apply_quick_menu_input(&mut self, input: QuickMenuInput) {
        let Some(menu) = self.ui.quick_menu.menu.as_mut() else {
            return;
        };
        match menu.handle(input) {
            QuickMenuCommand::None => {}
            QuickMenuCommand::Moved => {
                self.play_system_sound(crate::system_sound::SoundType::Scratch);
            }
            QuickMenuCommand::Close => self.close_quick_menu(true),
            QuickMenuCommand::Execute(action) => {
                self.close_quick_menu(false);
                tracing::info!(?action, "quick menu action");
                self.execute_quick_menu_action(action);
            }
        }
    }

    pub(super) fn close_quick_menu(&mut self, play_sound: bool) {
        if self.ui.quick_menu.menu.take().is_none() {
            return;
        }
        self.ui.quick_menu.menu_analog.reset();
        // 開いている間は止めていたE1〜E3の保持状態を、今の物理状態へ戻す。
        self.sync_select_holds_from_pressed_controls();
        if play_sound {
            self.play_system_sound(crate::system_sound::SoundType::OptionClose);
        }
    }

    /// クイックメニュー項目・近道の操作を実行する。
    pub(super) fn execute_quick_menu_action(&mut self, action: QuickMenuAction) {
        match action {
            QuickMenuAction::Select(select_action) => {
                self.apply_select_action(select_action, None);
            }
            QuickMenuAction::OpenBmzMenu => {
                if let Some(egui) = self.ui.egui.as_mut() {
                    egui.open_advanced_settings();
                }
                self.update_select_option_panel();
                self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
            }
            QuickMenuAction::OpenModeSelect => self.return_to_mode_select(),
            QuickMenuAction::Result(shortcut) => self.run_result_shortcut(shortcut),
            QuickMenuAction::Viewer(action) => self.run_viewer_waiting_action(action),
            QuickMenuAction::OpenSearch => self.open_select_search_input(),
            QuickMenuAction::ConfirmExit => {
                tracing::info!("exit requested from quick menu");
                // ルートでEscapeを長押しした場合と同じ終了経路（選曲・オプションパネルなし）。
                self.select.select_exit_requested = true;
                self.select.exit_confirmed = true;
            }
            QuickMenuAction::RestoreKeyBindingDefault => self.restore_selected_key_binding(),
            QuickMenuAction::ClearKeyBinding => self.clear_selected_key_binding(),
            // QuickMenu がページを切り替える。
            QuickMenuAction::RequestExit | QuickMenuAction::CancelExit => {}
        }
    }

    /// アナログ皿のtick。メニュー表示中はカーソル移動に使う。処理したら true。
    pub(super) fn route_quick_menu_axis_ticks(
        &mut self,
        device: DeviceId,
        axis: &str,
        ticks: i32,
    ) -> bool {
        if !self.ui.quick_menu.is_open() {
            return false;
        }
        let Some(delta) = self.resolve_gamepad_axis_tick(device, axis, ticks).scene_scroll else {
            return true;
        };
        let ticks_per_scroll = self.boot.profile_config.input.analog_ticks_per_scroll.max(1) as i32;
        let idle_after = Duration::from_millis(SELECT_ANALOG_SCROLL_TOLERANCE_MS);
        let steps = self.ui.quick_menu.menu_analog.push(
            delta,
            Instant::now(),
            ticks_per_scroll,
            idle_after,
        );
        if self.ui.quick_menu.menu.as_mut().is_some_and(|menu| menu.move_cursor(steps)) {
            self.play_system_sound(crate::system_sound::SoundType::Scratch);
        }
        true
    }

    /// 画面が変わった・使えなくなったときにメニューを閉じる。
    pub(super) fn close_quick_menu_if_screen_changed(&mut self) {
        let Some(open_screen) = self.ui.quick_menu.menu.as_ref().map(QuickMenu::screen) else {
            return;
        };
        if self.system_button_screen() != Some(open_screen) {
            self.close_quick_menu(false);
        }
    }

    /// egui へ渡すクイックメニューの表示内容。
    pub(super) fn quick_menu_panel(&self) -> Option<crate::quick_menu_ui::QuickMenuPanel> {
        let menu = self.ui.quick_menu.menu.as_ref()?;
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let title = text.text(match menu.page() {
            QuickMenuPage::Main => "quick-menu-title",
            QuickMenuPage::ConfirmExit => "quick-menu-exit-title",
        });
        let items = menu
            .items()
            .into_iter()
            .map(|item| crate::quick_menu_ui::QuickMenuPanelItem {
                label: text.text(item.label_key),
                shortcut: item.shortcut.map(shortcut_label),
            })
            .collect();
        Some(crate::quick_menu_ui::QuickMenuPanel {
            title,
            items,
            cursor: menu.cursor(),
            hint: text.text("quick-menu-hint"),
        })
    }
}
