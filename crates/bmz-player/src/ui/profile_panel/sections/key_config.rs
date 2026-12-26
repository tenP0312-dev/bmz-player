use super::*;
use crate::config::key_config::{
    ActionControllerBinding, COMMON_ACTIONS, KEY_CONFIG_MODES, KeyBindingSlot, KeyBindingTarget,
    KeyButton, PLAY_ACTIONS, SELECT_ACTIONS, ScratchDirection, action_controller_binding,
    action_label, format_play_binding, key_button_conflict_description, key_button_slots,
    lane_label_for_key_mode,
};
use crate::config::profile_config::{BindingConfigEntry, InputActionConfig};

mod picture;

const E_ACTIONS: [InputActionConfig; 4] =
    [InputActionConfig::E1, InputActionConfig::E2, InputActionConfig::E3, InputActionConfig::E4];

const SLOT_HEIGHT: f32 = 36.0;
const SLOT_MIN_WIDTH: f32 = 62.0;
const SLOT_MAX_WIDTH: f32 = 92.0;
const LABEL_WIDTH: f32 = 130.0;

pub(in crate::ui::profile_panel) fn build_profile_key_config_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    SettingsSection::new(SettingsPage::KeyConfig, tr!(section.text, "profile-key-config-title"))
        .scope(tr!(section.text, "settings-scope-profile"))
        .id_salt("profile_key_config")
        .show(ui, |ui| {
            if !section.unrestricted {
                section.key_config.listening = None;
                section.key_config.confirm = None;
                ui.label(tr!(section.text, "profile-key-config-unavailable"));
                return;
            }

            build_mode_selector(ui, section);
            ui.label(tr!(section.text, "profile-key-config-help"));
            build_inherit_note(ui, section);
            ui.add_space(4.0);
            picture::build(ui, section);
            build_mode_buttons(ui, section);
            build_selected_button(ui, section);

            ui.separator();
            build_actions(ui, section);

            // 右クリックでも入力待ちをやめる。
            if ui.input(|input| input.pointer.secondary_clicked()) {
                section.key_config.listening = None;
            }
        });
}

fn build_mode_selector(ui: &mut egui::Ui, section: &mut ProfileSectionContext<'_>) {
    ui.horizontal_wrapped(|ui| {
        for &key_mode in KEY_CONFIG_MODES {
            let selected = section.key_config.key_mode == key_mode;
            if ui.selectable_label(selected, key_mode.as_str()).clicked() && !selected {
                section.key_config.key_mode = key_mode;
                section.key_config.selected = None;
                section.key_config.listening = None;
                section.key_config.confirm = None;
                section.key_config.status = None;
            }
        }
    });
}

fn build_inherit_note(ui: &mut egui::Ui, section: &ProfileSectionContext<'_>) {
    let parent = match section.key_config.key_mode {
        KeyMode::K4 | KeyMode::K5 | KeyMode::K6 => KeyMode::K7,
        KeyMode::K10 => KeyMode::K14,
        _ => return,
    };
    ui.weak(tr!(
        section.text,
        "profile-key-config-inherit-note",
        "mode" => section.key_config.key_mode.as_str(),
        "parent" => parent.as_str(),
    ));
}

/// 「既定に戻す」「全部消す」と、その確認。
fn build_mode_buttons(ui: &mut egui::Ui, section: &mut ProfileSectionContext<'_>) {
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for (confirm, key) in [
            (EguiKeyConfigConfirm::RestoreKeyMode, "profile-key-config-defaults"),
            (EguiKeyConfigConfirm::ClearKeyMode, "profile-key-config-clear-all"),
        ] {
            if ui.button(section.text.text(key)).clicked() {
                ask_confirm(section, confirm);
            }
        }
    });
    let mode = section.key_config.key_mode;
    match section.key_config.confirm {
        Some(EguiKeyConfigConfirm::RestoreKeyMode) => {
            let message =
                tr!(section.text, "profile-key-config-confirm-defaults", "mode" => mode.as_str());
            build_confirm(
                ui,
                section,
                message,
                EguiKeyConfigAction::RestoreKeyMode { key_mode: mode },
            );
        }
        Some(EguiKeyConfigConfirm::ClearKeyMode) => {
            let message =
                tr!(section.text, "profile-key-config-confirm-clear", "mode" => mode.as_str());
            build_confirm(
                ui,
                section,
                message,
                EguiKeyConfigAction::ClearKeyMode { key_mode: mode },
            );
        }
        _ => {}
    }
}

