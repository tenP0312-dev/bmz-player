//! Skin settings embedded in LR2 select skins (buttons 170..190 / 220..229,
//! text 50 / 51 / 100..119, slider 7). They edit the same profile skin settings as
//! the F1 settings screen.

/// An LR2 skin type with a BMZ skin slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Lr2SkinTarget(SkinSlot);

impl Default for Lr2SkinTarget {
    fn default() -> Self {
        Self(SkinSlot::Play7)
    }
}

impl Lr2SkinTarget {
    pub(super) const fn from_slot(slot: SkinSlot) -> Self {
        Self(slot)
    }

    pub(super) const fn slot(self) -> SkinSlot {
        self.0
    }

    /// Every BMZ skin slot, in the BMZ menu's order. The select screen's settings
    /// folder lists these; LR2 buttons reach only those with a button id.
    pub(crate) const ALL: [Self; 17] = [
        Self(SkinSlot::Select),
        Self(SkinSlot::Decide),
        Self(SkinSlot::Result),
        Self(SkinSlot::CourseResult),
        Self(SkinSlot::Play4),
        Self(SkinSlot::Play5),
        Self(SkinSlot::Play6),
        Self(SkinSlot::Play7),
        Self(SkinSlot::Play8),
        Self(SkinSlot::Play9),
        Self(SkinSlot::Play10),
        Self(SkinSlot::Play14),
        Self(SkinSlot::Play24),
        Self(SkinSlot::Play48),
        Self(SkinSlot::Battle5),
        Self(SkinSlot::Battle7),
        Self(SkinSlot::Battle24),
    ];

