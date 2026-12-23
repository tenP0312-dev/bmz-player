//! E4「システムボタン」（コントローラーだけで操作するための土台）。
//!
//! 選曲・設定フォルダ・リザルト・Viewer待機で、ゲームパッドのE4を次のように扱う。
//! - 短押し: クイックメニューを開く。BMZ メニュー表示中は閉じる（[`WinitApp::on_system_button_tap`]、`quick_menu`）。
//! - E4 hold + E3: スクリーンショット。
//! - E4 hold + 皿: 選曲のページ移動（1回の回転で1ページ）。
//! - E4 hold + KEY1〜7: 画面ごとの近道（`quick_menu::registry` の近道表。選曲とリザルトにある）。
//!
//! E4 hold 中はE1〜E3の「押している」を報告しない（`reconcile_select_holds_from_pressed_controls`）。
//! 決定画面・READY・プレイ・プラクティスでは動かさない。プレイ中のE4はE1と同じ操作のまま。
//! 判定はゲームパッド経路（`route_gamepad_button_event`）で行うため全backendに効く。
//! キーボードのE4（既定は R）と、E4を割り当てていない場合は、従来どおり動く。

use super::quick_menu::{QuickMenuInput, quick_menu_input_for};
use super::*;

mod flick;
mod layer;
mod listen;
#[cfg(test)]
mod tests;

use flick::FlickDetector;
pub(super) use layer::{LayerEvent, SystemButtonLayer, SystemInput};
use listen::{ListenE4Hold, ListenE4Outcome};

/// E4をシステムボタンとして扱う画面。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SystemButtonScreen {
    Select,
    SettingsFolder,
    /// タイトルの次のモード選択。タイトルでは動かさない。
    ModeSelect,
    Result,
    ViewerWaiting,
}

/// E4レイヤーと、E4 hold + 皿の回転量。
#[derive(Debug, Default)]
pub(super) struct SystemButtonRuntime {
    layer: SystemButtonLayer,
    /// E4を押し始めた画面。押している間に画面が変わったら短押しにしない。
    press_screen: Option<SystemButtonScreen>,
    page_flick: FlickDetector,
    /// キーコンフィグの入力待ち中に押している、E4に割り当て済みのボタン。
    listen_hold: Option<ListenE4Hold>,
}

impl SystemButtonRuntime {
    pub(super) fn held(&self) -> bool {
        self.layer.held()
    }

    /// 押下状態を捨てる。押していたなら true。
    pub(super) fn reset(&mut self) -> bool {
        let was_held = self.layer.held();
        self.layer.reset();
        self.press_screen = None;
        self.page_flick.reset();
        self.listen_hold = None;
        was_held
    }
}

/// 解決済みの入力を、E4レイヤーから見た種類へ分類する。
pub(super) fn classify_system_input(control: &ResolvedControl) -> SystemInput {
    match control.e_action() {
        Some(InputActionConfig::E4) => return SystemInput::E4,
        Some(InputActionConfig::E3) => return SystemInput::E3,
        Some(InputActionConfig::E2) => return SystemInput::E2,
        Some(InputActionConfig::E1) => return SystemInput::E1,
        _ => {}
    }
    if control.is_scratch_up() {
        return SystemInput::ScratchUp;
    }
    if control.is_scratch_down() {
        return SystemInput::ScratchDown;
    }
    control.ui_lane().map_or(SystemInput::Other, SystemInput::Key)
}

/// E4 hold 中は、E1〜E3の保持状態を報告しない（E4自身は残す）。
pub(super) fn suppress_e_holds_while_system_button(
    system_button_held: bool,
    (start_held, select_held, mut e_action_holds): (bool, bool, HashSet<InputActionConfig>),
) -> (bool, bool, HashSet<InputActionConfig>) {
    if !system_button_held {
        return (start_held, select_held, e_action_holds);
    }
    e_action_holds.retain(|action| *action == InputActionConfig::E4);
    (false, false, e_action_holds)
}

/// 画面の状態からE4の動く画面を決める。決定・プレイ・プラクティス・READYなどでは `None`。
pub(super) fn system_button_screen_for(
    state: &AppViewState,
    viewer_waiting: bool,
    in_settings: bool,
    practice_or_ending: bool,
) -> Option<SystemButtonScreen> {
    if viewer_waiting {
        return Some(SystemButtonScreen::ViewerWaiting);
    }
    if practice_or_ending {
        return None;
    }
    match state {
        AppViewState::Select if in_settings => Some(SystemButtonScreen::SettingsFolder),
        AppViewState::Select => Some(SystemButtonScreen::Select),
        AppViewState::Result => Some(SystemButtonScreen::Result),
        AppViewState::ModeSelect => Some(SystemButtonScreen::ModeSelect),
        AppViewState::Title | AppViewState::Decide | AppViewState::Play => None,
    }
}

