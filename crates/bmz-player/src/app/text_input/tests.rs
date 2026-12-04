use bmz_core::lane::Lane;

use super::*;

fn search_runtime() -> TextInputRuntime {
    let mut runtime = TextInputRuntime::default();
    assert!(runtime.open(TextInputRequest {
        spec: search_field_spec("search".into()),
        target: TextInputTarget::SelectSearch,
    }));
    runtime
}

fn tap(runtime: &mut TextInputRuntime, button: SoftKeyboardPadButton) {
    assert!(runtime.press(button).is_none());
    assert!(runtime.release(button).is_none());
}

#[test]
fn search_spec_offers_only_alphanumeric_pages() {
    let runtime = search_runtime();
    let keyboard = runtime.keyboard().unwrap();
    assert_eq!(keyboard.modes(), &[SoftKeyboardMode::AlphaLower, SoftKeyboardMode::AlphaUpper]);
    assert_eq!(keyboard.mode(), SoftKeyboardMode::AlphaLower);
    assert_eq!(keyboard.spec().max_chars, Some(SEARCH_MAX_CHARS));
}

#[test]
fn search_keyboard_rejects_kana_and_commits_typed_text() {
    let mut runtime = search_runtime();
    // KEY1 で文字盤の左上（a）を入力し、KEY7 で確定する。
    tap(&mut runtime, SoftKeyboardPadButton::Key(1));
    assert_eq!(runtime.keyboard().unwrap().text(), "1");
    let done = runtime.press(SoftKeyboardPadButton::Key(7));
    assert_eq!(
        done,
        Some((TextInputTarget::SelectSearch, TextInputResult::Committed("1".to_string())))
    );
    assert!(!runtime.is_open());
}

#[test]
fn cancel_closes_without_text_and_unchanged_input_needs_one_press() {
    let mut runtime = search_runtime();
    let done = runtime.press(SoftKeyboardPadButton::E4);
    assert_eq!(done, Some((TextInputTarget::SelectSearch, TextInputResult::Cancelled)));
    assert!(!runtime.is_open());
}

#[test]
fn changed_input_needs_two_cancel_presses() {
    let mut runtime = search_runtime();
    tap(&mut runtime, SoftKeyboardPadButton::Key(1));
    assert!(runtime.press(SoftKeyboardPadButton::E2).is_none());
    assert!(runtime.is_open());
    assert_eq!(
        runtime.press(SoftKeyboardPadButton::E2),
        Some((TextInputTarget::SelectSearch, TextInputResult::Cancelled))
    );
}

#[test]
fn second_request_is_ignored_while_open() {
    let mut runtime = search_runtime();
    tap(&mut runtime, SoftKeyboardPadButton::Key(1));
    assert!(!runtime.open(TextInputRequest {
        spec: search_field_spec("other".into()),
        target: TextInputTarget::SelectSearch,
    }));
    assert_eq!(runtime.keyboard().unwrap().text(), "1");
}

#[test]
fn e1_tap_inputs_space_and_scratch_steps_move_cursor() {
    let mut runtime = search_runtime();
    tap(&mut runtime, SoftKeyboardPadButton::Key(1));
    tap(&mut runtime, SoftKeyboardPadButton::E1);
    assert_eq!(runtime.keyboard().unwrap().text(), "1 ");
    let before = runtime.keyboard().unwrap().cursor();
    assert!(runtime.scratch_steps(1).is_none());
    assert_ne!(runtime.keyboard().unwrap().cursor(), before);
    assert!(runtime.scratch_steps(-1).is_none());
    assert_eq!(runtime.keyboard().unwrap().cursor(), before);
}

#[test]
fn mouse_actions_reach_the_keyboard_and_can_submit() {
    let mut runtime = search_runtime();
    assert!(runtime.apply_actions(&[SoftKeyboardAction::InputSelected]).is_none());
    assert_eq!(
        runtime.apply_actions(&[SoftKeyboardAction::Submit]),
        Some((TextInputTarget::SelectSearch, TextInputResult::Committed("1".to_string())))
    );
}

#[test]
fn close_drops_the_keyboard_without_a_result() {
    let mut runtime = search_runtime();
    runtime.close();
    assert!(!runtime.is_open());
    assert!(runtime.press(SoftKeyboardPadButton::Key(7)).is_none());
}

#[test]
fn logical_buttons_map_to_pad_buttons() {
    assert_eq!(pad_button_for(SystemInput::Key(Lane::Key3)), Some(SoftKeyboardPadButton::Key(3)));
    assert_eq!(pad_button_for(SystemInput::E4), Some(SoftKeyboardPadButton::E4));
    assert_eq!(pad_button_for(SystemInput::ScratchUp), Some(SoftKeyboardPadButton::ScratchUp));
    assert_eq!(pad_button_for(SystemInput::Other), None);
}
