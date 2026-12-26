use bmz_core::input::ScratchDirection as InputScratch;
use bmz_core::lane::Lane;
use bmz_gameplay::input::backend::{DeviceId, PhysicalControl};

use super::*;
use crate::config::play_input::{lane_binding_for_key_mode, lane_binding_for_key_mode_with_slots};
use crate::input::gamepad::GamepadSlotMap;

fn profile() -> ProfileConfig {
    ProfileConfig::new_default("default", "Default", 0)
}

fn keyboard(name: &str) -> CapturedKey {
    CapturedKey::Keyboard(name.to_string())
}

fn pad(name: &str) -> CapturedKey {
    CapturedKey::Controller(name.to_string())
}

fn midi(name: &str) -> CapturedKey {
    CapturedKey::Midi(name.to_string())
}

fn labels(profile: &ProfileConfig, mode: KeyMode, button: KeyButton) -> Vec<String> {
    key_button_slots(&profile.input, mode, button)
        .into_iter()
        .map(|slot| slot.map_or_else(String::new, |e| format!("{}:{}", e.device, e.control)))
        .collect()
}

fn assign(
    profile: &mut ProfileConfig,
    mode: KeyMode,
    button: KeyButton,
    index: usize,
    key: CapturedKey,
) {
    assert_eq!(key_button_rejection(button, &key), None);
    assign_key_button_slot(&mut profile.input, mode, button, index, &key).unwrap();
}

const KEY1: KeyButton = KeyButton::Key(LaneConfig::Key1);
const SCR_UP: KeyButton = KeyButton::Scratch(LaneConfig::Scratch, ScratchDirection::Up);
const SCR_DOWN: KeyButton = KeyButton::Scratch(LaneConfig::Scratch, ScratchDirection::Down);

#[test]
fn default_bindings_fill_slots_in_keyboard_then_controller_order() {
    let profile = profile();
    let slots = labels(&profile, KeyMode::K7, KEY1);
    assert_eq!(slots.len(), KEY_BUTTON_SLOT_COUNT);
    assert_eq!(slots[..3], ["keyboard:Z", "gamepad:Button1", ""]);
    assert_eq!(labels(&profile, KeyMode::K7, SCR_UP)[..2], ["keyboard:LShift", "gamepad:Axis1+"]);
    assert_eq!(
        labels(&profile, KeyMode::K7, SCR_DOWN)[..2],
        ["keyboard:LControl", "gamepad:Axis1-"]
    );
    let e1 = labels(&profile, KeyMode::K7, KeyButton::Action(InputActionConfig::E1));
    assert_eq!(e1[..3], ["keyboard:Q", "gamepad:Button9", "midi:Note47"]);
}

#[test]
fn one_button_holds_several_inputs_of_each_kind_and_all_of_them_play() {
    let mut profile = profile();
    for (index, key) in [
        keyboard("A"),
        keyboard("B"),
        keyboard("N"),
        pad("Button21"),
        pad("Button22"),
        pad("Button23"),
        midi("Note1"),
        midi("Note2"),
    ]
    .into_iter()
    .enumerate()
    {
        assign(&mut profile, KeyMode::K7, KEY1, index, key);
    }
    assert_eq!(
        labels(&profile, KeyMode::K7, KEY1),
        [
            "keyboard:A",
            "keyboard:B",
            "keyboard:N",
            "gamepad:Button21",
            "gamepad:Button22",
            "gamepad:Button23",
            "midi:Note1",
            "midi:Note2"
        ]
    );

    let text = toml::to_string(&profile).unwrap();
    let restored: ProfileConfig = toml::from_str(&text).unwrap();
    assert_eq!(labels(&restored, KeyMode::K7, KEY1), labels(&profile, KeyMode::K7, KEY1));
    let binding = lane_binding_for_key_mode(&restored.input, KeyMode::K7).unwrap();
    for control in [
        PhysicalControl::KeyboardKey("N".into()),
        PhysicalControl::GamepadButton("Button23".into()),
        PhysicalControl::Midi("Note2".into()),
    ] {
        assert_eq!(binding.resolve(DeviceId(0), &control), Some(Lane::Key1), "{control:?}");
    }
}

