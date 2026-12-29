//! 文字入力の依頼（コントローラーで操作する画面キーボードのつなぎ込み）。
//!
//! 呼び出し側が [`TextInputRequest`]（欄の仕様と行き先）を出すと画面キーボードが開く。
//! 開いている間はゲームパッドの入力をすべて画面キーボードへ渡し、ほかの操作へは流さない
//! （`route_gamepad_button_event` の最初で判定する）。
//! 確定すると [`TextInputResult::Committed`]、取消すると [`TextInputResult::Cancelled`] を、
//! 依頼の行き先ごとに処理する。
//!
//! 行き先は選曲の検索と、設定フォルダの文字入力の行（プロファイル名・曲フォルダ・難易度表の URL・
//! IR ログイン）。検索は英数字のページ（小文字・大文字）だけを出す。

use super::quick_menu::AnalogStepper;
use super::system_button::{SystemInput, classify_system_input};
use super::*;
use crate::ui::soft_keyboard::{
    SoftKeyboard, SoftKeyboardAction, SoftKeyboardFieldSpec, SoftKeyboardMode, SoftKeyboardOutcome,
    SoftKeyboardPadButton, SoftKeyboardPadMapper,
};

/// 検索語の最大文字数。
const SEARCH_MAX_CHARS: usize = 64;

/// 文字入力の行き先。確定・取消の結果を受け取る場所。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TextInputTarget {
    /// 選曲の曲名検索。
    SelectSearch,
    /// 設定フォルダの文字入力の行。
    SettingsRow(crate::screens::settings_model::SettingsActionKind),
}

/// 文字入力の依頼。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TextInputRequest {
    pub(super) spec: SoftKeyboardFieldSpec,
    pub(super) target: TextInputTarget,
}

/// 画面キーボードを閉じたときの結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TextInputResult {
    Committed(String),
    Cancelled,
}

#[derive(Debug)]
struct ActiveTextInput {
    keyboard: SoftKeyboard,
    mapper: SoftKeyboardPadMapper,
    target: TextInputTarget,
}

/// 画面キーボードの表示状態。
#[derive(Default)]
pub(super) struct TextInputRuntime {
    active: Option<ActiveTextInput>,
    analog: AnalogStepper,
    /// 検索語を画面キーボードから入れたとき true。検索の結果が出るまでの間だけ使う。
    pub(super) search_via_pad: bool,
    /// 設定フォルダの IR フォルダで入れた BMS-IR の ID（ログインするまでメモリだけに置く）。
    pub(super) ir_login_id: String,
    /// 同じく パスワード。ログインを始めたら消す。表示はしない。
    pub(super) ir_login_password: String,
    /// 設定フォルダからログインを始めて、結果を待っている間 true。
    pub(super) ir_login_pending: bool,
    /// 設定フォルダから新しく登録して、結果を待っている間 true。
    pub(super) ir_register_pending: bool,
    /// 設定フォルダから規約を取りにいって、結果を待っている間 true。
    pub(super) ir_register_terms_pending: bool,
}

/// パスワードと、入力中の文字は出さない。
impl std::fmt::Debug for TextInputRuntime {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("TextInputRuntime").field("open", &self.active.is_some()).finish()
    }
}

impl TextInputRuntime {
    pub(super) fn is_open(&self) -> bool {
        self.active.is_some()
    }

    pub(super) fn target(&self) -> Option<TextInputTarget> {
        self.active.as_ref().map(|active| active.target)
    }

    pub(super) fn keyboard(&self) -> Option<&SoftKeyboard> {
        self.active.as_ref().map(|active| &active.keyboard)
    }

    pub(super) fn e1_held(&self) -> bool {
        self.active.as_ref().is_some_and(|active| active.mapper.e1_held())
    }

    /// 依頼を受けて開く。すでに開いている間は、新しい依頼を受けない。
    pub(super) fn open(&mut self, request: TextInputRequest) -> bool {
        if self.active.is_some() {
            return false;
        }
        self.analog.reset();
        self.active = Some(ActiveTextInput {
            keyboard: SoftKeyboard::open(request.spec),
            mapper: SoftKeyboardPadMapper::new(),
            target: request.target,
        });
        true
    }

    /// 押したときの入力。閉じたら行き先と結果を返す。
    pub(super) fn press(
        &mut self,
        button: SoftKeyboardPadButton,
    ) -> Option<(TextInputTarget, TextInputResult)> {
        let active = self.active.as_mut()?;
        let action = active.mapper.press(button)?;
        self.apply(action)
    }

    /// 離したときの入力（E1 だけで離すと空白）。
    pub(super) fn release(
        &mut self,
        button: SoftKeyboardPadButton,
    ) -> Option<(TextInputTarget, TextInputResult)> {
        let active = self.active.as_mut()?;
        let action = active.mapper.release(button)?;
        self.apply(action)
    }

