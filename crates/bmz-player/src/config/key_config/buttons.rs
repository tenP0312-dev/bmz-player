//! キーコンフィグ画面の「1つのボタンに8個の枠」を、割り当ての一覧へ読み書きする。
//!
//! 枠の位置は `BindingConfigEntry::slot` に保存する。`slot` が無い entry は、キーボードの
//! 主・副、コントローラー、MIDI の順に、空いている枠へ並べる。9個以上ある分は9番目以降の
//! 枠になる。編集するのは選んだ枠の1件だけで、ほかの割り当ては残す。

use super::*;
use crate::config::play_input::{InheritError, default_midi_play_bindings, gamepad_player_index};
use crate::config::profile_config::{
    PLAY_KEYBOARD_SHORTCUT_ACTIONS, default_ui_bindings as default_action_bindings,
};

/// 画面に並べる枠の数。これより多い割り当てがあるときは、その分も並べる。
pub const KEY_BUTTON_SLOT_COUNT: usize = 8;

/// `slot` として扱う上限。これより大きい値は未指定と同じ扱いにする。
const MAX_STORED_SLOT: usize = 64;

/// 割り当て先のボタン。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyButton {
    Key(LaneConfig),
    Scratch(LaneConfig, ScratchDirection),
    /// E1〜E4・各画面の操作。E1〜E4 は共通のコントローラー (`gamepad`) までを含む。
    Action(InputActionConfig),
    /// E1〜E4 の 1P / 2P 個別のコントローラー (`gamepad1` / `gamepad2`)。
    SideAction(InputActionConfig, u8),
}

/// 入力待ちで押されたもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapturedKey {
    Keyboard(String),
    Controller(String),
    Midi(String),
}

/// 押されたものを、そのボタンへ割り当てられない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureRejection {
    /// 画面の操作に使うキー。
    Reserved,
    KeyboardOnly,
    ControllerOnly,
}

/// 画面の操作に使うため、新しく割り当てられないキー。割り当て済みの値はそのまま使える。
pub fn is_reserved_keyboard_control(control: &str) -> bool {
    matches!(
        control,
        "Escape"
            | "Enter"
            | "NumpadEnter"
            | "ArrowUp"
            | "ArrowDown"
            | "ArrowLeft"
            | "ArrowRight"
            | "Delete"
            | "Backspace"
    ) || control
        .strip_prefix('F')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=12).contains(&number))
}

pub fn key_button_rejection(button: KeyButton, key: &CapturedKey) -> Option<CaptureRejection> {
    match (button, key) {
        (_, CapturedKey::Keyboard(control)) if is_reserved_keyboard_control(control) => {
            Some(CaptureRejection::Reserved)
        }
        (KeyButton::SideAction(..), CapturedKey::Keyboard(_) | CapturedKey::Midi(_)) => {
            Some(CaptureRejection::ControllerOnly)
        }
        (KeyButton::Action(action), CapturedKey::Controller(_) | CapturedKey::Midi(_))
            if PLAY_KEYBOARD_SHORTCUT_ACTIONS.contains(&action) =>
        {
            Some(CaptureRejection::KeyboardOnly)
        }
        _ => None,
    }
}

/// スクラッチの entry が動かす向き。`None` は両方向。
fn entry_scratch_direction(entry: &BindingConfigEntry) -> Option<ScratchDirection> {
    match entry.scratch {
        Some(ScratchDirectionConfig::Up) => Some(ScratchDirection::Up),
        Some(ScratchDirectionConfig::Down) => Some(ScratchDirection::Down),
        None => match entry.control.as_str() {
            "LShift" | "RShift" => Some(ScratchDirection::Up),
            "LControl" | "RControl" => Some(ScratchDirection::Down),
            control if is_scratch_up_control(control) => Some(ScratchDirection::Up),
            control if is_scratch_down_control(control) => Some(ScratchDirection::Down),
            _ => None,
        },
    }
}

/// entry がこのボタンの枠に並ぶか。未割り当ての marker は並べない。
pub fn entry_in_key_button(entry: &BindingConfigEntry, button: KeyButton) -> bool {
    if entry.control.is_empty() {
        return false;
    }
    match button {
        KeyButton::Key(lane) => entry.lane == Some(lane) && entry.action.is_none(),
        KeyButton::Scratch(lane, direction) => {
            entry.lane == Some(lane)
                && entry.action.is_none()
                && entry_scratch_direction(entry).is_none_or(|own| own == direction)
        }
        KeyButton::Action(action) => {
            entry.action == Some(action)
                && (!E_ACTIONS.contains(&action) || gamepad_player_index(&entry.device).is_none())
        }
        KeyButton::SideAction(action, player) => {
            entry.action == Some(action)
                && gamepad_player_index(&entry.device) == Some(u32::from(player))
        }
    }
}