impl WinitApp {
    pub(super) fn system_button_screen(&self) -> Option<SystemButtonScreen> {
        if self.jobs.profile_change.is_some()
            || self.ui.egui.as_ref().is_some_and(|ui| ui.blocks_game_input(false))
        {
            return None;
        }
        system_button_screen_for(
            &self.view_state(),
            self.viewer_waiting,
            in_settings_stack(&self.select.folder_stack),
            self.play.practice_session.is_some() || self.play.play_ending.is_some(),
        )
    }

    /// E4を押したときの保持状態（E1〜E3の抑止）をすぐ反映する。
    fn refresh_system_button_holds(&mut self) {
        self.sync_select_holds_from_pressed_controls();
        self.sync_viewer_wait_exit_holds();
    }

    /// ゲームパッドのボタン入力をE4レイヤーで処理する。true なら通常の経路へ渡さない。
    pub(super) fn route_system_button(&mut self, input: &ResolvedInput) -> bool {
        if !input.is_controller() {
            return false;
        }
        let Some(screen) = self.system_button_screen() else {
            self.reset_system_button();
            return false;
        };
        let system_input = classify_system_input(input.scene());
        let now = Instant::now();
        self.close_quick_menu_if_screen_changed();

        if !input.pressed() {
            let layer_event = self.input.system_button.layer.release(system_input, now);
            if system_input != SystemInput::E4 || layer_event == LayerEvent::Pass {
                return false;
            }
            let press_screen = self.input.system_button.press_screen.take();
            self.input.system_button.page_flick.reset();
            self.refresh_system_button_holds();
            if layer_event == LayerEvent::Tap && press_screen == Some(screen) {
                self.on_system_button_tap(screen);
            }
            return true;
        }

        if self.ui.quick_menu.is_open() {
            if system_input == SystemInput::E4 {
                // 閉じたE4を離しても開き直さない。押している間の E4 + E3 などは使える。
                self.begin_system_button_hold(screen, now, true);
            }
            // アナログ皿の合成ボタンは回転量（route_quick_menu_axis_ticks）で動かす。
            let menu_input = quick_menu_input_for(system_input).filter(|menu_input| {
                !(input.uses_analog_scroll()
                    && matches!(menu_input, QuickMenuInput::Up | QuickMenuInput::Down))
            });
            if let Some(menu_input) = menu_input {
                self.apply_quick_menu_input(menu_input);
                self.start_quick_menu_hold(menu_input, input.source());
            }
            return true;
        }

        if system_input == SystemInput::E4 {
            // 押した時点で、ほかの入力を押していたら短押しにしない。
            let others_held = self.input.pressed_sources().any(|(device, control)| {
                input
                    .source()
                    .is_none_or(|source| source.device != device || &source.control != control)
            });
            self.begin_system_button_hold(screen, now, others_held);
            return true;
        }
        match self.input.system_button.layer.press(system_input, now, false) {
            LayerEvent::Pass => false,
            LayerEvent::Chord(chord) => {
                self.handle_system_button_chord(screen, chord, input);
                true
            }
            LayerEvent::Swallow | LayerEvent::E4Down | LayerEvent::Tap | LayerEvent::LongHold => {
                true
            }
        }
    }

    /// E4を押し始める。`spent` が true なら短押しにしない。
    fn begin_system_button_hold(&mut self, screen: SystemButtonScreen, now: Instant, spent: bool) {
        let pressed = self.input.system_button.layer.press(SystemInput::E4, now, spent);
        if pressed == LayerEvent::E4Down {
            self.input.system_button.press_screen = Some(screen);
            self.input.system_button.page_flick.reset();
            self.refresh_system_button_holds();
        }
    }

    fn handle_system_button_chord(
        &mut self,
        screen: SystemButtonScreen,
        chord: SystemInput,
        input: &ResolvedInput,
    ) {
        match chord {
            SystemInput::E3 => self.request_manual_screenshot(),
            SystemInput::ScratchUp | SystemInput::ScratchDown => {
                // アナログ皿の合成ボタンは回転量（route_system_axis_ticks）で扱う。
                if screen == SystemButtonScreen::Select && !input.uses_analog_scroll() {
                    let select_move = if chord == SystemInput::ScratchUp {
                        SelectMove::PagePrevious
                    } else {
                        SelectMove::PageNext
                    };
                    self.apply_select_action(SelectAction::Move(select_move), None);
                }
            }
            SystemInput::Key(lane) => self.run_quick_menu_shortcut(screen, lane),
            // E1 / E2 はE4 hold 中は使わない。
            SystemInput::E1 | SystemInput::E2 | SystemInput::E4 | SystemInput::Other => {}
        }
    }

