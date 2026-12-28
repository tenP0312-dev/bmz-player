//! The SELECT panel of skins that declare `bmzSettingMenu`: the turntable moves between
//! items, black keys raise the value and white keys lower it.
use super::*;
use crate::setting_menu::{MAX_ITEMS, SettingMenuItem, choice_row};
use crate::ui::lr2_cycle_skin_item;
use bmz_render::scene::SettingMenuSnapshot;
use std::sync::Arc;

const REPEAT_DELAY: Duration = Duration::from_millis(400);
const REPEAT_INTERVAL: Duration = Duration::from_millis(60);
/// A number held for this many repeats moves faster.
const FAST_AFTER: u32 = 12;
const FAST_STEPS: u32 = 10;

#[derive(Default)]
pub(super) struct SettingMenuState {
    cursor: usize,
    items: Vec<SettingMenuItem>,
    /// Kept after closing, so the skin can fade the panel out with its values.
    snapshot: Option<Arc<SettingMenuSnapshot>>,
    held: Option<HeldValue>,
}

struct HeldValue {
    source: InputSource,
    direction: i32,
    next: Instant,
    repeats: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuInput {
    Move(i32),
    /// Numbers rise with 1. A choice list is vertical, so 1 goes to the row above.
    Value(i32),
    /// The next or previous value whatever its kind.
    Step(i32),
}

fn menu_input(control: &ResolvedControl) -> Option<MenuInput> {
    if control.is_nine_key()
        && let Some(lane) = control.nine_key_lane()
    {
        return match lane {
            Lane::Key3 => Some(MenuInput::Move(-1)),
            Lane::Key7 => Some(MenuInput::Move(1)),
            Lane::Key4 => Some(MenuInput::Value(-1)),
            Lane::Key6 => Some(MenuInput::Value(1)),
            _ => None,
        };
    }
    // Odd keys are white.
    if let Some(odd) = control.detail_value_direction() {
        return Some(MenuInput::Value(-odd));
    }
    if control.is_scratch_up() {
        return Some(MenuInput::Move(-1));
    }
    if control.is_scratch_down() {
        return Some(MenuInput::Move(1));
    }
    match control.standard()? {
        StandardKey::ArrowUp => Some(MenuInput::Move(-1)),
        StandardKey::ArrowDown => Some(MenuInput::Move(1)),
        StandardKey::ArrowLeft => Some(MenuInput::Step(-1)),
        StandardKey::ArrowRight => Some(MenuInput::Step(1)),
        _ => None,
    }
}

impl WinitApp {
    pub(super) fn select_skin_has_setting_menu(&self) -> bool {
        self.renderer
            .select_skin_document()
            .is_some_and(|document| !document.bmz_setting_menu.is_empty())
    }

    pub(super) fn setting_menu_active(&self) -> bool {
        self.select.select_option_panel == 2
            && self.select_skin_has_setting_menu()
            && self.detail_options_available()
    }

    pub(super) fn setting_menu_snapshot(&self) -> Option<Arc<SettingMenuSnapshot>> {
        if !self.select_skin_has_setting_menu() {
            return None;
        }
        self.select.setting_menu.snapshot.clone()
    }

    /// Reads the skin's list again. Called when the panel opens.
    pub(super) fn open_setting_menu(&mut self) {
        let Some(document) = self.renderer.select_skin_document() else { return };
        let items: Vec<_> = document
            .bmz_setting_menu
            .iter()
            .take(MAX_ITEMS)
            .map(|item| SettingMenuItem::parse(item))
            .collect();
        let menu = &mut self.select.setting_menu;
        menu.cursor = menu.cursor.min(items.len().saturating_sub(1));
        menu.items = items;
        menu.held = None;
        self.refresh_setting_menu();
    }

    fn refresh_setting_menu(&mut self) {
        let target = self.selected_play_skin_target();
        let (path, options, _) = target.settings_key(&self.boot.profile_config.skin);
        let defs = self.skin_defs_for_path(&path, true, &options);
        let p = &self.boot.profile_config;
        let locale = p.ui.locale();
        let text = Localizer::new(locale);
        let menu = &self.select.setting_menu;
        let rows = menu
            .items
            .iter()
            .map(|item| match item {
                SettingMenuItem::Skin(name) => target
                    .option_choices(&defs, &p.skin, name, locale)
                    .map(|(choices, index)| choice_row(choices, Some(index)))
                    .unwrap_or_default(),
                _ => item.setting_row(p, &text),
            })
            .collect();
        let snapshot = SettingMenuSnapshot { index: menu.cursor, rows };
        self.select.setting_menu.snapshot = Some(Arc::new(snapshot));
    }