fn entry_rank(entry: &BindingConfigEntry) -> u8 {
    match entry.device.as_str() {
        "keyboard" => match entry.keyboard_slot {
            Some(KeyboardBindingSlotConfig::Primary) => 0,
            Some(KeyboardBindingSlotConfig::Secondary) => 1,
            None => 2,
        },
        device if is_gamepad_device(device) => 3,
        "midi" => 4,
        _ => 5,
    }
}

/// 枠ごとの `bindings` の添字。長さは [`KEY_BUTTON_SLOT_COUNT`] 以上。
fn slot_layout(bindings: &[BindingConfigEntry], button: KeyButton) -> Vec<Option<usize>> {
    let mut members: Vec<usize> = (0..bindings.len())
        .filter(|&index| entry_in_key_button(&bindings[index], button))
        .collect();
    members.sort_by_key(|&index| entry_rank(&bindings[index]));

    let mut layout: Vec<Option<usize>> = vec![None; KEY_BUTTON_SLOT_COUNT];
    let mut rest = Vec::new();
    for index in members {
        match bindings[index].slot.map(usize::from).filter(|&slot| slot < MAX_STORED_SLOT) {
            Some(slot) if layout.get(slot).copied().flatten().is_none() => {
                if slot >= layout.len() {
                    layout.resize(slot + 1, None);
                }
                layout[slot] = Some(index);
            }
            _ => rest.push(index),
        }
    }
    for index in rest {
        match layout.iter().position(Option::is_none) {
            Some(free) => layout[free] = Some(index),
            None => layout.push(Some(index)),
        }
    }
    layout
}

fn button_bindings(
    input: &ProfileInputConfig,
    key_mode: KeyMode,
    button: KeyButton,
) -> Vec<BindingConfigEntry> {
    match button {
        KeyButton::Key(_) | KeyButton::Scratch(..) => {
            resolve_play_bindings_with_markers(input, key_mode)
                .unwrap_or_else(|_| default_play_bindings(key_mode))
        }
        KeyButton::Action(_) | KeyButton::SideAction(..) => input.ui.bindings.clone(),
    }
}

/// ボタンの枠の内容。
pub fn key_button_slots(
    input: &ProfileInputConfig,
    key_mode: KeyMode,
    button: KeyButton,
) -> Vec<Option<BindingConfigEntry>> {
    let bindings = button_bindings(input, key_mode, button);
    slot_layout(&bindings, button)
        .into_iter()
        .map(|index| index.map(|index| bindings[index].clone()))
        .collect()
}

/// いま見えている並びを `slot` に書き、編集してもほかの枠が動かないようにする。
fn stamp_slots(bindings: &mut [BindingConfigEntry], layout: &[Option<usize>]) {
    for (slot, index) in layout.iter().enumerate() {
        if let Some(index) = *index {
            bindings[index].slot = u8::try_from(slot).ok();
        }
    }
}

/// 枠の entry を外す。両方向に効くスクラッチの entry は、もう一方の向きに残す。
fn take_entry(
    bindings: &mut Vec<BindingConfigEntry>,
    index: usize,
    button: KeyButton,
) -> BindingConfigEntry {
    if let KeyButton::Scratch(_, direction) = button
        && entry_scratch_direction(&bindings[index]).is_none()
    {
        bindings[index].scratch = Some(match direction {
            ScratchDirection::Up => ScratchDirectionConfig::Down,
            ScratchDirection::Down => ScratchDirectionConfig::Up,
        });
        return bindings[index].clone();
    }
    bindings.remove(index)
}

/// キーボードの主・副の目印を枠の順に付け直す。選曲の設定フォルダはこの2件を表示する。
fn retag_keyboard(bindings: &mut [BindingConfigEntry], button: KeyButton) {
    let ordered: Vec<usize> = slot_layout(bindings, button)
        .into_iter()
        .flatten()
        .filter(|&index| bindings[index].device == "keyboard")
        .collect();
    for (order, index) in ordered.into_iter().enumerate() {
        bindings[index].keyboard_slot = match order {
            0 => Some(KeyboardBindingSlotConfig::Primary),
            1 => Some(KeyboardBindingSlotConfig::Secondary),
            _ => None,
        };
    }
}

