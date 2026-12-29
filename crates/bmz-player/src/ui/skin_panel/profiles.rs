//! Named sets of one play skin's options, files and offsets ("skin profiles").
//!
//! The slot's live settings are the active profile. Its stored copy is refreshed
//! when another profile is chosen, so edits never need an explicit overwrite.
//! A profile can also carry judge, gauge / target and IR settings. Those are shared with
//! other skins and key modes, so `SkinConfig::profile_owners` says whose they are.

use super::*;
use crate::config::profile_config::{
    IrConfig, MAX_SKIN_PROFILES, SkinProfileConfig, SkinProfileGauge, SkinProfileIr,
    SkinProfileJudge,
};
use bmz_core::key_mode::{InputKeyMode, PlayKeyModes, SourceKeyMode};
use bmz_core::lane::KeyMode;
use bmz_render::scene::{
    SKIN_PROFILE_GAUGE, SKIN_PROFILE_IR, SKIN_PROFILE_JUDGE, SelectSkinProfilesSnapshot,
};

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

/// Settings outside the skin that a profile carries only when the player includes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkinProfileGroup {
    Judge,
    Gauge,
    Ir,
}

/// One stored place of a group. The profile that applied it last owns it: only that
/// profile takes the live values back, so another key mode's profile never mixes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// Follows the original chart.
    JudgeRule(SourceKeyMode),
    /// Follows the keys that are played.
    JudgeTiming(InputKeyMode),
    JudgeShared,
    GaugeTarget(SourceKeyMode),
    GaugeShared,
    Ir,
}

impl Scope {
    fn group(self) -> SkinProfileGroup {
        match self {
            Self::JudgeRule(_) | Self::JudgeTiming(_) | Self::JudgeShared => {
                SkinProfileGroup::Judge
            }
            Self::GaugeTarget(_) | Self::GaugeShared => SkinProfileGroup::Gauge,
            Self::Ir => SkinProfileGroup::Ir,
        }
    }

    fn key(self) -> String {
        match self {
            Self::JudgeRule(mode) => format!("judge-rule:{}", mode.raw().play_map_key()),
            Self::JudgeTiming(mode) => format!("judge-timing:{}", mode.play_map_key()),
            Self::JudgeShared => "judge".into(),
            Self::GaugeTarget(mode) => format!("target:{}", mode.raw().play_map_key()),
            Self::GaugeShared => "gauge".into(),
            Self::Ir => "ir".into(),
        }
    }
}

/// The source modes a slot's profile applies to. The selected chart comes first: a 7K chart
/// converted to 9K uses the 9K skin and timing but keeps the 7K rule and target.
fn source_modes(profile: &ProfileConfig, slot: SkinSlot) -> Vec<SourceKeyMode> {
    let native = SourceKeyMode::new(slot_key_mode(slot));
    let mut modes = vec![native];
    if profile.active_play_mode == input_mode(slot) && profile.active_source_mode != native {
        modes.insert(0, profile.active_source_mode);
    }
    modes
}

fn input_mode(slot: SkinSlot) -> InputKeyMode {
    PlayKeyModes::from_import(slot_key_mode(slot)).input()
}

fn scopes(profile: &ProfileConfig, slot: SkinSlot) -> Vec<Scope> {
    let sources = source_modes(profile, slot);
    let mut scopes: Vec<_> = sources.iter().map(|&mode| Scope::JudgeRule(mode)).collect();
    scopes.extend([Scope::JudgeTiming(input_mode(slot)), Scope::JudgeShared]);
    scopes.extend(sources.iter().map(|&mode| Scope::GaugeTarget(mode)));
    scopes.extend([Scope::GaugeShared, Scope::Ir]);
    scopes
}

/// The scopes values are read from: the selected chart's source mode, not both.
fn read_scopes(scopes: impl IntoIterator<Item = Scope>) -> Vec<Scope> {
    let mut seen = Vec::new();
    scopes
        .into_iter()
        .filter(|scope| {
            let kind = std::mem::discriminant(scope);
            !seen.contains(&kind) && {
                seen.push(kind);
                true
            }
        })
        .collect()
}

fn active_item<'a>(skin: &'a mut SkinConfig, key: &str) -> Option<&'a mut SkinProfileConfig> {
    let profiles = skin.profiles.get_mut(key)?;
    profiles.items.get_mut(profiles.active?)
}

fn owns(profile: &ProfileConfig, key: &str, scope: Scope) -> bool {
    profile.skin.profile_owners.get(&scope.key()).is_some_and(|owner| owner == key)
}

fn release(profile: &mut ProfileConfig, key: &str) {
    profile.skin.profile_owners.retain(|_, owner| owner != key);
}

fn includes(item: &SkinProfileConfig, group: SkinProfileGroup) -> bool {
    match group {
        SkinProfileGroup::Judge => item.judge.is_some(),
        SkinProfileGroup::Gauge => item.gauge.is_some(),
        SkinProfileGroup::Ir => item.ir.is_some(),
    }
}

fn contents(item: &SkinProfileConfig) -> u8 {
    [
        (SkinProfileGroup::Judge, SKIN_PROFILE_JUDGE),
        (SkinProfileGroup::Gauge, SKIN_PROFILE_GAUGE),
        (SkinProfileGroup::Ir, SKIN_PROFILE_IR),
    ]
    .into_iter()
    .filter(|(group, _)| includes(item, *group))
    .fold(0, |flags, (_, flag)| flags | flag)
}