#[test]
fn assigning_an_empty_slot_keeps_its_position_and_more_than_eight_survive() {
    let mut profile = profile();
    assign(&mut profile, KeyMode::K7, KEY1, 6, keyboard("A"));
    let slots = labels(&profile, KeyMode::K7, KEY1);
    assert_eq!((slots[2].as_str(), slots[6].as_str()), ("", "keyboard:A"));

    let config = profile.input.play.get_mut("7k").unwrap();
    for number in 0..10 {
        let mut entry = play_binding(&format!("K{number}"), LaneConfig::Key1);
        entry.slot = None;
        config.bindings.push(entry);
    }
    let before = key_button_slots(&profile.input, KeyMode::K7, KEY1);
    assert_eq!(before.iter().flatten().count(), 13);
    assert!(before.len() >= 13);

    assign(&mut profile, KeyMode::K7, KEY1, 0, keyboard("P"));
    clear_key_button_slot(&mut profile.input, KeyMode::K7, KEY1, 1).unwrap();
    let after = key_button_slots(&profile.input, KeyMode::K7, KEY1);
    assert_eq!(after.iter().flatten().count(), 12);
    for (index, entry) in after.iter().enumerate().skip(2) {
        assert_eq!(
            entry.as_ref().map(|e| &e.control),
            before[index].as_ref().map(|e| &e.control),
            "slot {index}"
        );
    }
}

#[test]
fn double_play_controller_inputs_belong_to_the_side_of_the_lane() {
    let mut profile = profile();
    let key8 = KeyButton::Key(LaneConfig::Key8);
    assign(&mut profile, KeyMode::K14, KEY1, 3, pad("Button20"));
    assign(&mut profile, KeyMode::K14, key8, 3, pad("Button20"));
    assert_eq!(labels(&profile, KeyMode::K14, KEY1)[3], "gamepad1:Button20");
    assert_eq!(labels(&profile, KeyMode::K14, key8)[3], "gamepad2:Button20");

    let slots = GamepadSlotMap::from_slot_ids([Some(0), Some(1)]);
    let binding =
        lane_binding_for_key_mode_with_slots(&profile.input, KeyMode::K14, slots).unwrap();
    let control = PhysicalControl::GamepadButton("Button20".into());
    assert_eq!(binding.resolve(DeviceId(16), &control), Some(Lane::Key1));
    assert_eq!(binding.resolve(DeviceId(17), &control), Some(Lane::Key8));

    // 10K は 14K を引き継ぐ。
    let ten = lane_binding_for_key_mode_with_slots(&profile.input, KeyMode::K10, slots).unwrap();
    assert_eq!(ten.resolve(DeviceId(16), &control), Some(Lane::Key1));
}

#[test]
fn editing_a_double_play_lane_keeps_hand_written_common_controller_entries() {
    let mut profile = profile();
    let mut bindings = default_play_bindings(KeyMode::K14);
    bindings.push(gamepad_play_binding_for_device("gamepad", "Button30", LaneConfig::Key1));
    profile.input.play.insert(
        "14k".into(),
        PlayModeInputConfig { inherit: None, bindings, ..Default::default() },
    );
    assign(&mut profile, KeyMode::K14, KEY1, 7, pad("Button31"));
    let slots = labels(&profile, KeyMode::K14, KEY1);
    assert!(slots.contains(&"gamepad1:Button30".to_string()), "{slots:?}");
    assert_eq!(slots[7], "gamepad1:Button31");
}

