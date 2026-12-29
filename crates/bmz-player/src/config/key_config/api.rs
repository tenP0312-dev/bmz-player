use super::*;

/// 指定スロットへキーボード / コントローラー割り当てを更新する。
pub fn apply_play_binding(
    input: &mut ProfileInputConfig,
    key_mode: KeyMode,
    target: KeyBindingTarget,
    control: &str,
) -> Result<(), crate::config::play_input::InheritError> {
    if let KeyBindingTarget::Action { action, slot } = target {
        apply_action_binding(input, action, slot, control);
        return Ok(());
    }

    let lane = lane_for_target(target);
    if !key_mode.active_lanes().contains(&lane_from_config(lane)) {
        return Ok(());
    }

    let mut bindings = resolve_play_bindings_with_markers(input, key_mode)?;
    set_lane_target(&mut bindings, target, Some(control));

    persist_bindings(input, key_mode, bindings)
}

/// 指定スロットの割り当てを削除する。
pub fn clear_play_binding(
    input: &mut ProfileInputConfig,
    key_mode: KeyMode,
    target: KeyBindingTarget,
) -> Result<(), crate::config::play_input::InheritError> {
    if let KeyBindingTarget::Action { action, slot } = target {
        clear_action_binding(input, action, slot);
        return Ok(());
    }

    let lane = lane_for_target(target);
    if !key_mode.active_lanes().contains(&lane_from_config(lane)) {
        return Ok(());
    }

    let mut bindings = resolve_play_bindings_with_markers(input, key_mode)?;

    // 明示的に未割り当てのコントローラーのレーンをもう一度外すと、marker を消して
    // 「設定なし (継承)」へ戻す。
    if target.slot().is_controller()
        && has_lane_unassigned_marker(&bindings, lane, target.slot().device())
    {
        remove_lane_unassigned_marker(&mut bindings, lane, target.slot().device());
        return persist_bindings(input, key_mode, bindings);
    }

    set_lane_target(&mut bindings, target, None);

    persist_bindings(input, key_mode, bindings)
}

/// 現在表示中のグループとスロットの行をデフォルトへ戻す。
pub fn restore_action_group_defaults(
    input: &mut ProfileInputConfig,
    group: KeyBindingGroup,
    slot: KeyBindingSlot,
) {
    for target in key_binding_targets_for_group(group, slot) {
        restore_action_target_default(input, target);
    }
}

/// 共通操作（E1〜E4・ショートカット）の1スロットを既定へ戻す。
fn restore_action_target_default(input: &mut ProfileInputConfig, target: KeyBindingTarget) {
    let KeyBindingTarget::Action { action, slot } = target else {
        unreachable!("action target expected");
    };
    // 1P / 2P の個別設定は既定値が無いので、個別設定を消して共通設定の継承へ戻す。
    if is_side_specific_gamepad_device(slot.device()) {
        remove_action_exact_device_bindings(input, action, slot.device());
        return;
    }
    let defaults = crate::config::profile_config::default_ui_bindings();
    let default_control = defaults.iter().find_map(|entry| {
        if entry.action != Some(action) || !device_matches(&entry.device, slot.device()) {
            return None;
        }
        match slot {
            KeyBindingSlot::KeyboardPrimary => (entry.keyboard_slot.is_none()
                || entry.keyboard_slot == Some(KeyboardBindingSlotConfig::Primary))
            .then(|| entry.control.clone()),
            KeyBindingSlot::KeyboardSecondary => (entry.keyboard_slot
                == Some(KeyboardBindingSlotConfig::Secondary))
            .then(|| entry.control.clone()),
            KeyBindingSlot::Controller
            | KeyBindingSlot::Controller1P
            | KeyBindingSlot::Controller2P
            | KeyBindingSlot::Midi => Some(entry.control.clone()),
        }
    });
    match default_control {
        Some(control) => apply_play_binding(input, KeyMode::K7, target, &control)
            .expect("default action binding is valid"),
        None => {
            clear_play_binding(input, KeyMode::K7, target).expect("default action binding is valid")
        }
    }
}

/// 現在表示中のキーモードと入力スロットだけをデフォルトへ戻す。
pub fn restore_key_mode_defaults(
    input: &mut ProfileInputConfig,
    key_mode: KeyMode,
    slot: KeyBindingSlot,
) -> Result<(), crate::config::play_input::InheritError> {
    if slot == KeyBindingSlot::Midi {
        let mut bindings = resolve_play_bindings_with_markers(input, key_mode)?;
        bindings.retain(|entry| !entry.device.eq_ignore_ascii_case("midi"));
        bindings.extend(crate::config::play_input::default_midi_play_bindings(key_mode));
        return persist_bindings(input, key_mode, bindings);
    }
    for target in key_mode_binding_targets(key_mode, slot) {
        restore_play_binding_default(input, key_mode, target)?;
    }
    Ok(())
}