    /// A stable key for settings folder paths.
    pub(crate) const fn key(self) -> &'static str {
        match self.0 {
            SkinSlot::Select => "select",
            SkinSlot::Decide => "decide",
            SkinSlot::Title => "title",
            SkinSlot::ModeSelect => "mode_select",
            SkinSlot::Play4 => "play4",
            SkinSlot::Play5 => "play5",
            SkinSlot::Play6 => "play6",
            SkinSlot::Play7 => "play7",
            SkinSlot::Play8 => "play8",
            SkinSlot::Play9 => "play9",
            SkinSlot::Play10 => "play10",
            SkinSlot::Play14 => "play14",
            SkinSlot::Play24 => "play24",
            SkinSlot::Play48 => "play48",
            SkinSlot::Battle24 => "battle24",
            SkinSlot::Battle5 => "battle5",
            SkinSlot::Battle7 => "battle7",
            SkinSlot::Result => "result",
            SkinSlot::CourseResult => "course-result",
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|target| target.key() == key)
    }

    pub(crate) fn scene_label(self, text: Localizer) -> String {
        skin_scene_label(self.0, text)
    }

    pub(crate) fn skin_path(self, skin: &SkinConfig) -> &str {
        skin_slot_path(skin, self.0)
    }

    /// BMZ's default skin (empty path) and the installed candidates, as
    /// `(path, name)` pairs. A saved skin that is not installed stays listed.
    pub(crate) fn skin_choices(
        self,
        skin: &SkinConfig,
        catalog: &SkinCatalog,
        text: Localizer,
    ) -> Vec<(String, String)> {
        let mut choices = vec![(String::new(), tr!(text, "skin-default"))];
        choices.extend(slot_candidates(catalog, self.0).iter().map(|candidate| {
            let name = if candidate.name.is_empty() { &candidate.path } else { &candidate.name };
            (candidate.path.clone(), name.clone())
        }));
        let current = skin_slot_path(skin, self.0);
        if !choices.iter().any(|(path, _)| path == current) {
            choices.push((current.to_string(), current.to_string()));
        }
        choices
    }

    /// Sets the slot's skin like the BMZ menu: the options of each skin are kept
    /// in the profile history. Returns false when the skin does not change.
    pub(crate) fn set_skin(self, skin: &mut SkinConfig, app_paths: &AppPaths, path: &str) -> bool {
        switch_skin_slot(skin, self.0, app_paths, path.to_string())
    }

    /// LR2 buttons 170..185 and beatoraja 386..388. KEYCONFIG, SKINSELECT, SOUNDSET, THEME and BATTLE9
    /// have no BMZ skin slot.
    pub(crate) fn from_button(button: i32) -> Option<Self> {
        Some(Self(match button {
            170 => SkinSlot::Play7,
            171 => SkinSlot::Play5,
            172 => SkinSlot::Play14,
            173 => SkinSlot::Play10,
            174 => SkinSlot::Play9,
            175 => SkinSlot::Select,
            176 => SkinSlot::Decide,
            177 => SkinSlot::Result,
            182 => SkinSlot::Battle7,
            183 => SkinSlot::Battle5,
            185 => SkinSlot::CourseResult,
            386 => SkinSlot::Play24,
            387 => SkinSlot::Play48,
            388 => SkinSlot::Battle24,
            _ => return None,
        }))
    }

    pub(crate) fn button(self) -> i32 {
        match self.0 {
            SkinSlot::Play7 => 170,
            SkinSlot::Play5 => 171,
            SkinSlot::Play14 => 172,
            SkinSlot::Play10 => 173,
            SkinSlot::Play9 => 174,
            SkinSlot::Select => 175,
            SkinSlot::Decide => 176,
            SkinSlot::Result => 177,
            SkinSlot::Battle7 => 182,
            SkinSlot::Battle5 => 183,
            SkinSlot::CourseResult => 185,
            SkinSlot::Play24 => 386,
            SkinSlot::Play48 => 387,
            SkinSlot::Battle24 => 388,
            SkinSlot::Play4
            | SkinSlot::Play6
            | SkinSlot::Play8
            | SkinSlot::Title
            | SkinSlot::ModeSelect => 0,
        }
    }

    pub(crate) fn is_play(self) -> bool {
        self.0.is_play()
    }

    /// Labels of every choice of one skin option, and the current one. None when the
    /// skin has no such option.
    pub(crate) fn option_choices(
        self,
        defs: &SceneSkinDefs,
        skin: &SkinConfig,
        name: &str,
        locale: AppLocale,
    ) -> Option<(Vec<String>, usize)> {
        let prop = defs.property.iter().find(|prop| prop.name == name)?;
        let saved = slot_options(skin, self.0).get(name).cloned();
        let current = saved.unwrap_or_else(|| property_default(prop));
        let index = prop.item.iter().position(|item| item.name == current).unwrap_or(0);
        let labels =
            prop.item.iter().map(|item| defs.item_label(name, &item.name, locale).to_string());
        Some((labels.collect(), index))
    }

    pub(crate) fn settings(self, skin: &SkinConfig) -> Lr2SkinSettings<'_> {
        Lr2SkinSettings {
            path: skin_slot_path(skin, self.0),
            options: slot_options(skin, self.0),
            files: slot_files(skin, self.0),
            numeric: skin.numeric(self.0),
        }
    }

    /// The slot's path and options; the customize list changes with them.
    pub(crate) fn settings_key(self, skin: &SkinConfig) -> (String, BTreeMap<String, String>) {
        let settings = self.settings(skin);
        (settings.path.to_string(), settings.options.clone())
    }

    pub(crate) fn reload_request(self) -> SkinReloadRequest {
        let mut request = SkinReloadRequest::default();
        request_skin_reload(&mut request, self.0, false);
        request
    }

    /// Steps through BMZ's default skin and the installed candidates, wrapping
    /// around like LR2. Options of each skin are kept in the profile history.
    pub(crate) fn cycle_skin(
        self,
        skin: &mut SkinConfig,
        catalog: &SkinCatalog,
        app_paths: &AppPaths,
        direction: i32,
    ) -> bool {
        let candidates = slot_candidates(catalog, self.0);
        let paths: Vec<&str> =
            std::iter::once("").chain(candidates.iter().map(|c| c.path.as_str())).collect();
        let current = skin_slot_path(skin, self.0);
        let index = paths
            .iter()
            .position(|path| *path == current)
            .or_else(|| {
                let current = skin_history_path(app_paths, skin, current);
                paths.iter().position(|path| skin_history_path(app_paths, skin, path) == current)
            })
            .unwrap_or(0);
        let next = paths[step_index(index, paths.len(), direction)].to_string();
        switch_skin_slot(skin, self.0, app_paths, next)
    }
}