fn ask_confirm(section: &mut ProfileSectionContext<'_>, confirm: EguiKeyConfigConfirm) {
    section.key_config.confirm = Some(confirm);
    section.key_config.listening = None;
    section.key_config.status = None;
}

fn build_confirm(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
    message: String,
    action: EguiKeyConfigAction,
) {
    ui.group(|ui| {
        ui.colored_label(ui.visuals().warn_fg_color, message);
        ui.horizontal(|ui| {
            if ui.button(tr!(section.text, "profile-key-config-confirm")).clicked() {
                section.key_config.confirm = None;
                section.key_config_action = Some(action);
            }
            if ui.button(tr!(section.text, "common-cancel")).clicked() {
                section.key_config.confirm = None;
            }
        });
    });
}

/// 絵で選んだボタンの枠。
fn build_selected_button(ui: &mut egui::Ui, section: &mut ProfileSectionContext<'_>) {
    ui.add_space(6.0);
    let Some(button) = section.key_config.selected else {
        ui.weak(tr!(section.text, "profile-key-config-select-button"));
        build_status(ui, section);
        return;
    };
    let label = button_label(section.key_config.key_mode, button);
    ui.strong(tr!(section.text, "profile-key-config-button-slots", "button" => label));
    ui.push_id("selected", |ui| {
        build_slots(ui, section, button);
        build_slot_footer(ui, section, button);
    });
}

fn button_label(key_mode: KeyMode, button: KeyButton) -> String {
    match button {
        KeyButton::Key(lane) => lane_label_for_key_mode(key_mode, lane).to_string(),
        KeyButton::Scratch(lane, direction) => format!(
            "{} {}",
            lane_label_for_key_mode(key_mode, lane),
            match direction {
                ScratchDirection::Up => "UP",
                ScratchDirection::Down => "DOWN",
            }
        ),
        KeyButton::Action(InputActionConfig::E1) => "E1 (START)".to_string(),
        KeyButton::Action(InputActionConfig::E2) => "E2 (SELECT)".to_string(),
        KeyButton::Action(action) => action_label(action).to_string(),
        KeyButton::SideAction(action, player) => format!("{} ({player}P)", action_label(action)),
    }
}

/// 枠に出す文字。キーボード以外は機器の印を付ける。
pub(super) fn entry_label(entry: &BindingConfigEntry) -> String {
    match entry.device.to_ascii_lowercase().as_str() {
        "keyboard" => entry.control.clone(),
        "gamepad" => format!("PAD {}", entry.control),
        "midi" => format!("MIDI {}", entry.control),
        device => match device.strip_prefix("gamepad") {
            Some(player) => format!("{player}P {}", entry.control),
            None => format!("{} {}", device.to_ascii_uppercase(), entry.control),
        },
    }
}

fn entry_held(section: &ProfileSectionContext<'_>, entry: &BindingConfigEntry) -> bool {
    section.key_config.monitor.is_held(&entry.device, &entry.control)
}

/// 枠を1段に並べる数と、枠の幅。8個が入らない幅では 4 列、2 列にする。
fn slot_columns(width: f32, spacing: f32) -> (usize, f32) {
    let fits = |columns: usize| (width - spacing * (columns - 1) as f32) / columns as f32;
    let columns = [8, 4].into_iter().find(|&columns| fits(columns) >= SLOT_MIN_WIDTH).unwrap_or(2);
    (columns, fits(columns).clamp(40.0, SLOT_MAX_WIDTH))
}