/// Copies the live values of `scope` into `item`, if it includes them.
fn capture(profile: &ProfileConfig, scope: Scope, item: &mut SkinProfileConfig) {
    match scope {
        Scope::JudgeRule(mode) => {
            if let Some(judge) = &mut item.judge {
                let options = profile.source_options_for(mode);
                judge.rule_mode = options.rule_mode;
                judge.judge_algorithm = options.judge_algorithm;
            }
        }
        Scope::JudgeTiming(mode) => {
            if let Some(judge) = &mut item.judge {
                let play = profile.play_mode_config(mode);
                let timing = play.judge.unwrap_or_else(|| (&profile.judge).into());
                judge.visual_offset_us = play.visual_offset_us;
                judge.input_offset_us = timing.input_offset_us;
                judge.visual_offset_auto_adjust = timing.visual_offset_auto_adjust;
                judge.fast_slow_display_scope = timing.fast_slow_display_scope;
                judge.fast_slow_display_threshold_ms = timing.fast_slow_display_threshold_ms;
            }
        }
        Scope::JudgeShared => {
            if let Some(judge) = &mut item.judge {
                judge.visual_offset_auto_adjust_restore =
                    profile.judge.visual_offset_auto_adjust_restore;
            }
        }
        Scope::GaugeTarget(mode) => {
            if let Some(gauge) = &mut item.gauge {
                let options = profile.source_options_for(mode);
                gauge.target = options.target;
                gauge.gauge_auto_shift = options.gauge_auto_shift;
                gauge.bottom_shiftable_gauge = options.bottom_shiftable_gauge;
            }
        }
        Scope::GaugeShared => {
            if let Some(gauge) = &mut item.gauge {
                gauge.gauge = profile.play.gauge;
                gauge.ghost2_target = profile.play.ghost2_target;
                gauge.ghost3_target = profile.play.ghost3_target;
            }
        }
        Scope::Ir => {
            if let Some(ir) = &mut item.ir {
                let live = &profile.ir.primary_provider;
                // Signing out clears the primary IR. That is not the player's choice.
                if !live.trim().is_empty() || ir_usable(&profile.ir, &ir.primary_provider) {
                    ir.primary_provider.clone_from(live);
                }
            }
        }
    }
}

/// Automatic selection is always usable. A named IR has to be signed in and turned on.
fn ir_usable(ir: &IrConfig, key: &str) -> bool {
    key.trim().is_empty()
        || crate::ir::provider_key::provider_config_for_key(ir, key.trim()).is_some()
}

fn with_modes(
    profile: &mut ProfileConfig,
    source: SourceKeyMode,
    input: InputKeyMode,
    edit: impl FnOnce(&mut ProfileConfig),
) {
    let previous = (profile.active_source_mode, profile.active_play_mode);
    profile.activate_chart_modes(source, input);
    edit(profile);
    profile.activate_chart_modes(previous.0, previous.1);
}

/// Loads the values of `scope` from `item`. True when a value changed.
fn apply(profile: &mut ProfileConfig, scope: Scope, item: &SkinProfileConfig) -> bool {
    let mut before = item.clone();
    capture(profile, scope, &mut before);
    // Compare the IR itself: `capture` can keep the saved one.
    let changed = match (&item.ir, scope) {
        (Some(ir), Scope::Ir) => ir.primary_provider != profile.ir.primary_provider,
        _ => before != *item,
    };
    if !changed {
        return false;
    }
    let (source, input) = (profile.active_source_mode, profile.active_play_mode);
    match (scope, &item.judge, &item.gauge, &item.ir) {
        (Scope::JudgeRule(mode), Some(judge), ..) => with_modes(profile, mode, input, |p| {
            p.play.rule_mode = judge.rule_mode;
            p.judge.judge_algorithm = judge.judge_algorithm;
        }),
        (Scope::JudgeTiming(mode), Some(judge), ..) => with_modes(profile, source, mode, |p| {
            p.judge.input_offset_us = judge.input_offset_us;
            p.judge.visual_offset_us = judge.visual_offset_us;
            p.judge.visual_offset_auto_adjust = judge.visual_offset_auto_adjust;
            p.judge.fast_slow_display_scope = judge.fast_slow_display_scope;
            p.judge.fast_slow_display_threshold_ms = judge.fast_slow_display_threshold_ms;
        }),
        (Scope::JudgeShared, Some(judge), ..) => {
            profile.judge.visual_offset_auto_adjust_restore =
                judge.visual_offset_auto_adjust_restore;
        }
        (Scope::GaugeTarget(mode), _, Some(gauge), _) => with_modes(profile, mode, input, |p| {
            p.play.target = gauge.target;
            p.play.gauge_auto_shift = gauge.gauge_auto_shift;
            p.play.bottom_shiftable_gauge = gauge.bottom_shiftable_gauge;
        }),
        (Scope::GaugeShared, _, Some(gauge), _) => {
            profile.play.gauge = gauge.gauge;
            profile.play.ghost2_target = gauge.ghost2_target;
            profile.play.ghost3_target = gauge.ghost3_target;
        }
        (Scope::Ir, _, _, Some(ir)) => {
            profile.ir.primary_provider.clone_from(&ir.primary_provider);
            crate::ir::provider_key::sync_ir_provider_roles(&mut profile.ir);
        }
        _ => return false,
    }
    profile.sync_active_play_mode();
    true
}

/// Makes `key`'s active profile the owner of `scope`. The previous owner keeps the values
/// it had until now.
fn claim(profile: &mut ProfileConfig, key: &str, scope: Scope) {
    let previous = profile.skin.profile_owners.insert(scope.key(), key.to_owned());
    if let Some(previous) = previous.filter(|owner| owner != key)
        && let Some(mut item) = active_item(&mut profile.skin, &previous).cloned()
    {
        capture(profile, scope, &mut item);
        *active_item(&mut profile.skin, &previous).expect("checked above") = item;
    }
}