pub(crate) struct Lr2SkinSettings<'a> {
    pub(crate) path: &'a str,
    pub(crate) options: &'a BTreeMap<String, String>,
    pub(crate) files: &'a BTreeMap<String, String>,
    pub(crate) numeric: &'a SkinNumericConfig,
}

fn slot_options(skin: &SkinConfig, slot: SkinSlot) -> &BTreeMap<String, String> {
    match slot {
        SkinSlot::Select => &skin.select_options,
        SkinSlot::Decide => &skin.decide_options,
        SkinSlot::Title => &skin.title_options,
        SkinSlot::ModeSelect => &skin.mode_select_options,
        SkinSlot::Play4 => &skin.play4_options,
        SkinSlot::Play5 => &skin.play5_options,
        SkinSlot::Play6 => &skin.play6_options,
        SkinSlot::Play7 => &skin.play7_options,
        SkinSlot::Play8 => &skin.play8_options,
        SkinSlot::Play9 => &skin.play9_options,
        SkinSlot::Play10 => &skin.play10_options,
        SkinSlot::Play14 => &skin.play14_options,
        SkinSlot::Play24 => &skin.play24_options,
        SkinSlot::Play48 => &skin.play48_options,
        SkinSlot::Battle5 => &skin.battle5_options,
        SkinSlot::Battle7 => &skin.battle7_options,
        SkinSlot::Battle24 => &skin.battle24_options,
        SkinSlot::Result => &skin.result_options,
        SkinSlot::CourseResult => &skin.course_result_options,
    }
}

fn slot_files(skin: &SkinConfig, slot: SkinSlot) -> &BTreeMap<String, String> {
    match slot {
        SkinSlot::Select => &skin.select_files,
        SkinSlot::Decide => &skin.decide_files,
        SkinSlot::Title => &skin.title_files,
        SkinSlot::ModeSelect => &skin.mode_select_files,
        SkinSlot::Play4 => &skin.play4_files,
        SkinSlot::Play5 => &skin.play5_files,
        SkinSlot::Play6 => &skin.play6_files,
        SkinSlot::Play7 => &skin.play7_files,
        SkinSlot::Play8 => &skin.play8_files,
        SkinSlot::Play9 => &skin.play9_files,
        SkinSlot::Play10 => &skin.play10_files,
        SkinSlot::Play14 => &skin.play14_files,
        SkinSlot::Play24 => &skin.play24_files,
        SkinSlot::Play48 => &skin.play48_files,
        SkinSlot::Battle5 => &skin.battle5_files,
        SkinSlot::Battle7 => &skin.battle7_files,
        SkinSlot::Battle24 => &skin.battle24_files,
        SkinSlot::Result => &skin.result_files,
        SkinSlot::CourseResult => &skin.course_result_files,
    }
}

fn step_index(index: usize, len: usize, direction: i32) -> usize {
    if direction >= 0 { (index + 1) % len } else { (index + len - 1) % len }
}

/// One row of LR2's customize list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Lr2SkinItem {
    pub(crate) name: String,
    pub(crate) value: String,
}