    /// Takes every input except the E buttons while the panel is open.
    pub(super) fn route_setting_menu_input(&mut self, input: &ResolvedInput) -> bool {
        if !self.setting_menu_active() {
            return false;
        }
        let Some(source) = input.source() else {
            return true;
        };
        if input.scene().e_action().is_some() {
            return false;
        }
        if !input.pressed() {
            if self.select.setting_menu.held.as_ref().is_some_and(|held| held.source == *source) {
                self.select.setting_menu.held = None;
            }
            return true;
        }
        if input.repeat() {
            return true;
        }
        let action = match menu_input(input.scene()) {
            Some(MenuInput::Value(up)) => {
                let menu = &self.select.setting_menu;
                let number = menu.items.get(menu.cursor).is_some_and(SettingMenuItem::is_number);
                Some(MenuInput::Step(if number { up } else { -up }))
            }
            action => action,
        };
        match action {
            // The analog axis is counted in ticks elsewhere.
            Some(MenuInput::Move(direction)) if !input.synthesized_analog_axis() => {
                self.move_setting_menu(direction);
                self.start_select_hold_move(
                    SelectHoldMove::DetailOption(direction),
                    source.clone(),
                );
            }
            // The first of several held keys wins.
            Some(MenuInput::Step(direction)) if self.select.setting_menu.held.is_none() => {
                self.select.setting_menu.held = Some(HeldValue {
                    source: source.clone(),
                    direction,
                    next: Instant::now() + REPEAT_DELAY,
                    repeats: 0,
                });
                self.change_setting_menu_value(direction, 1);
            }
            _ => {}
        }
        true
    }

    pub(super) fn move_setting_menu(&mut self, direction: i32) {
        let menu = &mut self.select.setting_menu;
        let count = menu.items.len() as i64;
        if count == 0 || direction == 0 {
            return;
        }
        menu.cursor = (menu.cursor as i64 + i64::from(direction)).rem_euclid(count) as usize;
        // A key held across items must not change the next one.
        if let Some(held) = menu.held.as_mut() {
            held.direction = 0;
        }
        if let Some(snapshot) = menu.snapshot.as_mut() {
            Arc::make_mut(snapshot).index = menu.cursor;
        }
        self.play_system_sound(crate::system_sound::SoundType::Scratch);
    }

    pub(super) fn advance_setting_menu_repeat(&mut self) {
        if self.select.setting_menu.held.is_none() {
            return;
        }
        let active = self.setting_menu_active();
        let menu = &mut self.select.setting_menu;
        let Some(held) = menu.held.as_mut() else { return };
        if !active || !self.input.source_held(held.source.device, &held.source.control) {
            menu.held = None;
            return;
        }
        let number = menu.items.get(menu.cursor).is_some_and(SettingMenuItem::is_number);
        let now = Instant::now();
        if !number || held.direction == 0 || now < held.next {
            return;
        }
        held.next = now + REPEAT_INTERVAL;
        held.repeats += 1;
        let steps = if held.repeats > FAST_AFTER { FAST_STEPS } else { 1 };
        let direction = held.direction;
        self.change_setting_menu_value(direction, steps);
    }

    fn change_setting_menu_value(&mut self, direction: i32, steps: u32) {
        let menu = &self.select.setting_menu;
        let Some(item) = menu.items.get(menu.cursor).cloned() else { return };
        let changed = (0..steps).filter(|_| self.step_setting_menu_item(&item, direction)).count();
        if changed > 0 {
            self.refresh_setting_menu();
        }
    }

    fn step_setting_menu_item(&mut self, item: &SettingMenuItem, direction: i32) -> bool {
        match item {
            SettingMenuItem::Detail(item) => return self.adjust_detail_setting(*item, direction),
            SettingMenuItem::Setting(item) => {
                let mode = self.detail_options_mode();
                if !item.adjust(&mut self.boot.profile_config, mode, direction) {
                    return false;
                }
                self.sync_realtime_profile_settings();
            }
            SettingMenuItem::Skin(name) => {
                let target = self.selected_play_skin_target();
                let (path, options, _) = target.settings_key(&self.boot.profile_config.skin);
                let defs = self.skin_defs_for_path(&path, true, &options);
                let Some(index) = defs.property.iter().position(|option| option.name == *name)
                else {
                    return false;
                };
                if !lr2_cycle_skin_item(
                    target,
                    &defs,
                    &mut self.boot.profile_config.skin,
                    &self.boot.app_paths,
                    index,
                    direction,
                ) {
                    return false;
                }
                self.select.lr2_skin_settings.clear_cache();
            }
            SettingMenuItem::Unknown => return false,
        }
        // Saved with the detail options when the panel closes. The next play loads its
        // skin with the new options, so nothing is reloaded here.
        self.boot.profile_config.updated_at = now_unix_seconds();
        self.select.detail_options.dirty = true;
        self.invalidate_play_preload();
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::gamepad::GamepadSlotMap;

    #[test]
    fn black_keys_go_up_white_keys_go_down_and_the_turntable_moves() {
        let profile = ProfileConfig::new_default("test", "Test", 0);
        let keys = SceneInputResolver::from_profile(&profile.input);
        let slots = GamepadSlotMap::from_slot_ids([Some(0), Some(1)]);
        let input = |name: &str| {
            let control = PhysicalControl::GamepadButton(name.into());
            menu_input(&keys.resolve_control(DeviceId(16), &control, slots))
        };
        for button in ["Button2", "Button4", "Button6"] {
            assert_eq!(input(button), Some(MenuInput::Value(1)), "{button}");
        }
        for button in ["Button1", "Button3", "Button5", "Button7"] {
            assert_eq!(input(button), Some(MenuInput::Value(-1)), "{button}");
        }
        // Axis1+ turns up, to the previous item.
        let turn = ["Axis1+", "Axis1-"].map(input);
        assert!(turn == [Some(MenuInput::Move(-1)), Some(MenuInput::Move(1))], "{turn:?}");
    }
}