/// Copies the live settings into the active profile.
fn store_active(profile: &mut ProfileConfig, slot: SkinSlot, key: &str) {
    let settings = live_settings(&mut profile.skin, slot);
    let Some(mut item) = active_item(&mut profile.skin, key).cloned() else { return };
    item.settings = settings;
    let owned = scopes(profile, slot).into_iter().filter(|scope| owns(profile, key, *scope));
    for scope in read_scopes(owned) {
        capture(profile, scope, &mut item);
    }
    *active_item(&mut profile.skin, key).expect("checked above") = item;
}

/// Adds the live skin settings as a new active profile. False when the list is full.
fn add_profile(
    profile: &mut ProfileConfig,
    slot: SkinSlot,
    app_paths: &AppPaths,
    name: String,
) -> bool {
    let key = profiles_key(&profile.skin, slot, app_paths);
    store_active(profile, slot, &key);
    let settings = live_settings(&mut profile.skin, slot);
    let profiles = profile.skin.profiles.entry(key.clone()).or_default();
    if profiles.items.len() >= MAX_SKIN_PROFILES {
        return false;
    }
    profiles.items.push(SkinProfileConfig { name, settings, ..Default::default() });
    profiles.active = Some(profiles.items.len() - 1);
    release(profile, &key);
    true
}

/// Makes `index` active and loads its settings. None when nothing changes.
fn select_profile(
    profile: &mut ProfileConfig,
    slot: SkinSlot,
    app_paths: &AppPaths,
    index: usize,
) -> Option<SkinProfileSwitch> {
    let key = profiles_key(&profile.skin, slot, app_paths);
    store_active(profile, slot, &key);
    let profiles = profile.skin.profiles.get_mut(&key)?;
    if profiles.active == Some(index) {
        return None;
    }
    let item = profiles.items.get(index)?.clone();
    profiles.active = Some(index);
    let settings = item.settings.clone();
    let skin = &mut profile.skin;
    *skin_slot_options_mut(skin, slot) = settings.options;
    *skin_slot_files_mut(skin, slot) = settings.files;
    *skin_slot_offsets_mut(skin, slot) = settings.offsets;
    skin.set_numeric(slot, settings.numeric);

    release(profile, &key);
    let mut switch = SkinProfileSwitch { contents: contents(&item), ..Default::default() };
    for scope in scopes(profile, slot) {
        if !includes(&item, scope.group()) {
            continue;
        }
        if let (Scope::Ir, Some(ir)) = (scope, &item.ir)
            && !ir_usable(&profile.ir, &ir.primary_provider)
        {
            switch.unusable_ir = Some(ir.primary_provider.trim().to_owned());
            continue;
        }
        claim(profile, &key, scope);
        if apply(profile, scope, &item) {
            switch.changed |= match scope.group() {
                SkinProfileGroup::Judge => SKIN_PROFILE_JUDGE,
                SkinProfileGroup::Gauge => SKIN_PROFILE_GAUGE,
                SkinProfileGroup::Ir => SKIN_PROFILE_IR,
            };
        }
    }
    Some(switch)
}

/// Removes the active profile. The live settings stay as they are.
fn remove_active_profile(profile: &mut ProfileConfig, slot: SkinSlot, app_paths: &AppPaths) {
    let key = profiles_key(&profile.skin, slot, app_paths);
    release(profile, &key);
    let Some(profiles) = profile.skin.profiles.get_mut(&key) else { return };
    if let Some(index) = profiles.active.take()
        && index < profiles.items.len()
    {
        profiles.items.remove(index);
    }
    if profiles.items.is_empty() {
        profile.skin.profiles.remove(&key);
    }
}

/// Includes a group with its live values in the active profile, or takes it out.
fn include_group(
    profile: &mut ProfileConfig,
    slot: SkinSlot,
    app_paths: &AppPaths,
    group: SkinProfileGroup,
    include: bool,
) {
    let key = profiles_key(&profile.skin, slot, app_paths);
    let Some(mut item) = active_item(&mut profile.skin, &key).cloned() else { return };
    let scopes: Vec<_> =
        scopes(profile, slot).into_iter().filter(|scope| scope.group() == group).collect();
    if include {
        let (play, judge) = (&profile.play, &profile.judge);
        match group {
            SkinProfileGroup::Judge => {
                item.judge = Some(SkinProfileJudge {
                    rule_mode: play.rule_mode,
                    judge_algorithm: judge.judge_algorithm,
                    input_offset_us: judge.input_offset_us,
                    visual_offset_us: judge.visual_offset_us,
                    visual_offset_auto_adjust: judge.visual_offset_auto_adjust,
                    visual_offset_auto_adjust_restore: judge.visual_offset_auto_adjust_restore,
                    fast_slow_display_scope: judge.fast_slow_display_scope,
                    fast_slow_display_threshold_ms: judge.fast_slow_display_threshold_ms,
                });
            }
            SkinProfileGroup::Gauge => {
                item.gauge = Some(SkinProfileGauge {
                    gauge: play.gauge,
                    gauge_auto_shift: play.gauge_auto_shift,
                    bottom_shiftable_gauge: play.bottom_shiftable_gauge,
                    target: play.target,
                    ghost2_target: play.ghost2_target,
                    ghost3_target: play.ghost3_target,
                });
            }
            SkinProfileGroup::Ir => {
                item.ir =
                    Some(SkinProfileIr { primary_provider: profile.ir.primary_provider.clone() });
            }
        }
        // Each value comes from the mode this slot plays, not from the one being edited.
        for scope in read_scopes(scopes) {
            claim(profile, &key, scope);
            capture(profile, scope, &mut item);
        }
    } else {
        match group {
            SkinProfileGroup::Judge => item.judge = None,
            SkinProfileGroup::Gauge => item.gauge = None,
            SkinProfileGroup::Ir => item.ir = None,
        }
        for scope in scopes {
            if owns(profile, &key, scope) {
                profile.skin.profile_owners.remove(&scope.key());
            }
        }
    }
    if let Some(active) = active_item(&mut profile.skin, &key) {
        *active = item;
    }
}