/// The customize list of `target`'s current skin with the saved values,
/// falling back to the skin's defaults like the settings screen.
pub(crate) fn lr2_skin_items(
    target: Lr2SkinTarget,
    defs: &SceneSkinDefs,
    skin: &SkinConfig,
    app_paths: &AppPaths,
    text: Localizer,
) -> Vec<Lr2SkinItem> {
    let Lr2SkinSettings { path, options, files, numeric } = target.settings(skin);
    let context =
        std::cell::LazyCell::new(|| skin_root_path(app_paths, path, &skin.external_access));
    let locale = text.locale();
    let properties = defs.property.iter().map(|prop| {
        let value = property_selection_name(prop, options);
        Lr2SkinItem {
            name: defs.property_label(&prop.name, locale).to_owned(),
            value: defs.item_label(&prop.name, &value, locale).to_owned(),
        }
    });
    let file_items = defs.filepath.iter().map(|filepath| {
        let candidates = || context.as_ref().map(|c| c.choices(&filepath.path)).unwrap_or_default();
        let selected = files
            .get(&filepath.name)
            .cloned()
            .or_else(|| filepath_default(filepath, &candidates()))
            .unwrap_or_default();
        Lr2SkinItem {
            name: defs.filepath_label(&filepath.name, locale).to_owned(),
            value: filepath_value_label(defs, &filepath.name, &selected, candidates, text),
        }
    });
    let numbers = defs.number.iter().map(|number| Lr2SkinItem {
        name: number.name.clone(),
        value: number.value(&numeric.number).to_string(),
    });
    let anchor = target.0.has_notes_offset_center(defs).then(|| Lr2SkinItem {
        name: tr!(text, "skin-notes-offset-center"),
        value: notes_offset_center_label(numeric.notes_offset_center, text),
    });
    properties.chain(file_items).chain(numbers).chain(anchor).collect()
}

/// A customize row with every value it can take, for a list that chooses one directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lr2SkinItemChoices {
    /// Index in the skin's customize list (properties, then file selections).
    pub index: usize,
    pub name: String,
    /// `(stored value, label)` pairs.
    pub choices: Vec<(String, String)>,
    pub current: usize,
}

/// The customize rows of `target`'s current skin with the values each can take,
/// in the same order as [`lr2_skin_items`]. Rows with a single value are left out.
pub(crate) fn lr2_skin_item_choices(
    target: Lr2SkinTarget,
    defs: &SceneSkinDefs,
    skin: &SkinConfig,
    app_paths: &AppPaths,
    text: Localizer,
) -> Vec<Lr2SkinItemChoices> {
    let locale = text.locale();
    let options = slot_options(skin, target.0);
    let files = slot_files(skin, target.0);
    let context = (!defs.filepath.is_empty())
        .then(|| skin_root_path(app_paths, skin_slot_path(skin, target.0), &skin.external_access))
        .flatten();
    let properties = defs.property.iter().map(|prop| {
        let current = options.get(&prop.name).cloned().unwrap_or_else(|| property_default(prop));
        let choices: Vec<(String, String)> = prop
            .item
            .iter()
            .map(|item| {
                (item.name.clone(), defs.item_label(&prop.name, &item.name, locale).to_string())
            })
            .collect();
        let current = choices.iter().position(|(value, _)| *value == current).unwrap_or(0);
        (defs.property_label(&prop.name, locale).to_string(), choices, current)
    });
    let file_items = defs.filepath.iter().map(|filepath| {
        let candidates = context
            .as_ref()
            .map(|c| glob_candidates_for_skin(c, &filepath.path))
            .unwrap_or_default();
        let current = files
            .get(&filepath.name)
            .cloned()
            .or_else(|| filepath_default(filepath, &candidates))
            .unwrap_or_default();
        let current = normalize_filepath_selection(&current, &candidates).unwrap_or(current);
        let choices: Vec<(String, String)> = if context.is_some() {
            std::iter::once(RANDOM_FILE_SELECTION.to_string())
                .chain(candidates.iter().cloned())
                .map(|value| {
                    let label = filepath_value_label(
                        defs,
                        &filepath.name,
                        &value,
                        || candidates.as_slice().into(),
                        text,
                    );
                    (value, label)
                })
                .collect()
        } else {
            Vec::new()
        };
        let current = choices.iter().position(|(value, _)| *value == current).unwrap_or(0);
        (filepath.name.clone(), choices, current)
    });
    properties
        .chain(file_items)
        .enumerate()
        .filter(|(_, (_, choices, _))| choices.len() > 1)
        .map(|(index, (name, choices, current))| Lr2SkinItemChoices {
            index,
            name,
            choices,
            current,
        })
        .collect()
}