#[test]
fn clearing_every_slot_leaves_the_mode_unassigned_without_restoring_defaults() {
    for &mode in KEY_CONFIG_MODES {
        let mut profile = profile();
        let e1 = profile.input.ui.bindings.clone();
        clear_key_mode(&mut profile.input, mode);
        assert!(resolve_play_bindings(&profile.input, mode).unwrap().is_empty(), "{mode:?}");
        assert_eq!(profile.input.ui.bindings, e1);

        let restored: ProfileConfig = toml::from_str(&toml::to_string(&profile).unwrap()).unwrap();
        assert!(resolve_play_bindings(&restored.input, mode).unwrap().is_empty(), "{mode:?}");

        restore_key_mode_to_defaults(&mut profile.input, mode);
        assert!(!resolve_play_bindings(&profile.input, mode).unwrap().is_empty(), "{mode:?}");
    }
}

#[test]
fn clearing_slots_one_by_one_does_not_bring_back_defaults_or_parent_bindings() {
    for mode in [KeyMode::K5, KeyMode::K7, KeyMode::K8, KeyMode::K9, KeyMode::K14] {
        let mut profile = profile();
        for lane in lane_entries_for_key_mode(mode) {
            let buttons = if is_scratch_lane(lane) {
                vec![
                    KeyButton::Scratch(lane, ScratchDirection::Up),
                    KeyButton::Scratch(lane, ScratchDirection::Down),
                ]
            } else {
                vec![KeyButton::Key(lane)]
            };
            for button in buttons {
                for index in 0..KEY_BUTTON_SLOT_COUNT {
                    clear_key_button_slot(&mut profile.input, mode, button, index).unwrap();
                }
                assert!(
                    key_button_slots(&profile.input, mode, button).iter().all(Option::is_none),
                    "{mode:?} {button:?}"
                );
            }
        }
        assert!(resolve_play_bindings(&profile.input, mode).unwrap().is_empty(), "{mode:?}");
    }
}

#[test]
fn restoring_one_mode_leaves_other_modes_and_eight_key_directions() {
    let mut profile = profile();
    assign(&mut profile, KeyMode::K7, KEY1, 0, keyboard("A"));
    assign(&mut profile, KeyMode::K9, KEY1, 0, keyboard("A"));
    crate::config::play_input::set_eight_key_hispeed_direction(
        &mut profile.input,
        LaneConfig::Key1,
        crate::config::profile_config::HispeedDirectionConfig::Down,
    );
    restore_key_mode_to_defaults(&mut profile.input, KeyMode::K9);
    restore_key_mode_to_defaults(&mut profile.input, KeyMode::K8);
    assert_eq!(labels(&profile, KeyMode::K7, KEY1)[0], "keyboard:A");
    assert_eq!(labels(&profile, KeyMode::K9, KEY1)[..2], ["keyboard:Z", "midi:Note52"]);
    assert!(!profile.input.play["8k"].hispeed.is_empty());
}

#[test]
fn a_direction_less_scratch_entry_stays_on_the_other_direction_when_replaced() {
    let mut profile = profile();
    profile.input.play.get_mut("7k").unwrap().bindings =
        vec![play_binding("T", LaneConfig::Scratch)];
    assert_eq!(labels(&profile, KeyMode::K7, SCR_UP)[0], "keyboard:T");
    assert_eq!(labels(&profile, KeyMode::K7, SCR_DOWN)[0], "keyboard:T");

    assign(&mut profile, KeyMode::K7, SCR_UP, 0, keyboard("Y"));
    assert_eq!(labels(&profile, KeyMode::K7, SCR_UP)[0], "keyboard:Y");
    assert_eq!(labels(&profile, KeyMode::K7, SCR_DOWN)[0], "keyboard:T");
    let binding = lane_binding_for_key_mode(&profile.input, KeyMode::K7).unwrap();
    let direction = |name: &str| {
        binding
            .entries
            .iter()
            .find(|e| e.control == PhysicalControl::KeyboardKey(name.into()))
            .and_then(|e| e.scratch_direction)
    };
    assert_eq!(direction("Y"), Some(InputScratch::Up));
    assert_eq!(direction("T"), Some(InputScratch::Down));
}

