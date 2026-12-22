use super::*;

use crate::config::profile_config::SongPreviewMode;

pub(in crate::ui::profile_panel) fn build_profile_select_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    let profile = &mut *section.profile;
    let unrestricted = section.unrestricted;
    let text = section.text;
    SettingsSection::for_heading(SettingsHeading::SelectSongs, text).show(ui, |ui| {
        if !unrestricted {
            ui.disable();
        }
        ui.group(|ui| {
            ui.checkbox(&mut profile.select.random_select, "RANDOM SELECT")
                .info_entry("RANDOM SELECT", SettingsEntryId::SelectRandomSelect);
            ui.checkbox(&mut profile.select.random_select_no_play, "NO PLAY RANDOM SELECT")
                .info_entry("NO PLAY RANDOM SELECT", SettingsEntryId::SelectRandomNoPlay);
            ui.checkbox(&mut profile.select.random_select_failed, "FAILED RANDOM SELECT")
                .info_entry("FAILED RANDOM SELECT", SettingsEntryId::SelectRandomFailed);
            ui.checkbox(&mut profile.select.random_select_not_easy, "NOT EASY RANDOM SELECT")
                .info_entry("NOT EASY RANDOM SELECT", SettingsEntryId::SelectRandomNotEasy);
            ui.checkbox(&mut profile.select.random_select_not_clear, "NOT CLEAR RANDOM SELECT")
                .info_entry("NOT CLEAR RANDOM SELECT", SettingsEntryId::SelectRandomNotClear);
            ui.checkbox(&mut profile.select.random_select_not_hard, "NOT HARD RANDOM SELECT")
                .info_entry("NOT HARD RANDOM SELECT", SettingsEntryId::SelectRandomNotHard);
            ui.checkbox(&mut profile.select.random_select_not_ex_hard, "NOT EX-HARD RANDOM SELECT")
                .info_entry("NOT EX-HARD RANDOM SELECT", SettingsEntryId::SelectRandomNotExHard);
            ui.checkbox(
                &mut profile.select.random_select_not_full_combo,
                "NOT FULL COMBO RANDOM SELECT",
            )
            .info_entry("NOT FULL COMBO RANDOM SELECT", SettingsEntryId::SelectRandomNotFullCombo);
        });
        ui.small(tr!(text, "settings-entry-description-random-select"));
        ui.add_space(8.0);
        let mix = &mut profile.select.random_mix;
        let level = |zero: &'static str| move |value: u32| mix_level_text(value, zero);
        mix_slider(
            ui,
            &mut mix.target_level,
            99,
            SettingsEntryId::RandomMixTargetLevel,
            level("OFF"),
        );
        mix_slider(
            ui,
            &mut mix.max_level,
            99,
            SettingsEntryId::RandomMixMaxLevel,
            level("NO LIMIT"),
        );
        mix_slider(
            ui,
            &mut mix.min_level,
            99,
            SettingsEntryId::RandomMixMinLevel,
            level("NO LIMIT"),
        );
        mix_slider(ui, &mut mix.bpm_range, 99, SettingsEntryId::RandomMixBpmRange, |value| {
            if value == 0 { "NO LIMIT".to_string() } else { format!("+- {value} BPM") }
        });
        mix_slider(ui, &mut mix.max_bpm, 990, SettingsEntryId::RandomMixMaxBpm, mix_bpm_text);
        mix_slider(ui, &mut mix.min_bpm, 990, SettingsEntryId::RandomMixMinBpm, mix_bpm_text);
        mix_slider(ui, &mut mix.stages, 5, SettingsEntryId::RandomMixStages, |value| {
            if value == 0 { "RANDOM".to_string() } else { format!("{value} STAGE") }
        });
        ui.add_space(8.0);
        ui.add(
            egui::Slider::new(&mut profile.select.exit_hold_ms, 0..=5000)
                .text(tr!(text, "profile-select-exit-hold")),
        )
        .info_entry(tr!(text, "profile-select-exit-hold"), SettingsEntryId::SelectExitHoldMs);
        ui.small(tr!(text, "profile-select-exit-hold-help"));
        ui.add_space(8.0);
        ui.checkbox(&mut profile.daily_result.show, tr!(text, "profile-daily-result"));
        ui.small(tr!(text, "profile-daily-result-help"));
        ui.add_space(8.0);
        egui::ComboBox::new(
            "profile_select_difficulty_display",
            tr!(text, "profile-select-difficulty-display"),
        )
        .selected_text(difficulty_display_label(text, profile.select.difficulty_display))
        .show_ui(ui, |ui| {
            for value in [DifficultyDisplay::Separate, DifficultyDisplay::Grouped] {
                ui.selectable_value(
                    &mut profile.select.difficulty_display,
                    value,
                    difficulty_display_label(text, value),
                );
            }
        })
        .response
        .info_entry(
            tr!(text, "profile-select-difficulty-display"),
            SettingsEntryId::SelectDifficultyDisplay,
        );
        ui.add_space(8.0);
        select_button_action_combo(
            ui,
            text,
            "profile_select_start_button_action",
            "profile-select-start-button-action",
            SettingsEntryId::SelectStartButtonAction,
            &mut profile.select.start_button_action,
        );
        select_button_action_combo(
            ui,
            text,
            "profile_select_select_button_action",
            "profile-select-select-button-action",
            SettingsEntryId::SelectSelectButtonAction,
            &mut profile.select.select_button_action,
        );
        ui.small(tr!(text, "profile-select-button-action-help"));
        ui.add_space(8.0);
        egui::ComboBox::new(
            "profile_select_difficulty_table_level_display",
            tr!(text, "profile-select-difficulty-table-level-display"),
        )
        .selected_text(difficulty_table_level_display_label(
            text,
            profile.select.difficulty_table_level_display,
        ))
        .show_ui(ui, |ui| {
            for value in [DifficultyTableLevelDisplay::Table, DifficultyTableLevelDisplay::Chart] {
                ui.selectable_value(
                    &mut profile.select.difficulty_table_level_display,
                    value,
                    difficulty_table_level_display_label(text, value),
                );
            }
        })
        .response
        .info_entry(
            tr!(text, "profile-select-difficulty-table-level-display"),
            SettingsEntryId::DifficultyTableLevelDisplay,
        );
        ui.add_space(8.0);
        let preview_mode = &mut profile.audio_mix.song_preview_mode;
        egui::ComboBox::new("song_preview_mode", tr!(text, "profile-preview-mode"))
            .selected_text(text.text(preview_mode.label_key()))
            .show_ui(ui, |ui| {
                for mode in SongPreviewMode::ORDER {
                    ui.selectable_value(preview_mode, mode, text.text(mode.label_key()));
                }
            })
            .response
            .info_entry(tr!(text, "profile-preview-mode"), SettingsEntryId::SongPreviewMode);
        ui.add(
            egui::Slider::new(&mut profile.input.analog_ticks_per_scroll, 1..=100)
                .suffix(" ticks")
                .text(SettingsEntryId::AnalogTicksPerScroll.label()),
        )
        .info_entry(
            SettingsEntryId::AnalogTicksPerScroll.label(),
            SettingsEntryId::AnalogTicksPerScroll,
        );
        let label = tr!(text, "profile-input-analog-scroll-enabled");
        ui.checkbox(&mut profile.input.analog_scroll, &label)
            .info_entry(&label, SettingsEntryId::AnalogScrollEnabled);
    });
}