    /// アナログ皿のtick。E4 hold 中は選曲のページ移動に使い、通常の移動へは渡さない。
    pub(super) fn route_system_axis_ticks(
        &mut self,
        device: DeviceId,
        axis: &str,
        ticks: i32,
    ) -> bool {
        if self.route_daily_result_axis_ticks(device, axis, ticks) {
            return true;
        }
        if self.route_quick_menu_axis_ticks(device, axis, ticks) {
            return true;
        }
        if self.route_front_axis_ticks(device, axis, ticks) {
            return true;
        }
        if !self.input.system_button.held() {
            return false;
        }
        let Some(screen) = self.system_button_screen() else {
            return false;
        };
        self.input.system_button.layer.mark_spent();
        let delta = self.resolve_gamepad_axis_tick(device, axis, ticks).scene_scroll;
        if screen == SystemButtonScreen::Select
            && let Some(delta) = delta
        {
            let ticks_per_scroll =
                self.boot.profile_config.input.analog_ticks_per_scroll.max(1) as i32;
            let idle_after = Duration::from_millis(SELECT_ANALOG_SCROLL_TOLERANCE_MS);
            if let Some(direction) = self.input.system_button.page_flick.push(
                delta,
                Instant::now(),
                ticks_per_scroll,
                idle_after,
            ) {
                let select_move =
                    if direction > 0 { SelectMove::PageNext } else { SelectMove::PagePrevious };
                self.apply_select_action(SelectAction::Move(select_move), None);
            }
        }
        true
    }

    /// frameごとの更新。画面が変わった・Releaseを受け取れなかった場合に押下状態を捨てる。
    pub(super) fn tick_system_button(&mut self) {
        self.tick_key_config_listen_e4();
        self.close_quick_menu_if_screen_changed();
        if !self.input.system_button.held() {
            return;
        }
        if self.system_button_screen().is_none() || !self.system_button_physically_held() {
            self.reset_system_button();
            return;
        }
        let _ = self.input.system_button.layer.tick(Instant::now());
    }

    /// コントローラーのE4を物理的に押しているか。キーボードのE4は含めない。
    pub(super) fn system_button_physically_held(&self) -> bool {
        self.input.pressed_sources().any(|(device, control)| {
            device != W_KEYBOARD_DEVICE_ID
                && self.resolve_scene_source(device, control).e_action()
                    == Some(InputActionConfig::E4)
        })
    }

    pub(super) fn reset_system_button(&mut self) {
        if self.input.system_button.reset() {
            self.refresh_system_button_holds();
        }
    }

    /// 設定フォルダのキーコンフィグで、コントローラーの入力待ちか。
    fn key_config_controller_listening(&self) -> bool {
        in_settings_stack(&self.select.folder_stack)
            && self
                .select
                .key_config_edit
                .as_ref()
                .is_some_and(|session| session.listening && session.target.slot().is_controller())
    }

    /// キーコンフィグの入力待ちでのE4。短押しはE4自身を割り当て、長押しは取り消す。
    /// 処理したら true（通常の割り当てへ渡さない）。E4を割り当てていない場合は何もしない。
    pub(super) fn route_key_config_listen_e4(&mut self, input: &ResolvedInput, raw: &str) -> bool {
        if !input.is_controller() || !self.key_config_controller_listening() {
            self.input.system_button.listen_hold = None;
            return false;
        }
        if input.pressed() {
            if classify_system_input(input.scene()) != SystemInput::E4 {
                // 別のボタンが先に押されたら、E4の判定は捨てて通常の割り当てへ渡す。
                self.input.system_button.listen_hold = None;
                return false;
            }
            if self.input.system_button.listen_hold.is_none() {
                self.input.system_button.listen_hold = Some(ListenE4Hold::new(raw, Instant::now()));
            }
            return true;
        }
        let Some(hold) = self.input.system_button.listen_hold.take_if(|hold| hold.raw() == raw)
        else {
            return false;
        };
        match hold.release(Instant::now()) {
            ListenE4Outcome::Assign(raw) => self.apply_key_config_button(&raw, false),
            ListenE4Outcome::Cancel => self.cancel_key_config_edit(),
        }
        true
    }

    /// frameごとの更新。長押しに届いたら取り消す。待ち受けが終わった・Releaseを受け取れなかった
    /// 場合は判定を捨てる。
    fn tick_key_config_listen_e4(&mut self) {
        let Some(hold) = self.input.system_button.listen_hold.as_ref() else {
            return;
        };
        let still_held = self.input.pressed_sources().any(|(_, control)| {
            matches!(control, PhysicalControl::GamepadButton(name) if name == hold.raw())
        });
        if !self.key_config_controller_listening() || !still_held {
            self.input.system_button.listen_hold = None;
            return;
        }
        if hold.long_held(Instant::now()) {
            self.input.system_button.listen_hold = None;
            self.cancel_key_config_edit();
        }
    }
}