/// Sets customize row `index` to `value`, one of the stored values of
/// [`lr2_skin_item_choices`]. Returns false when the value does not change.
pub(crate) fn lr2_set_skin_item(
    target: Lr2SkinTarget,
    defs: &SceneSkinDefs,
    skin: &mut SkinConfig,
    index: usize,
    value: &str,
) -> bool {
    if let Some(prop) = defs.property.get(index) {
        if !prop.item.iter().any(|item| item.name == value) {
            return false;
        }
        let options = skin_slot_options_mut(skin, target.0);
        let current = options.get(&prop.name).cloned().unwrap_or_else(|| property_default(prop));
        if current == value {
            return false;
        }
        options.insert(prop.name.clone(), value.to_string());
        return true;
    }
    let Some(filepath) = defs.filepath.get(index - defs.property.len()) else {
        return false;
    };
    let files = skin_slot_files_mut(skin, target.0);
    if files.get(&filepath.name).is_some_and(|current| current == value) {
        return false;
    }
    files.insert(filepath.name.clone(), value.to_string());
    true
}

/// Steps the value of customize row `index`, wrapping around like LR2.
/// File selections step through RANDOM and the matching files.
pub(crate) fn lr2_cycle_skin_item(
    target: Lr2SkinTarget,
    defs: &SceneSkinDefs,
    skin: &mut SkinConfig,
    app_paths: &AppPaths,
    index: usize,
    direction: i32,
) -> bool {
    if let Some(prop) = defs.property.get(index) {
        if prop.item.is_empty() {
            return false;
        }
        let options = skin_slot_options_mut(skin, target.0);
        let current = property_selection_name(prop, options);
        let position = prop.item.iter().position(|item| item.name == current).unwrap_or(0);
        let next = prop.item[step_index(position, prop.item.len(), direction)].name.clone();
        // A single choice keeps its value; saving the default would only reload the skin.
        if next == current {
            return false;
        }
        options.insert(prop.name.clone(), next);
        return true;
    }
    if let Some(index) = index.checked_sub(defs.property.len() + defs.filepath.len()) {
        let numeric = skin.numeric(target.0);
        if let Some(number) = defs.number.get(index) {
            let current = number.value(&numeric.number);
            let next = if direction >= 0 {
                if current == number.max { number.min } else { current + 1 }
            } else if current == number.min {
                number.max
            } else {
                current - 1
            };
            if current == next {
                return false;
            }
            skin.numeric.entry(target.0).or_default().number.insert(number.name.clone(), next);
            return true;
        }
        if index == defs.number.len() && target.0.has_notes_offset_center(defs) {
            let current = NOTE_CENTERS
                .iter()
                .position(|value| *value == numeric.notes_offset_center)
                .unwrap_or_default();
            let next = NOTE_CENTERS[step_index(current, NOTE_CENTERS.len(), direction)];
            let values = skin.numeric.entry(target.0).or_default();
            values.notes_offset_center = next;
            if values.is_default() {
                skin.numeric.remove(&target.0);
            }
            return true;
        }
        return false;
    }
    let Some(filepath) = defs.filepath.get(index - defs.property.len()) else {
        return false;
    };
    let Some(context) =
        skin_root_path(app_paths, skin_slot_path(skin, target.0), &skin.external_access)
    else {
        return false;
    };
    let candidates = glob_candidates_for_skin(&context, &filepath.path);
    let values: Vec<String> = std::iter::once(RANDOM_FILE_SELECTION.to_string())
        .chain(candidates.iter().cloned())
        .collect();
    let files = skin_slot_files_mut(skin, target.0);
    let current = files
        .get(&filepath.name)
        .cloned()
        .or_else(|| filepath_default(filepath, &candidates))
        .unwrap_or_default();
    let current = normalize_filepath_selection(&current, &candidates).unwrap_or(current);
    let position = values.iter().position(|value| *value == current).unwrap_or(0);
    let next = values[step_index(position, values.len(), direction)].clone();
    if next == current {
        return false;
    }
    files.insert(filepath.name.clone(), next);
    true
}

use super::catalog::skin_history_path;
use super::*;
