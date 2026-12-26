use super::*;

// 選曲の設定フォルダの枠 (主・副・コントローラー・MIDI) の書き換え。
//
// どれも1件だけを書き換え、同じボタンのほかの割り当ては残す。

/// [`read_keyboard_slots`] が主・副として表示する entry の添字。
fn keyboard_slot_indices(
    bindings: &[BindingConfigEntry],
    matches: &impl Fn(&BindingConfigEntry) -> bool,
) -> [Option<usize>; 2] {
    let mut slots = [None; 2];
    let mut untagged = Vec::new();
    for (index, entry) in bindings.iter().enumerate().filter(|(_, entry)| matches(entry)) {
        let tagged = match entry.keyboard_slot {
            Some(KeyboardBindingSlotConfig::Primary) => 0,
            Some(KeyboardBindingSlotConfig::Secondary) => 1,
            None => {
                untagged.push(index);
                continue;
            }
        };
        slots[tagged].get_or_insert(index);
    }
    for index in untagged {
        if let Some(free) = slots.iter_mut().find(|slot| slot.is_none()) {
            *free = Some(index);
        }
    }
    slots
}

/// 主または副の1件を書き換える。`control` が `None` なら外す。
fn set_keyboard_slot(
    bindings: &mut Vec<BindingConfigEntry>,
    matches: impl Fn(&BindingConfigEntry) -> bool,
    slot: KeyboardBindingSlotConfig,
    control: Option<&str>,
    new_entry: impl FnOnce(&str) -> BindingConfigEntry,
) {
    let indices = keyboard_slot_indices(bindings, &matches);
    // 片方を外しても、もう片方の表示位置が変わらないように目印を付ける。
    for (index, tag) in indices
        .into_iter()
        .zip([KeyboardBindingSlotConfig::Primary, KeyboardBindingSlotConfig::Secondary])
    {
        if let Some(index) = index {
            bindings[index].keyboard_slot = Some(tag);
        }
    }
    let current = indices[usize::from(slot == KeyboardBindingSlotConfig::Secondary)];
    match (current, control.filter(|value| !value.is_empty())) {
        (Some(index), Some(control)) => bindings[index].control = control.to_string(),
        (Some(index), None) => {
            bindings.remove(index);
        }
        (None, Some(control)) => {
            let mut entry = new_entry(control);
            entry.keyboard_slot = Some(slot);
            bindings.push(entry);
        }
        (None, None) => {}
    }
}

fn keyboard_slot_config(slot: KeyBindingSlot) -> KeyboardBindingSlotConfig {
    if slot == KeyBindingSlot::KeyboardSecondary {
        KeyboardBindingSlotConfig::Secondary
    } else {
        KeyboardBindingSlotConfig::Primary
    }
}

pub(super) fn set_lane_keyboard_binding(
    bindings: &mut Vec<BindingConfigEntry>,
    lane: LaneConfig,
    slot: KeyBindingSlot,
    control: Option<&str>,
) {
    set_keyboard_slot(
        bindings,
        |entry| entry.device == "keyboard" && entry.lane == Some(lane),
        keyboard_slot_config(slot),
        control,
        |control| play_binding(control, lane),
    );
}

pub(super) fn set_scratch_keyboard_binding(
    bindings: &mut Vec<BindingConfigEntry>,
    lane: LaneConfig,
    direction: ScratchDirection,
    slot: KeyBindingSlot,
    control: Option<&str>,
) {
    let tag = scratch_direction_config(direction);
    let is_keyboard =
        |entry: &BindingConfigEntry| entry.device == "keyboard" && entry.lane == Some(lane);
    // 向きの目印が無い旧 profile は、表示している4枠を向き付きの entry にしてから書き換える。
    if bindings.iter().any(|entry| is_keyboard(entry) && entry.scratch.is_none()) {
        let shown = read_scratch_keyboard_slots(bindings, lane);
        let mut undirected = 0;
        bindings.retain(|entry| {
            if !is_keyboard(entry) || entry.scratch.is_some() {
                return true;
            }
            undirected += 1;
            undirected > 4
        });
        for (control, direction, keyboard_slot) in [
            (shown.up_primary, ScratchDirection::Up, KeyboardBindingSlotConfig::Primary),
            (shown.down_primary, ScratchDirection::Down, KeyboardBindingSlotConfig::Primary),
            (shown.up_secondary, ScratchDirection::Up, KeyboardBindingSlotConfig::Secondary),
            (shown.down_secondary, ScratchDirection::Down, KeyboardBindingSlotConfig::Secondary),
        ] {
            let Some(control) = control else { continue };
            let tag = scratch_direction_config(direction);
            if !bindings.iter().any(|entry| {
                is_keyboard(entry) && entry.control == control && entry.scratch == Some(tag)
            }) {
                let mut entry = scratch_play_binding(&control, lane, tag);
                entry.keyboard_slot = Some(keyboard_slot);
                bindings.push(entry);
            }
        }
    }
    set_keyboard_slot(
        bindings,
        |entry| is_keyboard(entry) && entry.scratch == Some(tag),
        keyboard_slot_config(slot),
        control,
        |control| scratch_play_binding(control, lane, tag),
    );
}

