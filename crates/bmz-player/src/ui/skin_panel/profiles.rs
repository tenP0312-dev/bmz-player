//! Named sets of one play skin's options, files and offsets ("skin profiles").
//!
//! The slot's live settings are the active profile. Its stored copy is refreshed
//! when another profile is chosen, so edits never need an explicit overwrite.

use super::*;
use crate::config::profile_config::{MAX_SKIN_PROFILES, SkinProfileConfig};
use bmz_core::lane::KeyMode;
use bmz_render::scene::SelectSkinProfilesSnapshot;

/// Longest name kept, in characters. Select skins show it in one option row.
const MAX_NAME_CHARS: usize = 16;

fn profiles_key(skin: &SkinConfig, slot: SkinSlot, app_paths: &AppPaths) -> String {
    let path = skin_slot_path(skin, slot).trim();
    skin_slot_history_key(slot, &skin_history_path(app_paths, skin, path))
}

fn live_settings(skin: &mut SkinConfig, slot: SkinSlot) -> SkinHistoryEntryConfig {
    SkinHistoryEntryConfig {
        options: skin_slot_options_mut(skin, slot).clone(),
        files: skin_slot_files_mut(skin, slot).clone(),
        offsets: skin_slot_offsets_mut(skin, slot).clone(),
        numeric: skin.numeric(slot).clone(),
    }
}

/// Copies the live settings into the active profile.
fn store_active(skin: &mut SkinConfig, slot: SkinSlot, key: &str) {
    let live = live_settings(skin, slot);
    if let Some(profiles) = skin.profiles.get_mut(key)
        && let Some(item) = profiles.active.and_then(|index| profiles.items.get_mut(index))
    {
        item.settings = live;
    }
}

/// Adds the live settings as a new active profile. False when the list is full.
fn add_profile(skin: &mut SkinConfig, slot: SkinSlot, app_paths: &AppPaths, name: String) -> bool {
    let key = profiles_key(skin, slot, app_paths);
    store_active(skin, slot, &key);
    let settings = live_settings(skin, slot);
    let profiles = skin.profiles.entry(key).or_default();
    if profiles.items.len() >= MAX_SKIN_PROFILES {
        return false;
    }
    profiles.items.push(SkinProfileConfig { name, settings });
    profiles.active = Some(profiles.items.len() - 1);
    true
}

/// Makes `index` active and loads its settings. False when nothing changes.
fn select_profile(
    skin: &mut SkinConfig,
    slot: SkinSlot,
    app_paths: &AppPaths,
    index: usize,
) -> bool {
    let key = profiles_key(skin, slot, app_paths);
    store_active(skin, slot, &key);
    let Some(profiles) = skin.profiles.get_mut(&key) else { return false };
    if profiles.active == Some(index) {
        return false;
    }
    let Some(item) = profiles.items.get(index) else { return false };
    let settings = item.settings.clone();
    profiles.active = Some(index);
    *skin_slot_options_mut(skin, slot) = settings.options;
    *skin_slot_files_mut(skin, slot) = settings.files;
    *skin_slot_offsets_mut(skin, slot) = settings.offsets;
    skin.set_numeric(slot, settings.numeric);
    true
}

/// Removes the active profile. The live settings stay as they are.
fn remove_active_profile(skin: &mut SkinConfig, slot: SkinSlot, app_paths: &AppPaths) {
    let key = profiles_key(skin, slot, app_paths);
    let Some(profiles) = skin.profiles.get_mut(&key) else { return };
    if let Some(index) = profiles.active.take()
        && index < profiles.items.len()
    {
        profiles.items.remove(index);
    }
    if profiles.items.is_empty() {
        skin.profiles.remove(&key);
    }
}

fn play_slot(skin: &SkinConfig, key_mode: KeyMode, battle: bool) -> SkinSlot {
    match key_mode {
        KeyMode::K5 if battle && !skin.battle5.trim().is_empty() => SkinSlot::Battle5,
        KeyMode::K7 if battle && !skin.battle7.trim().is_empty() => SkinSlot::Battle7,
        KeyMode::K24 if battle => SkinSlot::Battle24,
        KeyMode::K4 => SkinSlot::Play4,
        KeyMode::K5 => SkinSlot::Play5,
        KeyMode::K6 => SkinSlot::Play6,
        KeyMode::K7 => SkinSlot::Play7,
        KeyMode::K8 => SkinSlot::Play8,
        KeyMode::K9 => SkinSlot::Play9,
        KeyMode::K10 => SkinSlot::Play10,
        KeyMode::K14 => SkinSlot::Play14,
        KeyMode::K24 => SkinSlot::Play24,
        KeyMode::K48 => SkinSlot::Play48,
    }
}