#[test]
fn side_controller_rows_keep_the_override_and_inherit_rules() {
    let mut profile = profile();
    let side = KeyButton::SideAction(InputActionConfig::E1, 1);
    let common = KeyButton::Action(InputActionConfig::E1);
    assert!(labels(&profile, KeyMode::K7, side).iter().all(String::is_empty));

    assign(&mut profile, KeyMode::K7, side, 0, pad("Button20"));
    assert_eq!(labels(&profile, KeyMode::K7, side)[0], "gamepad1:Button20");
    assert!(!labels(&profile, KeyMode::K7, common).iter().any(|l| l.starts_with("gamepad1")));

    clear_key_button_slot(&mut profile.input, KeyMode::K7, side, 0).unwrap();
    assert_eq!(
        action_controller_binding(
            &profile.input,
            InputActionConfig::E1,
            KeyBindingSlot::Controller1P
        ),
        ActionControllerBinding::Unassigned
    );
}

#[test]
fn screen_keys_and_wrong_devices_are_rejected() {
    for name in ["Escape", "Enter", "NumpadEnter", "ArrowUp", "F1", "F12", "Delete"] {
        assert_eq!(
            key_button_rejection(KEY1, &keyboard(name)),
            Some(CaptureRejection::Reserved),
            "{name}"
        );
    }
    for name in ["F", "F13", "A", "Space", "Tab"] {
        assert_eq!(key_button_rejection(KEY1, &keyboard(name)), None, "{name}");
    }
    assert_eq!(
        key_button_rejection(KeyButton::Action(InputActionConfig::PlayHispeedUp), &pad("Button1")),
        Some(CaptureRejection::KeyboardOnly)
    );
    assert_eq!(
        key_button_rejection(KeyButton::SideAction(InputActionConfig::E1, 2), &keyboard("A")),
        Some(CaptureRejection::ControllerOnly)
    );
}

#[test]
fn folder_slots_change_one_entry_and_keep_the_rest() {
    let mut profile = profile();
    let e1 = KeyButton::Action(InputActionConfig::E1);
    for button in [KEY1, e1] {
        for (index, key) in [
            keyboard("A"),
            keyboard("B"),
            keyboard("N"),
            pad("Button21"),
            pad("Button22"),
            midi("Note1"),
            midi("Note2"),
        ]
        .into_iter()
        .enumerate()
        {
            assign(&mut profile, KeyMode::K7, button, index, key);
        }
    }
    let targets = |slot| {
        [
            KeyBindingTarget::Key { lane: LaneConfig::Key1, slot },
            KeyBindingTarget::Action { action: InputActionConfig::E1, slot },
        ]
    };
    for (slot, control) in [
        (KeyBindingSlot::KeyboardPrimary, "H"),
        (KeyBindingSlot::KeyboardSecondary, "J"),
        (KeyBindingSlot::Controller, "Button25"),
        (KeyBindingSlot::Midi, "Note9"),
    ] {
        for target in targets(slot) {
            apply_play_binding(&mut profile.input, KeyMode::K7, target, control).unwrap();
        }
    }
    let expected = [
        "keyboard:H",
        "keyboard:J",
        "keyboard:N",
        "gamepad:Button25",
        "gamepad:Button22",
        "midi:Note9",
        "midi:Note2",
    ];
    assert_eq!(labels(&profile, KeyMode::K7, KEY1)[..7], expected);
    assert_eq!(labels(&profile, KeyMode::K7, e1)[..7], expected);

    for target in targets(KeyBindingSlot::KeyboardPrimary) {
        clear_play_binding(&mut profile.input, KeyMode::K7, target).unwrap();
    }
    for button in [KEY1, e1] {
        let slots = labels(&profile, KeyMode::K7, button);
        assert_eq!(slots.iter().filter(|label| !label.is_empty()).count(), 6, "{slots:?}");
        assert!(slots.contains(&"keyboard:J".to_string()));
    }
}
