use std::time::{Duration, Instant};

use bmz_core::lane::Lane;

use super::flick::FlickDetector;
use super::layer::SYSTEM_BUTTON_LONG_HOLD;
use super::*;

fn slots() -> crate::input::gamepad::GamepadSlotMap {
    crate::input::gamepad::GamepadSlotMap::from_slot_ids([Some(0), Some(1)])
}

fn classify_pad(name: &str) -> SystemInput {
    let keys =
        SceneInputResolver::from_profile(&crate::config::play_input::default_profile_input());
    let control = keys.resolve_control(
        DeviceId(16),
        &bmz_gameplay::input::backend::PhysicalControl::GamepadButton(name.into()),
        slots(),
    );
    classify_system_input(&control)
}

fn t(base: Instant, ms: u64) -> Instant {
    base + Duration::from_millis(ms)
}

#[test]
fn classifies_default_gamepad_buttons() {
    assert_eq!(classify_pad("Button9"), SystemInput::E1);
    assert_eq!(classify_pad("Button10"), SystemInput::E2);
    assert_eq!(classify_pad("Button11"), SystemInput::E3);
    assert_eq!(classify_pad("Button12"), SystemInput::E4);
    assert_eq!(classify_pad("Button1"), SystemInput::Key(Lane::Key1));
    assert_eq!(classify_pad("Button7"), SystemInput::Key(Lane::Key7));
    assert_eq!(classify_pad("Axis1+"), SystemInput::ScratchUp);
    assert_eq!(classify_pad("Axis1-"), SystemInput::ScratchDown);
    assert_eq!(classify_pad("Button20"), SystemInput::Other);
}

#[test]
fn short_press_is_a_tap() {
    let base = Instant::now();
    let mut layer = SystemButtonLayer::default();
    assert_eq!(layer.press(SystemInput::E4, base, false), LayerEvent::E4Down);
    assert!(layer.held());
    assert_eq!(layer.release(SystemInput::E4, t(base, 200)), LayerEvent::Tap);
    assert!(!layer.held());
}

#[test]
fn long_hold_fires_once_from_tick_and_not_as_tap() {
    let base = Instant::now();
    let mut layer = SystemButtonLayer::default();
    layer.press(SystemInput::E4, base, false);
    assert_eq!(layer.tick(t(base, 500)), None);
    let after = base + SYSTEM_BUTTON_LONG_HOLD + Duration::from_millis(1);
    assert_eq!(layer.tick(after), Some(LayerEvent::LongHold));
    assert_eq!(layer.tick(after + Duration::from_millis(10)), None);
    assert_eq!(
        layer.release(SystemInput::E4, after + Duration::from_millis(20)),
        LayerEvent::Swallow
    );
}

#[test]
fn long_hold_is_detected_on_release_before_the_next_tick() {
    let base = Instant::now();
    let mut layer = SystemButtonLayer::default();
    layer.press(SystemInput::E4, base, false);
    let late = base + SYSTEM_BUTTON_LONG_HOLD + Duration::from_millis(5);
    assert_eq!(layer.release(SystemInput::E4, late), LayerEvent::LongHold);
}

#[test]
fn chord_marks_the_press_as_spent() {
    let base = Instant::now();
    let mut layer = SystemButtonLayer::default();
    layer.press(SystemInput::E4, base, false);
    assert_eq!(
        layer.press(SystemInput::E3, t(base, 50), false),
        LayerEvent::Chord(SystemInput::E3)
    );
    // ほかの入力のReleaseは常に通す。
    assert_eq!(layer.release(SystemInput::E3, t(base, 80)), LayerEvent::Pass);
    assert_eq!(layer.release(SystemInput::E4, t(base, 120)), LayerEvent::Swallow);
}

#[test]
fn other_inputs_pass_when_e4_is_not_held() {
    let base = Instant::now();
    let mut layer = SystemButtonLayer::default();
    assert_eq!(layer.press(SystemInput::E3, base, false), LayerEvent::Pass);
    assert_eq!(layer.release(SystemInput::E4, t(base, 10)), LayerEvent::Pass);
}

#[test]
fn e4_pressed_while_another_input_is_held_is_not_a_tap() {
    let base = Instant::now();
    let mut layer = SystemButtonLayer::default();
    assert_eq!(layer.press(SystemInput::E4, base, true), LayerEvent::E4Down);
    assert_eq!(layer.release(SystemInput::E4, t(base, 100)), LayerEvent::Swallow);
}

#[test]
fn duplicate_e4_press_keeps_the_first_press() {
    let base = Instant::now();
    let mut layer = SystemButtonLayer::default();
    layer.press(SystemInput::E4, base, false);
    assert_eq!(layer.press(SystemInput::E4, t(base, 100), false), LayerEvent::Swallow);
    assert_eq!(layer.release(SystemInput::E4, t(base, 150)), LayerEvent::Tap);
}