fn slot_key_mode(slot: SkinSlot) -> KeyMode {
    match slot {
        SkinSlot::Play4 => KeyMode::K4,
        SkinSlot::Play5 | SkinSlot::Battle5 => KeyMode::K5,
        SkinSlot::Play6 => KeyMode::K6,
        SkinSlot::Play8 => KeyMode::K8,
        SkinSlot::Play9 => KeyMode::K9,
        SkinSlot::Play10 => KeyMode::K10,
        SkinSlot::Play14 => KeyMode::K14,
        SkinSlot::Play24 | SkinSlot::Battle24 => KeyMode::K24,
        SkinSlot::Play48 => KeyMode::K48,
        // Only play slots have profiles.
        _ => KeyMode::K7,
    }
}

/// What the player asked for in the profile row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkinProfileAction {
    Select(usize),
    /// Moves to the next or previous profile, wrapping around.
    Step(i32),
    Add(String),
    Remove,
    Include(SkinProfileGroup, bool),
}

impl SkinProfileAction {
    pub(crate) fn is_switch(&self) -> bool {
        matches!(self, Self::Select(_) | Self::Step(_))
    }
}

/// The settings outside the skin that a switch handled.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SkinProfileSwitch {
    /// `SKIN_PROFILE_*` flags of what the new profile carries.
    pub(crate) contents: u8,
    /// Flags of the settings whose values changed.
    pub(crate) changed: u8,
    /// The saved IR that is missing, off or signed out. The current IR stayed.
    pub(crate) unusable_ir: Option<String>,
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
            let items = || profiles.items.iter().take(MAX_SKIN_PROFILES);
            SelectSkinProfilesSnapshot {
                names: items().map(|item| item.name.clone()).collect(),
                active: profiles.active.filter(|index| *index < profiles.items.len()),
                contents: items().map(contents).collect(),
                last_switch: None,
            }
        })
    }

    /// The profile `action` switches to, if it switches at all.
    fn next_profile(
        self,
        skin: &SkinConfig,
        app_paths: &AppPaths,
        action: &SkinProfileAction,
    ) -> Option<usize> {
        let snapshot = self.skin_profiles(skin, app_paths);
        let count = snapshot.names.len();
        match *action {
            SkinProfileAction::Select(index) => (index < count).then_some(index),
            SkinProfileAction::Step(_) if count == 0 => None,
            SkinProfileAction::Step(direction) => Some(match (snapshot.active, direction < 0) {
                (Some(index), false) => (index + 1) % count,
                (Some(index), true) => (index + count - 1) % count,
                (None, false) => 0,
                (None, true) => count - 1,
            }),
            _ => None,
        }
    }

    /// Whether `action` reads or changes settings outside the skin.
    pub(crate) fn skin_profile_uses_settings(
        self,
        skin: &SkinConfig,
        app_paths: &AppPaths,
        action: &SkinProfileAction,
    ) -> bool {
        let snapshot = self.skin_profiles(skin, app_paths);
        let carries = |index: Option<usize>| {
            index.and_then(|index| snapshot.contents.get(index)).is_some_and(|&flags| flags != 0)
        };
        match action {
            SkinProfileAction::Include(..) => true,
            SkinProfileAction::Remove => false,
            _ => carries(snapshot.active) || carries(self.next_profile(skin, app_paths, action)),
        }
    }

    /// Applies `action`. None when it does nothing; the default when it is not a switch.
    pub(crate) fn apply_skin_profile_action(
        self,
        profile: &mut ProfileConfig,
        app_paths: &AppPaths,
        action: SkinProfileAction,
    ) -> Option<SkinProfileSwitch> {
        let slot = self.slot();
        // Command line overrides are not the player's saved settings.
        let cli = profile.clear_cli_play();
        let result = match action {
            SkinProfileAction::Select(_) | SkinProfileAction::Step(_) => self
                .next_profile(&profile.skin, app_paths, &action)
                .and_then(|index| select_profile(profile, slot, app_paths, index)),
            SkinProfileAction::Add(name) => {
                add_profile(profile, slot, app_paths, name).then(Default::default)
            }
            SkinProfileAction::Remove => {
                remove_active_profile(profile, slot, app_paths);
                Some(Default::default())
            }
            SkinProfileAction::Include(group, include) => {
                include_group(profile, slot, app_paths, group, include);
                Some(Default::default())
            }
        };
        if let Some(cli) = cli {
            profile.set_cli_play(cli);
        }
        result
    }
}