/// 1スロットだけをデフォルトへ戻す。
///
/// 既定値が無いスロットは割り当てを外す。既定値が無いコントローラーのレーンは、
/// 明示的な未割り当てではなく「設定なし (継承)」へ戻す。
pub fn restore_play_binding_default(
    input: &mut ProfileInputConfig,
    key_mode: KeyMode,
    target: KeyBindingTarget,
) -> Result<(), crate::config::play_input::InheritError> {
    if matches!(target, KeyBindingTarget::Action { .. }) {
        restore_action_target_default(input, target);
        return Ok(());
    }
    // コントローラーと MIDI の行は、表示しているすべての割り当てを既定に置き換える。
    if !target.slot().is_keyboard() {
        let lane = lane_for_target(target);
        let mut bindings = resolve_play_bindings_with_markers(input, key_mode)?;
        let direction = match target {
            KeyBindingTarget::Scratch { direction, .. } => Some(match direction {
                ScratchDirection::Up => ScratchDirectionConfig::Up,
                ScratchDirection::Down => ScratchDirectionConfig::Down,
            }),
            _ => None,
        };
        bindings.retain(|entry| {
            !(entry.lane == Some(lane)
                && device_matches(&entry.device, target.slot().device())
                && !entry.control.is_empty()
                && (direction.is_none() || entry.scratch == direction))
        });
        persist_bindings(input, key_mode, bindings)?;
    }
    let default_input = crate::config::play_input::default_profile_input();
    let defaults = resolve_play_bindings(&default_input, key_mode)?;
    match default_control_for_target(&defaults, target) {
        Some(control) => apply_play_binding(input, key_mode, target, &control)?,
        None => {
            clear_play_binding(input, key_mode, target)?;
            if target.slot().is_controller() {
                let lane = lane_for_target(target);
                let mut bindings = resolve_play_bindings_with_markers(input, key_mode)?;
                if has_lane_unassigned_marker(&bindings, lane, target.slot().device()) {
                    remove_lane_unassigned_marker(&mut bindings, lane, target.slot().device());
                    persist_bindings(input, key_mode, bindings)?;
                }
            }
        }
    }
    Ok(())
}

fn default_control_for_target(
    defaults: &[BindingConfigEntry],
    target: KeyBindingTarget,
) -> Option<String> {
    match target {
        KeyBindingTarget::Key { lane, slot } => defaults.iter().find_map(|entry| {
            (entry.lane == Some(lane)
                && entry.action.is_none()
                && device_matches(&entry.device, slot.device())
                && (slot.is_controller()
                    || match slot {
                        KeyBindingSlot::KeyboardPrimary => {
                            entry.keyboard_slot.is_none()
                                || entry.keyboard_slot == Some(KeyboardBindingSlotConfig::Primary)
                        }
                        KeyBindingSlot::KeyboardSecondary => {
                            entry.keyboard_slot == Some(KeyboardBindingSlotConfig::Secondary)
                        }
                        _ => unreachable!(),
                    }))
            .then(|| entry.control.clone())
        }),
        KeyBindingTarget::Scratch { lane, direction, slot } => defaults.iter().find_map(|entry| {
            (entry.lane == Some(lane)
                && entry.action.is_none()
                && entry.scratch
                    == Some(match direction {
                        ScratchDirection::Up => ScratchDirectionConfig::Up,
                        ScratchDirection::Down => ScratchDirectionConfig::Down,
                    })
                && device_matches(&entry.device, slot.device())
                && (slot.is_controller()
                    || match slot {
                        KeyBindingSlot::KeyboardPrimary => {
                            entry.keyboard_slot.is_none()
                                || entry.keyboard_slot == Some(KeyboardBindingSlotConfig::Primary)
                        }
                        KeyBindingSlot::KeyboardSecondary => {
                            entry.keyboard_slot == Some(KeyboardBindingSlotConfig::Secondary)
                        }
                        _ => unreachable!(),
                    }))
            .then(|| entry.control.clone())
        }),
        KeyBindingTarget::Action { .. } => None,
    }
}

pub fn snapshot_play_mode_config(
    input: &ProfileInputConfig,
    key_mode: KeyMode,
) -> Option<PlayModeInputConfig> {
    input.play.get(key_mode.play_map_key()).cloned()
}

pub fn restore_play_mode_config(
    input: &mut ProfileInputConfig,
    key_mode: KeyMode,
    config: Option<PlayModeInputConfig>,
) {
    match config {
        Some(config) => {
            input.play.insert(key_mode.play_map_key().to_string(), config);
        }
        None => {
            input.play.remove(key_mode.play_map_key());
        }
    }
}

pub(super) fn ensure_play_mode_config(
    input: &mut ProfileInputConfig,
    key_mode: KeyMode,
) -> &mut PlayModeInputConfig {
    input.play.entry(key_mode.play_map_key().to_string()).or_insert_with(|| PlayModeInputConfig {
        inherit: None,
        bindings: default_play_bindings(key_mode),
        ..Default::default()
    })
}

fn set_lane_target(
    bindings: &mut Vec<BindingConfigEntry>,
    target: KeyBindingTarget,
    control: Option<&str>,
) {
    match target {
        KeyBindingTarget::Key { lane, slot } if slot.is_keyboard() => {
            set_lane_keyboard_binding(bindings, lane, slot, control);
        }
        KeyBindingTarget::Key { lane, slot } => {
            set_lane_controller_binding(bindings, lane, slot.device(), control);
        }
        KeyBindingTarget::Scratch { lane, direction, slot } if slot.is_keyboard() => {
            set_scratch_keyboard_binding(bindings, lane, direction, slot, control);
        }
        KeyBindingTarget::Scratch { lane, direction, slot } => {
            set_scratch_controller_binding(bindings, lane, direction, slot.device(), control);
        }
        KeyBindingTarget::Action { .. } => unreachable!("action binding is handled by the caller"),
    }
}