#[test]
fn analog_input_marks_spent_and_reset_drops_the_press() {
    let base = Instant::now();
    let mut layer = SystemButtonLayer::default();
    layer.press(SystemInput::E4, base, false);
    layer.mark_spent();
    assert_eq!(layer.release(SystemInput::E4, t(base, 100)), LayerEvent::Swallow);

    layer.press(SystemInput::E4, base, false);
    layer.reset();
    assert!(!layer.held());
    assert_eq!(layer.release(SystemInput::E4, t(base, 100)), LayerEvent::Pass);
}

#[test]
fn e1_to_e3_are_not_reported_while_e4_is_held() {
    let holds: HashSet<InputActionConfig> = [
        InputActionConfig::E1,
        InputActionConfig::E2,
        InputActionConfig::E3,
        InputActionConfig::E4,
    ]
    .into_iter()
    .collect();

    let (start, select, actions) =
        suppress_e_holds_while_system_button(true, (true, true, holds.clone()));
    assert!(!start);
    assert!(!select);
    assert_eq!(actions, HashSet::from([InputActionConfig::E4]));

    // E4を押していなければ、そのまま返す。
    let (start, select, actions) =
        suppress_e_holds_while_system_button(false, (true, true, holds.clone()));
    assert!(start && select);
    assert_eq!(actions, holds);
}

#[test]
fn system_button_runs_only_on_select_settings_result_and_viewer_wait() {
    use SystemButtonScreen::*;
    let screen =
        |state, viewer, settings, busy| system_button_screen_for(&state, viewer, settings, busy);
    assert_eq!(screen(AppViewState::Select, false, false, false), Some(Select));
    assert_eq!(screen(AppViewState::Select, false, true, false), Some(SettingsFolder));
    assert_eq!(screen(AppViewState::Result, false, false, false), Some(Result));
    assert_eq!(screen(AppViewState::Play, true, false, false), Some(ViewerWaiting));
    // モード選択ではクイックメニューを出す。タイトルでは何を押しても進むだけなので動かさない。
    assert_eq!(screen(AppViewState::ModeSelect, false, false, false), Some(ModeSelect));
    assert_eq!(screen(AppViewState::Title, false, false, false), None);
    // 決定・プレイ・プラクティス・終了演出中は動かさない。
    assert_eq!(screen(AppViewState::Decide, false, false, false), None);
    assert_eq!(screen(AppViewState::Play, false, false, false), None);
    assert_eq!(screen(AppViewState::Select, false, false, true), None);
    assert_eq!(screen(AppViewState::Result, false, false, true), None);
}

#[test]
fn page_flick_fires_once_per_rotation() {
    let base = Instant::now();
    let idle = Duration::from_millis(200);
    let mut flick = FlickDetector::default();
    assert_eq!(flick.push(2, base, 4, idle), None);
    assert_eq!(flick.push(2, t(base, 20), 4, idle), Some(1));
    // 同じ回転の間は出さない。
    assert_eq!(flick.push(2, t(base, 40), 4, idle), None);
    assert_eq!(flick.push(2, t(base, 60), 4, idle), None);
    // 途切れたあとの逆回転は別の操作。
    assert_eq!(flick.push(-4, t(base, 500), 4, idle), Some(-1));
}

#[test]
fn page_flick_drops_partial_rotation_after_a_pause() {
    let base = Instant::now();
    let idle = Duration::from_millis(200);
    let mut flick = FlickDetector::default();
    assert_eq!(flick.push(3, base, 4, idle), None);
    assert_eq!(flick.push(3, t(base, 500), 4, idle), None);
    flick.reset();
    assert_eq!(flick.push(4, t(base, 600), 4, idle), Some(1));
}

#[test]
fn listen_e4_short_press_assigns_the_pressed_button_itself() {
    let start = Instant::now();
    let hold = listen::ListenE4Hold::new("Button12", start);
    assert!(!hold.long_held(start + Duration::from_millis(500)));
    assert_eq!(
        hold.release(start + Duration::from_millis(500)),
        listen::ListenE4Outcome::Assign("Button12".to_string())
    );
}

#[test]
fn listen_e4_held_for_a_second_cancels_even_if_release_comes_before_the_frame_tick() {
    let start = Instant::now();
    let hold = listen::ListenE4Hold::new("Button12", start);
    assert!(!hold.long_held(start + SYSTEM_BUTTON_LONG_HOLD - Duration::from_millis(1)));
    assert!(hold.long_held(start + SYSTEM_BUTTON_LONG_HOLD));
    assert_eq!(hold.release(start + SYSTEM_BUTTON_LONG_HOLD), listen::ListenE4Outcome::Cancel);
}