fn button_controller_device(key_mode: KeyMode, button: KeyButton) -> String {
    match button {
        KeyButton::Key(lane) | KeyButton::Scratch(lane, _) => {
            controller_slot_for_lane(key_mode, lane).device().to_string()
        }
        KeyButton::Action(_) => "gamepad".to_string(),
        KeyButton::SideAction(_, player) => format!("gamepad{player}"),
    }
}

fn button_lane_is_active(key_mode: KeyMode, button: KeyButton) -> bool {
    match button {
        KeyButton::Key(lane) | KeyButton::Scratch(lane, _) => {
            key_mode.active_lanes().contains(&lane_from_config(lane))
        }
        KeyButton::Action(_) | KeyButton::SideAction(..) => true,
    }
}

fn persist_button_bindings(
    input: &mut ProfileInputConfig,
    key_mode: KeyMode,
    button: KeyButton,
    bindings: Vec<BindingConfigEntry>,
) -> Result<(), InheritError> {
    match button {
        KeyButton::Key(_) | KeyButton::Scratch(..) => persist_bindings(input, key_mode, bindings),
        KeyButton::Action(_) | KeyButton::SideAction(..) => {
            input.ui.bindings = bindings;
            Ok(())
        }
    }
}

/// 枠 `index` に入力を入れる。割り当てられるかは [`key_button_rejection`] で先に確かめる。
pub fn assign_key_button_slot(
    input: &mut ProfileInputConfig,
    key_mode: KeyMode,
    button: KeyButton,
    index: usize,
    key: &CapturedKey,
) -> Result<(), InheritError> {
    if !button_lane_is_active(key_mode, button) {
        return Ok(());
    }
    let mut bindings = button_bindings(input, key_mode, button);
    let layout = slot_layout(&bindings, button);
    stamp_slots(&mut bindings, &layout);
    if let Some(current) = layout.get(index).copied().flatten() {
        take_entry(&mut bindings, current, button);
    }

    let (device, control) = match key {
        CapturedKey::Keyboard(control) => ("keyboard".to_string(), control),
        CapturedKey::Controller(control) => (button_controller_device(key_mode, button), control),
        CapturedKey::Midi(control) => ("midi".to_string(), control),
    };
    let lane = match button {
        KeyButton::Key(lane) | KeyButton::Scratch(lane, _) => Some(lane),
        KeyButton::Action(_) | KeyButton::SideAction(..) => None,
    };
    let action = match button {
        KeyButton::Action(action) | KeyButton::SideAction(action, _) => Some(action),
        KeyButton::Key(_) | KeyButton::Scratch(..) => None,
    };

    if is_gamepad_device(&device) {
        if let Some(lane) = lane {
            if is_side_specific_gamepad_device(&device) {
                // DP の共通コントローラーの割り当ては、そのレーンの側の割り当てにする。
                // 共通のまま残すと、選曲では側の割り当てに隠れて効かなくなる。
                for entry in bindings.iter_mut().filter(|entry| {
                    entry.lane == Some(lane)
                        && entry.device.eq_ignore_ascii_case("gamepad")
                        && !entry.control.is_empty()
                }) {
                    entry.device = device.clone();
                }
            }
            bindings.retain(|entry| {
                !(entry.lane == Some(lane)
                    && entry.control.is_empty()
                    && (entry.device.eq_ignore_ascii_case(&device)
                        || entry.device.eq_ignore_ascii_case("gamepad")
                        || device == "gamepad" && is_gamepad_device(&entry.device)))
            });
        } else {
            bindings.retain(|entry| {
                !(entry.action == action
                    && entry.control.is_empty()
                    && entry.device.eq_ignore_ascii_case(&device))
            });
        }
    }

    bindings.push(BindingConfigEntry {
        device,
        control: control.clone(),
        keyboard_slot: None,
        slot: u8::try_from(index).ok(),
        lane,
        action,
        scratch: match button {
            KeyButton::Scratch(_, ScratchDirection::Up) => Some(ScratchDirectionConfig::Up),
            KeyButton::Scratch(_, ScratchDirection::Down) => Some(ScratchDirectionConfig::Down),
            _ => None,
        },
    });
    retag_keyboard(&mut bindings, button);
    persist_button_bindings(input, key_mode, button, bindings)
}