/// 1つのボタンの枠を並べる。9個以上の割り当てがあれば、その分も並べる。
fn build_slots(ui: &mut egui::Ui, section: &mut ProfileSectionContext<'_>, button: KeyButton) {
    let key_mode = section.key_config.key_mode;
    let slots = key_button_slots(&section.profile.input, key_mode, button);
    let (columns, width) = slot_columns(ui.available_width(), ui.spacing().item_spacing.x);
    ui.vertical(|ui| {
        for (row, chunk) in slots.chunks(columns).enumerate() {
            ui.horizontal(|ui| {
                for (column, entry) in chunk.iter().enumerate() {
                    let index = row * columns + column;
                    let slot = EguiKeyConfigSlot { key_mode, button, index };
                    build_slot(ui, section, slot, entry.as_ref(), width);
                }
            });
        }
    });
}

fn build_slot(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
    slot: EguiKeyConfigSlot,
    entry: Option<&BindingConfigEntry>,
    width: f32,
) {
    let listening = section.key_config.listening == Some(slot);
    let conflict = entry.and_then(|e| {
        key_button_conflict_description(section.profile, slot.key_mode, slot.button, e)
    });
    let mut text = entry
        .map(entry_label)
        .unwrap_or_else(|| if listening { "…".to_string() } else { format!("{}", slot.index + 1) });
    if conflict.is_some() {
        text = format!("⚠ {text}");
    }
    let mut rich = egui::RichText::new(text).size(11.5);
    if conflict.is_some() {
        rich = rich.color(ui.visuals().warn_fg_color);
    } else if entry.is_none() {
        rich = rich.weak();
    }
    let mut widget = egui::Button::new(rich).selected(listening).wrap();
    if entry.is_some_and(|e| entry_held(section, e)) {
        widget = widget.fill(picture::HELD_COLOR);
    }
    if listening {
        widget = widget.stroke(egui::Stroke::new(2.0_f32, ui.visuals().selection.stroke.color));
    }
    let mut response = ui.add_sized([width, SLOT_HEIGHT], widget);
    if let Some(entry) = entry {
        let mut hover = entry_label(entry);
        if let Some(conflict) = conflict {
            hover = format!("{hover}\n{conflict}");
        }
        response = response.on_hover_text(hover);
    }
    if response.clicked() {
        section.key_config.listening = (!listening).then_some(slot);
        section.key_config.confirm = None;
        section.key_config.status = None;
    }
}

/// 枠の下に出す、引き継ぎの表示と入力待ちの操作。
fn build_slot_footer(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
    button: KeyButton,
) {
    if let Some(inherited) = inherited_controller_text(section, button) {
        ui.weak(inherited);
    }
    let Some(slot) = section.key_config.listening.filter(|slot| slot.button == button) else {
        return;
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!(section.text, "profile-key-config-listening"));
        if ui.button(tr!(section.text, "profile-key-config-clear")).clicked() {
            section.key_config_action = Some(EguiKeyConfigAction::Clear { slot });
        }
    });
    build_status(ui, section);
}

fn build_status(ui: &mut egui::Ui, section: &ProfileSectionContext<'_>) {
    if let Some(status) = &section.key_config.status {
        let color =
            if status.error { egui::Color32::LIGHT_RED } else { egui::Color32::LIGHT_GREEN };
        ui.colored_label(color, &status.message);
    }
}

/// コントローラーの設定がなく、別の設定を使っているときの説明。
fn inherited_controller_text(
    section: &ProfileSectionContext<'_>,
    button: KeyButton,
) -> Option<String> {
    let key_mode = section.key_config.key_mode;
    let target = match button {
        KeyButton::Key(lane) => KeyBindingTarget::Key {
            lane,
            slot: crate::config::key_config::controller_slot_for_lane(key_mode, lane),
        },
        KeyButton::Scratch(lane, direction) => KeyBindingTarget::Scratch {
            lane,
            direction,
            slot: crate::config::key_config::controller_slot_for_lane(key_mode, lane),
        },
        KeyButton::SideAction(action, player) => {
            let slot = if player == 1 {
                KeyBindingSlot::Controller1P
            } else {
                KeyBindingSlot::Controller2P
            };
            if !matches!(
                action_controller_binding(&section.profile.input, action, slot),
                ActionControllerBinding::Inherit(_)
            ) {
                return None;
            }
            return Some(format_play_binding(
                section.profile,
                key_mode,
                KeyBindingTarget::Action { action, slot },
            ));
        }
        KeyButton::Action(_) => return None,
    };
    let text = format_play_binding(section.profile, key_mode, target);
    text.starts_with("(SELECT").then_some(text)
}