impl Lr2SkinTarget {
    /// The slot a play uses; the same choice as `play_skin_selection_for_session`.
    pub(crate) fn for_play(skin: &SkinConfig, key_mode: KeyMode, battle: bool) -> Self {
        Self::from_slot(play_slot(skin, key_mode, battle))
    }

    pub(crate) fn skin_profiles(
        self,
        skin: &SkinConfig,
        app_paths: &AppPaths,
    ) -> SelectSkinProfilesSnapshot {
        let key = profiles_key(skin, self.slot(), app_paths);
        skin.profiles.get(&key).map_or_else(Default::default, |profiles| {
            SelectSkinProfilesSnapshot {
                names: profiles
                    .items
                    .iter()
                    .take(MAX_SKIN_PROFILES)
                    .map(|item| item.name.clone())
                    .collect(),
                active: profiles.active.filter(|index| *index < profiles.items.len()),
            }
        })
    }

    #[cfg(all(test, windows))]
    pub(crate) fn add_skin_profile(
        self,
        skin: &mut SkinConfig,
        app_paths: &AppPaths,
        name: String,
    ) -> bool {
        add_profile(skin, self.slot(), app_paths, name)
    }

    /// Steps through the saved profiles, wrapping around. False when nothing changes.
    pub(crate) fn cycle_skin_profile(
        self,
        skin: &mut SkinConfig,
        app_paths: &AppPaths,
        direction: i32,
    ) -> bool {
        let snapshot = self.skin_profiles(skin, app_paths);
        let count = snapshot.names.len();
        if count == 0 {
            return false;
        }
        let next = match (snapshot.active, direction < 0) {
            (Some(index), false) => (index + 1) % count,
            (Some(index), true) => (index + count - 1) % count,
            (None, false) => 0,
            (None, true) => count - 1,
        };
        select_profile(skin, self.slot(), app_paths, next)
    }
}