fn scratch_direction_config(direction: ScratchDirection) -> ScratchDirectionConfig {
    match direction {
        ScratchDirection::Up => ScratchDirectionConfig::Up,
        ScratchDirection::Down => ScratchDirectionConfig::Down,
    }
}

/// そのレーンで、コントローラー / MIDI の枠に表示する entry か。
fn lane_device_entry(entry: &BindingConfigEntry, lane: LaneConfig, device: &str) -> bool {
    entry.lane == Some(lane)
        && device_matches_for_read(&entry.device, device)
        && !entry.control.is_empty()
}

/// 1P / 2P の枠へ書いたレーンに残る共通 (`gamepad`) の割り当てを、その側の割り当てにする。
fn move_wildcard_entries_to_side(
    bindings: &mut [BindingConfigEntry],
    lane: LaneConfig,
    device: &str,
) {
    if !is_side_specific_gamepad_device(device) {
        return;
    }
    for entry in bindings
        .iter_mut()
        .filter(|entry| entry.lane == Some(lane) && entry.device.eq_ignore_ascii_case("gamepad"))
    {
        entry.device = device.to_string();
    }
}

/// コントローラー / MIDI の枠を書き換える。`target` は表示中の entry の添字。
fn set_lane_device_entry(
    bindings: &mut Vec<BindingConfigEntry>,
    target: Option<usize>,
    lane: LaneConfig,
    device: &str,
    control: Option<&str>,
    scratch: Option<ScratchDirectionConfig>,
) {
    // 未割り当ての marker は作り直す。
    let marker = |entry: &BindingConfigEntry| {
        entry.lane == Some(lane)
            && entry.control.is_empty()
            && device_matches(&entry.device, device)
    };
    match (target, control.filter(|value| !value.is_empty())) {
        (Some(index), Some(control)) => {
            bindings[index].control = control.to_string();
            bindings[index].device = device.to_string();
            bindings[index].scratch = scratch;
        }
        (Some(index), None) => {
            bindings.remove(index);
        }
        (None, Some(control)) => {
            let mut entry = gamepad_play_binding_for_device(device, control, lane);
            entry.scratch = scratch;
            bindings.push(entry);
        }
        (None, None) => {}
    }
    bindings.retain(|entry| !marker(entry));
    move_wildcard_entries_to_side(bindings, lane, device);
    let has_entry = bindings
        .iter()
        .any(|entry| entry.lane == Some(lane) && device_matches(&entry.device, device));
    if !has_entry && is_gamepad_device(device) {
        // コントローラーのレーンを外したときは、`control = ""` の marker で
        // 「明示的な未割り当て」を残す。選曲入力の 7K / 14K 間のフォールバックを止める。
        bindings.push(gamepad_play_binding_for_device(device, "", lane));
    }
}

pub(super) fn set_lane_controller_binding(
    bindings: &mut Vec<BindingConfigEntry>,
    lane: LaneConfig,
    device: &str,
    control: Option<&str>,
) {
    let target = bindings.iter().position(|entry| lane_device_entry(entry, lane, device));
    set_lane_device_entry(bindings, target, lane, device, control, None);
}