/// 枠 `index` を空にする。空の枠なら何もしない。
pub fn clear_key_button_slot(
    input: &mut ProfileInputConfig,
    key_mode: KeyMode,
    button: KeyButton,
    index: usize,
) -> Result<(), InheritError> {
    if !button_lane_is_active(key_mode, button) {
        return Ok(());
    }
    let mut bindings = button_bindings(input, key_mode, button);
    let layout = slot_layout(&bindings, button);
    let Some(current) = layout.get(index).copied().flatten() else {
        return Ok(());
    };
    stamp_slots(&mut bindings, &layout);
    let removed = take_entry(&mut bindings, current, button);
    retag_keyboard(&mut bindings, button);

    match button {
        KeyButton::Key(lane) | KeyButton::Scratch(lane, _) => {
            let lane_has_controller = bindings
                .iter()
                .any(|entry| entry.lane == Some(lane) && is_gamepad_device(&entry.device));
            let lane_is_empty = !bindings.iter().any(|entry| entry.lane == Some(lane));
            // 最後のコントローラーを外したら、7K / 14K の間で継承しない marker を残す。
            // レーンが空になると親のモードや既定値に戻る場合も、marker で未割り当てにする。
            let removed_last_controller =
                is_gamepad_device(&removed.device) && !lane_has_controller;
            let would_reappear =
                lane_is_empty && (inherits_bindings(key_mode) || bindings.is_empty());
            if removed_last_controller || would_reappear {
                bindings.push(gamepad_play_binding_for_device(
                    &button_controller_device(key_mode, button),
                    "",
                    lane,
                ));
            }
        }
        KeyButton::SideAction(action, _) => {
            let device = button_controller_device(key_mode, button);
            if !bindings.iter().any(|entry| {
                entry.action == Some(action) && entry.device.eq_ignore_ascii_case(&device)
            }) {
                // 個別設定の未割り当て。共通のコントローラー設定へは戻さない。
                bindings.push(write::action_binding_for_device(&device, "", action, None));
            }
        }
        KeyButton::Action(_) => {}
    }
    persist_button_bindings(input, key_mode, button, bindings)
}

fn inherits_bindings(key_mode: KeyMode) -> bool {
    matches!(key_mode, KeyMode::K4 | KeyMode::K5 | KeyMode::K6 | KeyMode::K10)
}

/// そのモードのレーンの割り当てを、すべて既定に戻す。ほかのモードと操作の割り当ては変えない。
///
/// 4K / 5K / 6K / 10K の既定は、親のモード (7K / 14K) の引き継ぎ。
pub fn restore_key_mode_to_defaults(input: &mut ProfileInputConfig, key_mode: KeyMode) {
    let key = key_mode.play_map_key();
    let hispeed = input.play.remove(key).map(|config| config.hispeed).unwrap_or_default();
    let mut bindings = Vec::new();
    // 24K / 48K の既定は MIDI で、設定を消せば戻る。ほかの独立モードは MIDI の既定も入れる。
    if !inherits_bindings(key_mode) && !key_mode.is_keyboard() {
        bindings = default_play_bindings(key_mode);
        bindings.extend(default_midi_play_bindings(key_mode));
    }
    if !bindings.is_empty() || !hispeed.is_empty() {
        input
            .play
            .insert(key.to_string(), PlayModeInputConfig { inherit: None, bindings, hispeed });
    }
}

/// そのモードのレーンの割り当てを、すべて空にする。
pub fn clear_key_mode(input: &mut ProfileInputConfig, key_mode: KeyMode) {
    let bindings = lane_entries_for_key_mode(key_mode)
        .into_iter()
        .map(|lane| {
            gamepad_play_binding_for_device(
                controller_slot_for_lane(key_mode, lane).device(),
                "",
                lane,
            )
        })
        .collect();
    let config = input.play.entry(key_mode.play_map_key().to_string()).or_default();
    config.inherit = None;
    config.bindings = bindings;
}

/// E1〜E4 と各画面の操作の割り当てを、すべて既定に戻す。
pub fn restore_all_action_defaults(input: &mut ProfileInputConfig) {
    input.ui.bindings = default_action_bindings();
}

#[cfg(test)]
#[path = "buttons_tests.rs"]
mod tests;