    /// アナログ皿の回転量。段数は符号つきで、正が右（皿 下）。
    pub(super) fn scratch_steps(
        &mut self,
        steps: i32,
    ) -> Option<(TextInputTarget, TextInputResult)> {
        let button = if steps > 0 {
            SoftKeyboardPadButton::ScratchDown
        } else {
            SoftKeyboardPadButton::ScratchUp
        };
        for _ in 0..steps.unsigned_abs() {
            if let Some(done) = self.press(button) {
                return Some(done);
            }
        }
        None
    }

    /// マウス操作（egui の文字盤）を適用する。
    pub(super) fn apply_actions(
        &mut self,
        actions: &[SoftKeyboardAction],
    ) -> Option<(TextInputTarget, TextInputResult)> {
        for action in actions {
            if let Some(done) = self.apply(*action) {
                return Some(done);
            }
        }
        None
    }

    fn apply(&mut self, action: SoftKeyboardAction) -> Option<(TextInputTarget, TextInputResult)> {
        let active = self.active.as_mut()?;
        active.keyboard.apply(action);
        if !active.keyboard.is_finished() {
            return None;
        }
        let target = active.target;
        let result = match active.keyboard.take_outcome() {
            Some(SoftKeyboardOutcome::Submitted(text)) => TextInputResult::Committed(text),
            Some(SoftKeyboardOutcome::Cancelled) | None => TextInputResult::Cancelled,
        };
        self.close();
        Some((target, result))
    }

    /// 結果を出さずに閉じる。
    pub(super) fn close(&mut self) {
        self.active = None;
        self.analog.reset();
    }

    /// フォーカス喪失などで E1 の hold を捨てる。
    pub(super) fn reset_hold(&mut self) {
        if let Some(active) = self.active.as_mut() {
            active.mapper.reset();
        }
    }
}

/// 論理ボタンを、画面キーボードの入力へ読み替える。
pub(super) fn pad_button_for(input: SystemInput) -> Option<SoftKeyboardPadButton> {
    match input {
        SystemInput::ScratchUp => Some(SoftKeyboardPadButton::ScratchUp),
        SystemInput::ScratchDown => Some(SoftKeyboardPadButton::ScratchDown),
        SystemInput::E1 => Some(SoftKeyboardPadButton::E1),
        SystemInput::E2 => Some(SoftKeyboardPadButton::E2),
        SystemInput::E3 => Some(SoftKeyboardPadButton::E3),
        SystemInput::E4 => Some(SoftKeyboardPadButton::E4),
        SystemInput::Key(lane) => Some(SoftKeyboardPadButton::Key(lane as u8)),
        SystemInput::Other => None,
    }
}

/// 曲名検索の欄。英数字だけ（かな・記号のページは出さない）。
pub(super) fn search_field_spec(label: String) -> SoftKeyboardFieldSpec {
    SoftKeyboardFieldSpec::text(label)
        .with_modes(&[SoftKeyboardMode::AlphaLower, SoftKeyboardMode::AlphaUpper])
        .with_max_chars(SEARCH_MAX_CHARS)
}

impl WinitApp {
    /// 選曲で検索の画面キーボードを開けるか。
    fn select_search_input_available(&self) -> bool {
        matches!(self.view_state(), AppViewState::Select)
            && !in_settings_stack(&self.select.folder_stack)
            && self.select.key_config_edit.is_none()
            && self.select.course_builder.is_none()
            && !self.viewer_waiting
            && self.jobs.profile_change.is_none()
            && !self.select.search.is_active()
    }

    /// 選曲の検索を、画面キーボードで始める。
    pub(super) fn open_select_search_input(&mut self) {
        if !self.select_search_input_available() {
            return;
        }
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let request = TextInputRequest {
            spec: search_field_spec(text.text("soft-keyboard-field-search")),
            target: TextInputTarget::SelectSearch,
        };
        self.open_text_input(request);
    }

    pub(super) fn open_text_input(&mut self, request: TextInputRequest) {
        if !self.ui.text_input.open(request) {
            return;
        }
        // 開く前に動いていた一覧の長押し移動・回転量を止める。
        self.clear_select_hold();
        self.reset_select_analog_scroll();
        self.reset_system_button();
        self.sync_select_holds_from_pressed_controls();
        self.play_system_sound(crate::system_sound::SoundType::OptionOpen);
        tracing::info!("text input opened");
    }