pub(super) fn set_scratch_controller_binding(
    bindings: &mut Vec<BindingConfigEntry>,
    lane: LaneConfig,
    direction: ScratchDirection,
    device: &str,
    control: Option<&str>,
) {
    let shown = read_scratch_gamepad_slots_for_device(bindings, lane, device).get(direction);
    let target = shown.and_then(|shown| {
        let tag = scratch_direction_config(direction);
        let candidate = |entry: &BindingConfigEntry| {
            lane_device_entry(entry, lane, device) && entry.control == shown
        };
        bindings.iter().rposition(|entry| candidate(entry) && entry.scratch == Some(tag)).or_else(
            || bindings.iter().rposition(|entry| candidate(entry) && entry.scratch.is_none()),
        )
    });
    // 向きの目印が無く両方向に表示している entry は、もう一方の向きに残す。
    if let Some(index) = target
        && bindings[index].scratch.is_none()
        && !is_scratch_up_control(&bindings[index].control)
        && !is_scratch_down_control(&bindings[index].control)
    {
        bindings[index].scratch = Some(scratch_direction_config(match direction {
            ScratchDirection::Up => ScratchDirection::Down,
            ScratchDirection::Down => ScratchDirection::Up,
        }));
        set_lane_device_entry(
            bindings,
            None,
            lane,
            device,
            control,
            Some(scratch_direction_config(direction)),
        );
        return;
    }
    set_lane_device_entry(
        bindings,
        target,
        lane,
        device,
        control,
        Some(scratch_direction_config(direction)),
    );
}

pub(super) fn action_binding_for_device(
    device: &str,
    control: &str,
    action: InputActionConfig,
    keyboard_slot: Option<KeyboardBindingSlotConfig>,
) -> BindingConfigEntry {
    BindingConfigEntry {
        device: device.to_string(),
        control: control.to_string(),
        keyboard_slot,
        slot: None,
        lane: None,
        action: Some(action),
        scratch: None,
    }
}

/// アクションのコントローラー / MIDI の枠を書き換える。そのデバイスの entry だけを扱う。
///
/// 1P / 2P の個別設定で割り当てが無くなるときは、`control = ""` の entry を1件書き、
/// 共通設定を継承しない「明示的な未割り当て」を表す。
fn set_action_device_binding(
    input: &mut ProfileInputConfig,
    action: InputActionConfig,
    device: &str,
    control: Option<&str>,
) {
    let same = |entry: &BindingConfigEntry| {
        entry.action == Some(action) && entry.device.eq_ignore_ascii_case(device)
    };
    let target =
        input.ui.bindings.iter().position(|entry| same(entry) && !entry.control.is_empty());
    match (target, control.filter(|value| !value.is_empty())) {
        (Some(index), Some(control)) => input.ui.bindings[index].control = control.to_string(),
        (Some(index), None) => {
            input.ui.bindings.remove(index);
        }
        (None, Some(control)) => {
            input.ui.bindings.push(action_binding_for_device(device, control, action, None));
        }
        (None, None) => {}
    }
    input.ui.bindings.retain(|entry| !(same(entry) && entry.control.is_empty()));
    if is_side_specific_gamepad_device(device) && !input.ui.bindings.iter().any(same) {
        input.ui.bindings.push(action_binding_for_device(device, "", action, None));
    }
}

fn set_action_binding(
    input: &mut ProfileInputConfig,
    action: InputActionConfig,
    slot: KeyBindingSlot,
    control: Option<&str>,
) {
    if slot.is_keyboard() {
        set_keyboard_slot(
            &mut input.ui.bindings,
            |entry| entry.device == "keyboard" && entry.action == Some(action),
            keyboard_slot_config(slot),
            control,
            |control| action_binding_for_device("keyboard", control, action, None),
        );
    } else {
        // 共通・1P・2P は互いの entry を消さず、編集した側だけを書き換える。
        set_action_device_binding(input, action, slot.device(), control);
    }
}

pub(super) fn apply_action_binding(
    input: &mut ProfileInputConfig,
    action: InputActionConfig,
    slot: KeyBindingSlot,
    control: &str,
) {
    set_action_binding(input, action, slot, Some(control));
}

pub(super) fn clear_action_binding(
    input: &mut ProfileInputConfig,
    action: InputActionConfig,
    slot: KeyBindingSlot,
) {
    set_action_binding(input, action, slot, None);
}

pub(super) fn persist_bindings(
    input: &mut ProfileInputConfig,
    key_mode: KeyMode,
    bindings: Vec<BindingConfigEntry>,
) -> Result<(), crate::config::play_input::InheritError> {
    let config = ensure_play_mode_config(input, key_mode);
    config.inherit = None;
    config.bindings = bindings;
    Ok(())
}

pub(super) fn lane_for_target(target: KeyBindingTarget) -> LaneConfig {
    match target {
        KeyBindingTarget::Key { lane, .. } | KeyBindingTarget::Scratch { lane, .. } => lane,
        KeyBindingTarget::Action { .. } => LaneConfig::Key1,
    }
}