/// The profile row of a play slot. Returns true when the live settings changed.
pub(super) fn build_skin_profiles(
    ui: &mut egui::Ui,
    skin: &mut SkinConfig,
    slot: SkinSlot,
    app_paths: &AppPaths,
    text: Localizer,
) -> bool {
    let key = profiles_key(skin, slot, app_paths);
    let (names, active) = skin.profiles.get(&key).map_or((Vec::new(), None), |profiles| {
        (profiles.items.iter().map(|item| item.name.clone()).collect::<Vec<_>>(), profiles.active)
    });
    let mut changed = false;
    ui.strong(tr!(text, "skin-profiles"));
    ui.label(tr!(text, "skin-profiles-help", "max" => MAX_SKIN_PROFILES.to_string()));
    ui.horizontal_wrapped(|ui| {
        for (index, name) in names.iter().enumerate() {
            if ui.selectable_label(active == Some(index), name).clicked() {
                changed |= select_profile(skin, slot, app_paths, index);
            }
        }
        let add = egui::Button::new(tr!(text, "skin-profile-add"));
        if ui.add_enabled(names.len() < MAX_SKIN_PROFILES, add).clicked() {
            let name =
                tr!(text, "skin-profile-default-name", "number" => (names.len() + 1).to_string());
            add_profile(skin, slot, app_paths, name);
        }
    });
    let mut remove = false;
    if let Some(profiles) = skin.profiles.get_mut(&key)
        && let Some(index) = profiles.active
        && let Some(item) = profiles.items.get_mut(index)
    {
        ui.horizontal(|ui| {
            ui.label(tr!(text, "skin-profile-name"));
            let edit = ui.add(
                egui::TextEdit::singleline(&mut item.name)
                    .char_limit(MAX_NAME_CHARS)
                    .desired_width(200.0),
            );
            if edit.lost_focus() && item.name.trim().is_empty() {
                item.name =
                    tr!(text, "skin-profile-default-name", "number" => (index + 1).to_string());
            }
            remove = ui.button(tr!(text, "skin-profile-delete")).clicked();
        });
    }
    if remove {
        remove_active_profile(skin, slot, app_paths);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLOT: SkinSlot = SkinSlot::Play7;

    fn paths() -> AppPaths {
        AppPaths::from_dirs("resources".into(), "data".into(), "cache".into(), "logs".into())
    }

    fn skin_with(value: &str) -> SkinConfig {
        let mut skin =
            SkinConfig { play7: "data:skins/a/play7.luaskin".into(), ..Default::default() };
        skin.play7_options.insert("Graph".into(), value.into());
        skin
    }

    #[test]
    fn cycling_keeps_each_profiles_edits_and_wraps() {
        let paths = paths();
        let target = Lr2SkinTarget::for_play(&SkinConfig::default(), KeyMode::K7, false);
        let mut skin = skin_with("Score");
        assert!(!target.cycle_skin_profile(&mut skin, &paths, 1));
        assert!(add_profile(&mut skin, SLOT, &paths, "score".into()));
        assert!(!target.cycle_skin_profile(&mut skin, &paths, 1));
        assert!(add_profile(&mut skin, SLOT, &paths, "clear".into()));
        // An edit after adding belongs to the active profile without a save step.
        skin.play7_options.insert("Graph".into(), "Off".into());
        skin.play7_offsets.push(SkinOffsetConfig { id: 3, x: 5, ..Default::default() });
        assert!(target.cycle_skin_profile(&mut skin, &paths, 1));
        assert_eq!(skin.play7_options["Graph"], "Score");
        assert!(skin.play7_offsets.is_empty());
        assert!(target.cycle_skin_profile(&mut skin, &paths, -1));
        assert_eq!(skin.play7_options["Graph"], "Off");
        assert_eq!(skin.play7_offsets[0].x, 5);
        let snapshot = target.skin_profiles(&skin, &paths);
        assert_eq!(snapshot.names, ["score", "clear"]);
        assert_eq!(snapshot.active, Some(1));
        let saved: SkinConfig = toml::from_str(&toml::to_string(&skin).unwrap()).unwrap();
        assert_eq!(saved.profiles, skin.profiles);
    }

    #[test]
    fn list_is_limited_and_removal_keeps_the_live_settings() {
        let paths = paths();
        let mut skin = skin_with("Score");
        for index in 0..MAX_SKIN_PROFILES {
            assert!(add_profile(&mut skin, SLOT, &paths, index.to_string()));
        }
        assert!(!add_profile(&mut skin, SLOT, &paths, "extra".into()));
        remove_active_profile(&mut skin, SLOT, &paths);
        assert_eq!(skin.play7_options["Graph"], "Score");
        let target = Lr2SkinTarget::for_play(&skin, KeyMode::K7, false);
        let snapshot = target.skin_profiles(&skin, &paths);
        assert_eq!((snapshot.names.len(), snapshot.active), (MAX_SKIN_PROFILES - 1, None));
        assert!(target.cycle_skin_profile(&mut skin, &paths, 1));
        assert_eq!(target.skin_profiles(&skin, &paths).active, Some(0));
    }

    #[test]
    fn profiles_belong_to_one_skin() {
        let paths = paths();
        let mut skin = skin_with("Score");
        assert!(add_profile(&mut skin, SLOT, &paths, "score".into()));
        assert!(switch_skin_slot(&mut skin, SLOT, &paths, "data:skins/b/play7.luaskin".into()));
        let target = Lr2SkinTarget::for_play(&skin, KeyMode::K7, false);
        assert!(target.skin_profiles(&skin, &paths).names.is_empty());
        assert!(switch_skin_slot(&mut skin, SLOT, &paths, "data:skins/a/play7.luaskin".into()));
        assert_eq!(target.skin_profiles(&skin, &paths).names, ["score"]);
        assert_eq!(skin.play7_options["Graph"], "Score");
    }

    #[test]
    fn slot_choice_matches_the_play_skin_loader() {
        use crate::skin_loader::play_skin_selection_for_session;
        let skin = SkinConfig {
            play5: "p5".into(),
            play7: "p7".into(),
            play14: "p14".into(),
            play24: "p24".into(),
            battle7: "b7".into(),
            battle24: "b24".into(),
            ..Default::default()
        };
        for mode in [KeyMode::K5, KeyMode::K7, KeyMode::K14, KeyMode::K24] {
            for session in [SessionMode::Normal, SessionMode::GBattle] {
                let expected = play_skin_selection_for_session(
                    &skin,
                    bmz_core::key_mode::PlayKeyModes::from_import(mode).input(),
                    session,
                )
                .path;
                let target = Lr2SkinTarget::for_play(&skin, mode, session.uses_battle_skin());
                assert_eq!(target.skin_path(&skin), expected);
            }
        }
    }
}