/// The profile row of a play slot. Names are edited in place; the rest is returned.
pub(super) fn build_skin_profiles(
    ui: &mut egui::Ui,
    skin: &mut SkinConfig,
    slot: SkinSlot,
    app_paths: &AppPaths,
    text: Localizer,
) -> Option<SkinProfileAction> {
    let key = profiles_key(skin, slot, app_paths);
    let (names, active) = skin.profiles.get(&key).map_or((Vec::new(), None), |profiles| {
        (profiles.items.iter().map(|item| item.name.clone()).collect::<Vec<_>>(), profiles.active)
    });
    let mut action = None;
    ui.strong(tr!(text, "skin-profiles"));
    ui.label(tr!(text, "skin-profiles-help", "max" => MAX_SKIN_PROFILES.to_string()));
    ui.horizontal_wrapped(|ui| {
        for (index, name) in names.iter().enumerate() {
            if ui.selectable_label(active == Some(index), name).clicked() && active != Some(index) {
                action = Some(SkinProfileAction::Select(index));
            }
        }
        let add = egui::Button::new(tr!(text, "skin-profile-add"));
        if ui.add_enabled(names.len() < MAX_SKIN_PROFILES, add).clicked() {
            let name =
                tr!(text, "skin-profile-default-name", "number" => (names.len() + 1).to_string());
            action = Some(SkinProfileAction::Add(name));
        }
    });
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
            if ui.button(tr!(text, "skin-profile-delete")).clicked() {
                action = Some(SkinProfileAction::Remove);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!(text, "skin-profile-contents"));
            for (group, label) in [
                (SkinProfileGroup::Judge, "skin-profile-include-judge"),
                (SkinProfileGroup::Gauge, "skin-profile-include-gauge"),
                (SkinProfileGroup::Ir, "skin-profile-include-ir"),
            ] {
                let mut include = includes(item, group);
                if ui.checkbox(&mut include, text.text(label)).changed() {
                    action = Some(SkinProfileAction::Include(group, include));
                }
            }
        });
        ui.small(tr!(text, "skin-profile-contents-help"));
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::profile_config::{IrProviderConfig, IrProviderRoleConfig};

    const SLOT: SkinSlot = SkinSlot::Play7;

    fn paths() -> AppPaths {
        AppPaths::from_dirs("resources".into(), "data".into(), "cache".into(), "logs".into())
    }

    fn profile_with(value: &str) -> ProfileConfig {
        let mut profile = ProfileConfig::new_default("test", "Test", 0);
        profile.skin.play7 = "data:skins/a/play7.luaskin".into();
        profile.skin.play7_options.insert("Graph".into(), value.into());
        profile
    }

    fn step(profile: &mut ProfileConfig, direction: i32) -> Option<SkinProfileSwitch> {
        let target = Lr2SkinTarget::for_play(&profile.skin, KeyMode::K7, false);
        target.apply_skin_profile_action(profile, &paths(), SkinProfileAction::Step(direction))
    }

    #[test]
    fn cycling_keeps_each_profiles_edits_and_wraps() {
        let paths = paths();
        let target = Lr2SkinTarget::for_play(&SkinConfig::default(), KeyMode::K7, false);
        let mut profile = profile_with("Score");
        assert!(step(&mut profile, 1).is_none());
        assert!(add_profile(&mut profile, SLOT, &paths, "score".into()));
        assert!(step(&mut profile, 1).is_none());
        assert!(add_profile(&mut profile, SLOT, &paths, "clear".into()));
        // An edit after adding belongs to the active profile without a save step.
        profile.skin.play7_options.insert("Graph".into(), "Off".into());
        profile.skin.play7_offsets.push(SkinOffsetConfig { id: 3, x: 5, ..Default::default() });
        assert!(step(&mut profile, 1).is_some());
        assert_eq!(profile.skin.play7_options["Graph"], "Score");
        assert!(profile.skin.play7_offsets.is_empty());
        assert!(step(&mut profile, -1).is_some());
        assert_eq!(profile.skin.play7_options["Graph"], "Off");
        assert_eq!(profile.skin.play7_offsets[0].x, 5);
        let snapshot = target.skin_profiles(&profile.skin, &paths);
        assert_eq!(snapshot.names, ["score", "clear"]);
        assert_eq!(snapshot.active, Some(1));
        let saved: SkinConfig = toml::from_str(&toml::to_string(&profile.skin).unwrap()).unwrap();
        assert_eq!(saved.profiles, profile.skin.profiles);
    }

    #[test]
    fn list_is_limited_and_removal_keeps_the_live_settings() {
        let paths = paths();
        let mut profile = profile_with("Score");
        for index in 0..MAX_SKIN_PROFILES {
            assert!(add_profile(&mut profile, SLOT, &paths, index.to_string()));
        }
        assert!(!add_profile(&mut profile, SLOT, &paths, "extra".into()));
        remove_active_profile(&mut profile, SLOT, &paths);
        assert_eq!(profile.skin.play7_options["Graph"], "Score");
        let target = Lr2SkinTarget::for_play(&profile.skin, KeyMode::K7, false);
        let snapshot = target.skin_profiles(&profile.skin, &paths);
        assert_eq!((snapshot.names.len(), snapshot.active), (MAX_SKIN_PROFILES - 1, None));
        assert!(step(&mut profile, 1).is_some());
        assert_eq!(target.skin_profiles(&profile.skin, &paths).active, Some(0));
    }

    #[test]
    fn profiles_belong_to_one_skin() {
        let paths = paths();
        let mut profile = profile_with("Score");
        assert!(add_profile(&mut profile, SLOT, &paths, "score".into()));
        assert!(switch_skin_slot(
            &mut profile.skin,
            SLOT,
            &paths,
            "data:skins/b/play7.luaskin".into()
        ));
        let target = Lr2SkinTarget::for_play(&profile.skin, KeyMode::K7, false);
        assert!(target.skin_profiles(&profile.skin, &paths).names.is_empty());
        assert!(switch_skin_slot(
            &mut profile.skin,
            SLOT,
            &paths,
            "data:skins/a/play7.luaskin".into()
        ));
        assert_eq!(target.skin_profiles(&profile.skin, &paths).names, ["score"]);
        assert_eq!(profile.skin.play7_options["Graph"], "Score");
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

    fn act(
        profile: &mut ProfileConfig,
        mode: KeyMode,
        action: SkinProfileAction,
    ) -> SkinProfileSwitch {
        let target = Lr2SkinTarget::for_play(&profile.skin, mode, false);
        target.apply_skin_profile_action(profile, &paths(), action).expect("action applies")
    }

    fn add(profile: &mut ProfileConfig, mode: KeyMode, groups: &[SkinProfileGroup]) {
        act(profile, mode, SkinProfileAction::Add("p".into()));
        for &group in groups {
            act(profile, mode, SkinProfileAction::Include(group, true));
        }
    }

    fn chart(profile: &mut ProfileConfig, source: KeyMode, input: KeyMode) {
        profile.activate_chart_modes(
            SourceKeyMode::new(source),
            PlayKeyModes::from_import(input).input(),
        );
    }

    fn sign_in(profile: &mut ProfileConfig) {
        let mut provider = IrProviderConfig::bms_ir();
        provider.enabled = true;
        provider.provider_key = "bms-ir".into();
        provider.account_id = "account-1".into();
        profile.ir.providers = vec![provider];
        profile.ir.primary_provider = "bms-ir".into();
    }

    /// Issue #345：以前の版で保存した判定プラグインは使わず、DX はナントカマニアとして読む。
    #[test]
    fn saved_plugin_and_dx_values_in_a_profile_are_not_restored() {
        let mut profile = profile_with("Score");
        add(&mut profile, KeyMode::K7, &[SkinProfileGroup::Judge]);
        let mut saved = toml::Value::try_from(&profile.skin).unwrap();
        let (_, profiles) = saved["profiles"].as_table_mut().unwrap().iter_mut().next().unwrap();
        let judge = profiles["items"][0]["judge"].as_table_mut().unwrap();
        judge.insert("rule_mode".into(), "Dx".into());
        judge.insert("main_judge_plugin".into(), "osu".into());
        let loaded: SkinConfig = saved.try_into().unwrap();
        let item = &loaded.profiles.values().next().unwrap().items[0];
        assert_eq!(item.judge.as_ref().unwrap().rule_mode, RuleMode::NantokaMania);
        let written = toml::to_string(&loaded).unwrap();
        assert!(!written.contains("main_judge_plugin"), "{written}");
    }

    /// IR と選曲画面の判定はプロファイルに含めない。「表示する判定と同じ」なら、切り替えた
    /// 表示の判定に追従し、ほかの値を選んでいれば切り替えても変わらない。
    #[test]
    fn switching_the_display_judge_keeps_the_ir_and_select_choices() {
        use crate::config::profile_config::{IrJudgeChoice, SelectJudgeChoice};

        let mut profile = profile_with("Score");
        profile.play.rule_mode = RuleMode::Beatoraja;
        add(&mut profile, KeyMode::K7, &[SkinProfileGroup::Judge]);
        add(&mut profile, KeyMode::K7, &[SkinProfileGroup::Judge]);
        profile.play.rule_mode = RuleMode::Lr2Oraja;
        for rule in [RuleMode::Beatoraja, RuleMode::Lr2Oraja] {
            assert!(step(&mut profile, 1).is_some());
            assert_eq!(profile.play.rule_mode, rule);
            assert_eq!(profile.play.select_rule_mode(), rule);
            assert_eq!(profile.play.ir_judge.resolve(profile.play.rule_mode), Some(rule));
        }
        profile.play.ir_judge = IrJudgeChoice::Off;
        profile.play.select_judge = SelectJudgeChoice::NantokaMania;
        assert!(step(&mut profile, 1).is_some());
        assert_eq!(profile.play.rule_mode, RuleMode::Beatoraja);
        assert_eq!(profile.play.ir_judge, IrJudgeChoice::Off);
        assert_eq!(profile.play.select_rule_mode(), RuleMode::NantokaMania);
    }

    #[test]
    fn profiles_saved_before_the_groups_load_and_stay_the_same() {
        let old = r#"
play7 = "data:skins/a/play7.luaskin"
[profiles."Play7|data:skins/a/play7.luaskin"]
active = 0
[[profiles."Play7|data:skins/a/play7.luaskin".items]]
name = "score"
[profiles."Play7|data:skins/a/play7.luaskin".items.options]
Graph = "Score"
"#;
        let skin: SkinConfig = toml::from_str(old).unwrap();
        let item = &skin.profiles.values().next().unwrap().items[0];
        assert_eq!((item.name.as_str(), contents(item)), ("score", 0));
        assert_eq!(item.settings.options["Graph"], "Score");
        let saved = toml::to_string(&skin).unwrap();
        for key in ["judge", "gauge", "ir]", "profile_owners"] {
            assert!(!saved.contains(key), "{key} in {saved}");
        }
        assert_eq!(toml::from_str::<SkinConfig>(&saved).unwrap().profiles, skin.profiles);
    }

    #[test]
    fn groups_round_trip_without_account_data() {
        let mut profile = profile_with("Score");
        sign_in(&mut profile);
        add(
            &mut profile,
            KeyMode::K7,
            &[SkinProfileGroup::Judge, SkinProfileGroup::Gauge, SkinProfileGroup::Ir],
        );
        let saved = toml::to_string(&profile.skin).unwrap();
        assert!(!saved.contains("account"), "{saved}");
        let loaded: SkinConfig = toml::from_str(&saved).unwrap();
        assert_eq!(loaded.profiles, profile.skin.profiles);
        assert_eq!(loaded.profile_owners, profile.skin.profile_owners);
        assert_eq!(contents(&loaded.profiles.values().next().unwrap().items[0]), 7);
    }

    #[test]
    fn switching_without_groups_leaves_the_other_settings() {
        let mut profile = profile_with("Score");
        sign_in(&mut profile);
        add(&mut profile, KeyMode::K7, &[]);
        add(&mut profile, KeyMode::K7, &[]);
        profile.play.rule_mode = RuleMode::Lr2Oraja;
        profile.play.gauge = GaugeTypeConfig::Hard;
        profile.judge.input_offset_us = 4_000;
        profile.ir.primary_provider.clear();
        let mut expected = profile.clone();
        assert_eq!(step(&mut profile, 1), Some(SkinProfileSwitch::default()));
        assert!(profile.skin.profile_owners.is_empty());
        expected.skin = profile.skin.clone();
        assert_eq!(toml::to_string(&profile).unwrap(), toml::to_string(&expected).unwrap());
    }

    #[test]
    fn each_group_switches_alone_and_keeps_later_edits() {
        let mut profile = profile_with("Score");
        profile.play.gauge = GaugeTypeConfig::Easy;
        profile.play.target = TargetOptionConfig::RankAaa;
        profile.play.rule_mode = RuleMode::Beatoraja;
        add(&mut profile, KeyMode::K7, &[SkinProfileGroup::Judge]);
        add(&mut profile, KeyMode::K7, &[SkinProfileGroup::Gauge]);
        add(&mut profile, KeyMode::K7, &[SkinProfileGroup::Judge]);
        // Edits of the third profile.
        profile.play.rule_mode = RuleMode::Lr2Oraja;
        profile.judge.visual_offset_us = 3_000;
        profile.judge.fast_slow_display_threshold_ms = 9;
        profile.play.gauge = GaugeTypeConfig::Hard;

        // The first one carries judge only.
        let switch = step(&mut profile, 1).unwrap();
        assert_eq!((switch.contents, switch.changed), (SKIN_PROFILE_JUDGE, SKIN_PROFILE_JUDGE));
        assert_eq!(profile.play.rule_mode, RuleMode::Beatoraja);
        assert_eq!(profile.judge.visual_offset_us, 0);
        assert_eq!(profile.play.gauge, GaugeTypeConfig::Hard);

        // The second one carries gauge only.
        let switch = step(&mut profile, 1).unwrap();
        assert_eq!((switch.contents, switch.changed), (SKIN_PROFILE_GAUGE, SKIN_PROFILE_GAUGE));
        assert_eq!(profile.play.gauge, GaugeTypeConfig::Easy);
        assert_eq!(profile.play.rule_mode, RuleMode::Beatoraja);
        // Not its setting, so the third profile must not lose its own value.
        profile.play.rule_mode = RuleMode::Dx;
        profile.play.ghost2_target = GhostTargetConfig::MyBest;

        step(&mut profile, 1).unwrap();
        assert_eq!(profile.play.rule_mode, RuleMode::Lr2Oraja);
        assert_eq!(profile.judge.visual_offset_us, 3_000);
        assert_eq!(profile.judge.fast_slow_display_threshold_ms, 9);
        profile.play.ghost2_target = GhostTargetConfig::Off;
        step(&mut profile, -1).unwrap();
        assert_eq!(profile.play.ghost2_target, GhostTargetConfig::MyBest);
    }

    #[test]
    fn values_go_to_the_slots_key_mode_even_when_another_is_selected() {
        let mut profile = profile_with("Score");
        chart(&mut profile, KeyMode::K14, KeyMode::K14);
        profile.judge.visual_offset_us = 14_000;
        profile.play.target = TargetOptionConfig::Max;
        chart(&mut profile, KeyMode::K7, KeyMode::K7);
        profile.judge.visual_offset_us = 7_000;
        profile.play.target = TargetOptionConfig::RankAa;
        chart(&mut profile, KeyMode::K14, KeyMode::K14);

        let groups = [SkinProfileGroup::Judge, SkinProfileGroup::Gauge];
        add(&mut profile, KeyMode::K7, &groups);
        let item = active_item(&mut profile.skin, &active_key(KeyMode::K7)).unwrap().clone();
        assert_eq!(item.judge.unwrap().visual_offset_us, 7_000);
        assert_eq!(item.gauge.unwrap().target, TargetOptionConfig::RankAa);
        add(&mut profile, KeyMode::K7, &groups);
        chart(&mut profile, KeyMode::K7, KeyMode::K7);
        profile.judge.visual_offset_us = 7_500;
        profile.play.target = TargetOptionConfig::RankAaa;
        chart(&mut profile, KeyMode::K14, KeyMode::K14);
        step(&mut profile, 1).unwrap();
        assert_eq!(profile.judge.visual_offset_us, 14_000);
        assert_eq!(profile.play.target, TargetOptionConfig::Max);
        let mode = input_mode(SLOT);
        assert_eq!(profile.play_mode_config(mode).visual_offset_us, 7_000);
        step(&mut profile, 1).unwrap();
        assert_eq!(profile.play_mode_config(mode).visual_offset_us, 7_500);
        let source = SourceKeyMode::new(KeyMode::K7);
        assert_eq!(profile.source_options_for(source).target, TargetOptionConfig::RankAaa);
    }

    fn active_key(mode: KeyMode) -> String {
        let target = Lr2SkinTarget::for_play(&profile_with("").skin, mode, false);
        profiles_key(&profile_with("").skin, target.slot(), &paths())
    }

    #[test]
    fn a_converted_chart_uses_its_own_rule_and_the_played_timing() {
        let mut profile = profile_with("Score");
        profile.skin.play9 = "data:skins/a/play9.luaskin".into();
        chart(&mut profile, KeyMode::K7, KeyMode::K9);
        profile.play.rule_mode = RuleMode::Lr2Oraja;
        profile.judge.visual_offset_us = 9_000;
        add(&mut profile, KeyMode::K9, &[SkinProfileGroup::Judge]);
        add(&mut profile, KeyMode::K9, &[SkinProfileGroup::Judge]);
        profile.play.rule_mode = RuleMode::Dx;
        profile.judge.visual_offset_us = 9_500;
        act(&mut profile, KeyMode::K9, SkinProfileAction::Step(1));
        assert_eq!(profile.play.rule_mode, RuleMode::Lr2Oraja);
        assert_eq!(profile.judge.visual_offset_us, 9_000);
        // The 9K charts that share the skin follow.
        let native = SourceKeyMode::new(KeyMode::K9);
        assert_eq!(profile.source_options_for(native).rule_mode, RuleMode::Lr2Oraja);
        act(&mut profile, KeyMode::K9, SkinProfileAction::Step(1));
        assert_eq!(profile.play.rule_mode, RuleMode::Dx);
    }

    #[test]
    fn a_shared_setting_belongs_to_the_profile_that_applied_it_last() {
        let mut profile = profile_with("Score");
        profile.skin.play14 = "data:skins/a/play14.luaskin".into();
        profile.play.gauge = GaugeTypeConfig::Easy;
        add(&mut profile, KeyMode::K7, &[SkinProfileGroup::Gauge]);
        profile.play.gauge = GaugeTypeConfig::Hard;
        // The 14K profile takes the gauge over. The 7K one keeps what it had until then.
        add(&mut profile, KeyMode::K14, &[SkinProfileGroup::Gauge]);
        profile.play.gauge = GaugeTypeConfig::ExHard;
        add(&mut profile, KeyMode::K7, &[]);
        assert_eq!(step(&mut profile, 1).unwrap().changed, SKIN_PROFILE_GAUGE);
        assert_eq!(profile.play.gauge, GaugeTypeConfig::Hard);
        let key = profiles_key(&profile.skin, SkinSlot::Play14, &paths());
        let item = active_item(&mut profile.skin, &key).unwrap();
        assert_eq!(item.gauge.as_ref().unwrap().gauge, GaugeTypeConfig::ExHard);
    }

    #[test]
    fn excluding_a_group_keeps_the_live_values() {
        let mut profile = profile_with("Score");
        add(&mut profile, KeyMode::K7, &[SkinProfileGroup::Gauge]);
        profile.play.gauge = GaugeTypeConfig::Hard;
        act(&mut profile, KeyMode::K7, SkinProfileAction::Include(SkinProfileGroup::Gauge, false));
        assert_eq!(profile.play.gauge, GaugeTypeConfig::Hard);
        assert!(profile.skin.profile_owners.is_empty());
        add(&mut profile, KeyMode::K7, &[]);
        assert_eq!(step(&mut profile, 1).unwrap().changed, 0);
        assert_eq!(profile.play.gauge, GaugeTypeConfig::Hard);
    }

    #[test]
    fn an_unusable_ir_leaves_the_current_one() {
        let mut profile = profile_with("Score");
        profile.ir.primary_provider.clear();
        add(&mut profile, KeyMode::K7, &[SkinProfileGroup::Ir]);
        sign_in(&mut profile);
        profile.ir.primary_provider.clear();
        add(&mut profile, KeyMode::K7, &[SkinProfileGroup::Ir]);
        profile.ir.primary_provider = "bms-ir".into();
        let switch = step(&mut profile, 1).unwrap();
        assert_eq!((switch.changed, switch.unusable_ir), (SKIN_PROFILE_IR, None));
        assert_eq!(profile.ir.primary_provider, "");
        let switch = step(&mut profile, 1).unwrap();
        assert_eq!((switch.changed, switch.unusable_ir), (SKIN_PROFILE_IR, None));
        assert_eq!(profile.ir.primary_provider, "bms-ir");
        assert_eq!(profile.ir.providers[0].role, IrProviderRoleConfig::Primary);

        // Signing out must not turn the saved choice into "automatic".
        profile.ir.providers[0].enabled = false;
        profile.ir.providers[0].provider_key.clear();
        profile.ir.primary_provider.clear();
        step(&mut profile, 1).unwrap();
        let before = profile.ir.clone();
        let switch = step(&mut profile, 1).unwrap();
        assert_eq!((switch.changed, switch.unusable_ir.as_deref()), (0, Some("bms-ir")));
        assert_eq!(profile.ir, before);

        sign_in(&mut profile);
        profile.ir.primary_provider.clear();
        step(&mut profile, 1).unwrap();
        assert_eq!(step(&mut profile, 1).unwrap().unusable_ir, None);
        assert_eq!(profile.ir.primary_provider, "bms-ir");
    }

    #[test]
    fn snapshot_tells_what_each_profile_carries() {
        let mut profile = profile_with("Score");
        add(&mut profile, KeyMode::K7, &[]);
        add(&mut profile, KeyMode::K7, &[SkinProfileGroup::Judge, SkinProfileGroup::Ir]);
        let target = Lr2SkinTarget::for_play(&profile.skin, KeyMode::K7, false);
        let snapshot = target.skin_profiles(&profile.skin, &paths());
        assert_eq!(snapshot.contents, [0, SKIN_PROFILE_JUDGE | SKIN_PROFILE_IR]);
        let uses = |action| target.skin_profile_uses_settings(&profile.skin, &paths(), &action);
        assert!(uses(SkinProfileAction::Select(0)));
        assert!(uses(SkinProfileAction::Step(1)));
        assert!(!uses(SkinProfileAction::Remove));
    }
}