    /// 画面キーボード表示中のボタン入力。常に処理済み（true）として扱う。
    pub(super) fn route_text_input_event(&mut self, input: &ResolvedInput) -> bool {
        if !self.ui.text_input.is_open() {
            return false;
        }
        let system_input = classify_system_input(input.scene());
        // アナログ皿の合成ボタンは回転量（route_text_input_axis_ticks）で動かす。
        let analog_scratch = input.uses_analog_scroll()
            && matches!(system_input, SystemInput::ScratchUp | SystemInput::ScratchDown);
        if let Some(button) = pad_button_for(system_input).filter(|_| !analog_scratch) {
            let done = if input.pressed() {
                self.ui.text_input.press(button)
            } else {
                self.ui.text_input.release(button)
            };
            if let Some((target, result)) = done {
                self.finish_text_input(target, result);
            }
        }
        true
    }

    /// アナログ皿のtick。画面キーボード表示中はカーソル移動に使う。
    pub(super) fn route_text_input_axis_ticks(
        &mut self,
        device: DeviceId,
        axis: &str,
        ticks: i32,
    ) -> bool {
        if !self.ui.text_input.is_open() {
            return false;
        }
        let Some(delta) = self.resolve_gamepad_axis_tick(device, axis, ticks).scene_scroll else {
            return true;
        };
        let ticks_per_scroll = self.boot.profile_config.input.analog_ticks_per_scroll.max(1) as i32;
        let idle_after = Duration::from_millis(SELECT_ANALOG_SCROLL_TOLERANCE_MS);
        let steps =
            self.ui.text_input.analog.push(delta, Instant::now(), ticks_per_scroll, idle_after);
        if steps != 0
            && let Some((target, result)) = self.ui.text_input.scratch_steps(steps)
        {
            self.finish_text_input(target, result);
        }
        true
    }

    /// 描画で受け付けたマウス操作を画面キーボードへ渡す。
    pub(super) fn apply_text_input_mouse_actions(&mut self, actions: &[SoftKeyboardAction]) {
        if let Some((target, result)) = self.ui.text_input.apply_actions(actions) {
            self.finish_text_input(target, result);
        }
    }

    /// キーボードの Esc で、結果を出さずに閉じる。閉じたら true。
    pub(super) fn cancel_text_input(&mut self, play_sound: bool) -> bool {
        if !self.ui.text_input.is_open() {
            return false;
        }
        self.ui.text_input.close();
        self.after_text_input_closed(play_sound);
        true
    }

    /// 選曲の画面でなくなった・使えなくなったときに閉じる。
    pub(super) fn close_text_input_if_unavailable(&mut self) {
        if !self.ui.text_input.is_open() {
            return;
        }
        // 検索は設定フォルダの外、設定フォルダの行は設定フォルダの中だけで開ける。
        let in_settings = in_settings_stack(&self.select.folder_stack);
        let place_ok = match self.ui.text_input.target() {
            Some(TextInputTarget::SettingsRow(_)) => in_settings,
            _ => !in_settings,
        };
        let available = matches!(self.view_state(), AppViewState::Select)
            && place_ok
            && self.jobs.profile_change.is_none();
        if !available {
            self.cancel_text_input(false);
        }
    }

    fn finish_text_input(&mut self, target: TextInputTarget, result: TextInputResult) {
        self.after_text_input_closed(true);
        match (target, result) {
            (TextInputTarget::SelectSearch, TextInputResult::Committed(text)) => {
                self.commit_select_search_text(&text);
            }
            (TextInputTarget::SelectSearch, TextInputResult::Cancelled) => {}
            (TextInputTarget::SettingsRow(kind), TextInputResult::Committed(text)) => {
                self.commit_settings_text(kind, &text);
            }
            (TextInputTarget::SettingsRow(_), TextInputResult::Cancelled) => {}
        }
    }

    fn after_text_input_closed(&mut self, play_sound: bool) {
        // 開いている間は止めていたE1〜E3の保持状態を、今の物理状態へ戻す。
        self.sync_select_holds_from_pressed_controls();
        if play_sound {
            self.play_system_sound(crate::system_sound::SoundType::OptionClose);
        }
    }

    /// 画面キーボードで入れた検索語で検索する。空なら何もしない。
    fn commit_select_search_text(&mut self, text: &str) {
        if text.trim().is_empty() || !self.select_search_input_available() {
            return;
        }
        // IME は有効にしない（画面キーボードだけで入れる）。
        self.set_search_mode_with_ime(true, false);
        self.select.search.set_query(text);
        self.ui.text_input.search_via_pad = true;
        tracing::info!("song search from soft keyboard");
        self.execute_song_search();
    }

    /// egui へ渡す画面キーボードの表示内容。
    pub(super) fn soft_keyboard_panel(&self) -> Option<crate::ui::SoftKeyboardPanel> {
        let keyboard = self.ui.text_input.keyboard()?.clone();
        Some(crate::ui::SoftKeyboardPanel { keyboard, e1_held: self.ui.text_input.e1_held() })
    }
}

#[cfg(test)]
mod tests;