fn mix_level_text(value: u32, zero: &str) -> String {
    if value == 0 { zero.to_string() } else { format!("LEVEL {value}") }
}

fn mix_bpm_text(value: u32) -> String {
    if value == 0 { "NO LIMIT".to_string() } else { format!("{value} BPM") }
}

/// A RANDOM MIX row. The value text matches the settings folder's row.
fn mix_slider(
    ui: &mut egui::Ui,
    value: &mut u32,
    max: u32,
    id: SettingsEntryId,
    format: impl Fn(u32) -> String,
) {
    let label = id.label();
    ui.add(
        egui::Slider::new(value, 0..=max)
            .custom_formatter(move |value, _| format(value as u32))
            .text(label),
    )
    .info_entry(label, id);
}

fn select_button_action_combo(
    ui: &mut egui::Ui,
    text: Localizer,
    id: &str,
    label_key: &str,
    entry: SettingsEntryId,
    value: &mut SelectButtonAction,
) {
    let label = text.text(label_key);
    egui::ComboBox::new(id, label.as_str())
        .selected_text(select_button_action_label(text, *value))
        .show_ui(ui, |ui| {
            for candidate in [
                SelectButtonAction::Option,
                SelectButtonAction::Difficulty,
                SelectButtonAction::KeyMode,
            ] {
                ui.selectable_value(value, candidate, select_button_action_label(text, candidate));
            }
        })
        .response
        .info_entry(label.as_str(), entry);
    ui.add_space(4.0);
}

pub(in crate::ui) fn select_button_action_label(
    text: Localizer,
    value: SelectButtonAction,
) -> String {
    match value {
        SelectButtonAction::Option => text.text("profile-select-button-action-option"),
        SelectButtonAction::Difficulty => text.text("profile-select-button-action-difficulty"),
        SelectButtonAction::KeyMode => text.text("profile-select-button-action-key-mode"),
    }
}

pub(in crate::ui) fn difficulty_display_label(text: Localizer, value: DifficultyDisplay) -> String {
    match value {
        DifficultyDisplay::Separate => text.text("profile-select-difficulty-display-separate"),
        DifficultyDisplay::Grouped => text.text("profile-select-difficulty-display-grouped"),
    }
}

pub(in crate::ui) fn difficulty_table_level_display_label(
    text: Localizer,
    value: DifficultyTableLevelDisplay,
) -> String {
    match value {
        DifficultyTableLevelDisplay::Table => text.text("profile-select-level-table"),
        DifficultyTableLevelDisplay::Chart => text.text("profile-select-level-chart"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn difficulty_table_level_display_labels_are_localized() {
        assert_eq!(
            difficulty_table_level_display_label(
                Localizer::new(AppLocale::Ja),
                DifficultyTableLevelDisplay::Table,
            ),
            "難易度表レベル"
        );
        assert_eq!(
            difficulty_table_level_display_label(
                Localizer::new(AppLocale::En),
                DifficultyTableLevelDisplay::Chart,
            ),
            "Chart's original level"
        );
    }
}