/// E1〜E4 と各画面の操作。
fn build_actions(ui: &mut egui::Ui, section: &mut ProfileSectionContext<'_>) {
    ui.strong(tr!(section.text, "profile-key-config-actions"));
    build_action_group(
        ui,
        section,
        "settings-category-common",
        COMMON_ACTIONS.iter().map(|&action| KeyButton::Action(action)).collect(),
    );
    egui::CollapsingHeader::new(tr!(section.text, "profile-key-config-side-actions"))
        .id_salt("profile_key_config_side_actions")
        .show(ui, |ui| {
            for player in [1, 2] {
                for action in E_ACTIONS {
                    build_action_row(ui, section, KeyButton::SideAction(action, player));
                }
            }
        });
    build_action_group(
        ui,
        section,
        "settings-nav-select",
        SELECT_ACTIONS.iter().map(|&action| KeyButton::Action(action)).collect(),
    );
    build_action_group(
        ui,
        section,
        "settings-nav-play",
        PLAY_ACTIONS.iter().map(|&action| KeyButton::Action(action)).collect(),
    );
    if section.key_config.key_mode == KeyMode::K8 {
        build_eight_key_hispeed_rows(ui, section);
    }

    ui.add_space(4.0);
    if ui.button(tr!(section.text, "profile-key-config-actions-defaults")).clicked() {
        ask_confirm(section, EguiKeyConfigConfirm::RestoreActions);
    }
    if section.key_config.confirm == Some(EguiKeyConfigConfirm::RestoreActions) {
        let message = tr!(section.text, "profile-key-config-confirm-actions");
        build_confirm(ui, section, message, EguiKeyConfigAction::RestoreActions);
    }
}

fn build_action_group(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
    title: &str,
    buttons: Vec<KeyButton>,
) {
    ui.add_space(4.0);
    ui.label(section.text.text(title));
    for button in buttons {
        build_action_row(ui, section, button);
    }
}

fn build_action_row(ui: &mut egui::Ui, section: &mut ProfileSectionContext<'_>, button: KeyButton) {
    ui.push_id(("action", button), |ui| {
        let label = button_label(section.key_config.key_mode, button);
        // 狭い画面では、名前を枠の上に出す。
        if ui.available_width() < LABEL_WIDTH + 4.0 * SLOT_MIN_WIDTH + 40.0 {
            ui.label(label);
            build_slots(ui, section, button);
        } else {
            ui.horizontal_top(|ui| {
                // `add_sized` は文字を両端揃えにするので、左寄せの枠を確保する。
                ui.allocate_ui_with_layout(
                    egui::vec2(LABEL_WIDTH, SLOT_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(LABEL_WIDTH);
                        ui.add(egui::Label::new(label).wrap());
                    },
                );
                build_slots(ui, section, button);
            });
        }
        // 絵で選んだボタンと同じものは、絵の下だけに操作を出す。
        if section.key_config.selected != Some(button) {
            build_slot_footer(ui, section, button);
        }
    });
}

fn build_eight_key_hispeed_rows(ui: &mut egui::Ui, section: &mut ProfileSectionContext<'_>) {
    ui.add_space(4.0);
    ui.label(tr!(section.text, "profile-key-config-8k-hispeed"));
    egui::Grid::new("profile_key_config_8k_hispeed")
        .num_columns(3)
        .striped(true)
        .spacing([8.0, 4.0])
        .show(ui, |ui| {
            for &entry_id in crate::config::settings_registry::SettingsEntryId::HISPEED_8K_ENTRIES {
                ui.label(entry_id.label());
                let current = crate::config::settings_registry::format_settings_value(
                    section.profile,
                    entry_id,
                );
                let up = current == "UP";
                if ui.selectable_label(up, "UP").clicked() && !up {
                    section.key_config_action =
                        Some(EguiKeyConfigAction::ToggleEightKeyHispeed { entry_id });
                }
                if ui.selectable_label(!up, "DOWN").clicked() && up {
                    section.key_config_action =
                        Some(EguiKeyConfigAction::ToggleEightKeyHispeed { entry_id });
                }
                ui.end_row();
            }
        });
}
