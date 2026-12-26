use super::*;
use crate::config::settings_registry::{adjust_settings_value, format_settings_value};

pub(in crate::ui::profile_panel) fn build_profile_display_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    let profile = &mut *section.profile;
    let unrestricted = section.unrestricted;
    let text = section.text;
    SettingsSection::for_heading(SettingsHeading::HispeedLane, text)
        .scope(tr!(text, "settings-scope-profile"))
        .id_salt("profile_display")
        .show(ui, |ui| {
            let mut preset = profile.lane.hispeed_config();
            egui::ComboBox::new("profile_hispeed_mode", tr!(text, "profile-display-hispeed-mode"))
                .selected_text(hispeed_mode_label(preset))
                .show_ui(ui, |ui| {
                    for value in HispeedConfigPreset::ORDER {
                        ui.selectable_value(&mut preset, value, hispeed_mode_label(value));
                    }
                })
                .response
                .info_entry(
                    tr!(text, "profile-display-hispeed-mode"),
                    SettingsEntryId::HispeedMode,
                );
            profile.lane.set_hispeed_config(preset);
            if preset.supports_normal() {
                let normal_green = crate::config::play::normal_hispeed_green_number(
                    profile.lane.normal_hispeed_level,
                );
                ui.add(
                    egui::Slider::new(
                        &mut profile.lane.normal_hispeed_level,
                        crate::config::play::NORMAL_HISPEED_LEVEL_MIN
                            ..=crate::config::play::NORMAL_HISPEED_LEVEL_MAX,
                    )
                    .text(format!(
                        "{} ({normal_green})",
                        tr!(text, "profile-display-normal-hispeed")
                    )),
                )
                .info_entry(
                    tr!(text, "profile-display-normal-hispeed"),
                    SettingsEntryId::NormalHispeedLevel,
                );
            }
            if preset.supports_classic() {
                let hispeed_step =
                    normalize_classic_hispeed_step(profile.lane.classic_hispeed_step);
                ui.add(
                    egui::Slider::new(
                        &mut profile.lane.hispeed,
                        crate::config::play::HISPEED_MIN..=crate::config::play::HISPEED_MAX,
                    )
                    .step_by(hispeed_step as f64)
                    .text(tr!(text, "profile-display-hispeed")),
                )
                .info_entry(tr!(text, "profile-display-hispeed"), SettingsEntryId::Hispeed);
                ui.add(
                    egui::Slider::new(
                        &mut profile.lane.classic_hispeed_step,
                        CLASSIC_HISPEED_STEP_MIN..=HISPEED_STEP_MAX,
                    )
                    .step_by(0.01)
                    .text(tr!(text, "profile-display-classic-hispeed-step")),
                )
                .info_entry(
                    tr!(text, "profile-display-classic-hispeed-step"),
                    SettingsEntryId::ClassicHispeedStep,
                );
            }
            if preset.supports_floating() {
                ui.add(
                    egui::Slider::new(
                        &mut profile.lane.floating_hispeed_step,
                        FLOATING_HISPEED_STEP_MIN..=HISPEED_STEP_MAX,
                    )
                    .step_by(0.05)
                    .text(tr!(text, "profile-display-floating-hispeed-step")),
                )
                .info_entry(
                    tr!(text, "profile-display-floating-hispeed-step"),
                    SettingsEntryId::FloatingHispeedStep,
                );
            }
            if preset.supports_classic() || preset.supports_floating() {
                ui.label(tr!(text, "profile-display-step-range"));
            }
            if preset.supports_classic() || preset.supports_floating() {
                let change_type_label = |value| match value {
                    HispeedChangeTypeConfig::Fixed => {
                        tr!(text, "profile-display-hispeed-change-type-fixed")
                    }
                    HispeedChangeTypeConfig::Ratio => {
                        tr!(text, "profile-display-hispeed-change-type-ratio")
                    }
                };
                egui::ComboBox::new(
                    "profile_hispeed_change_type",
                    tr!(text, "profile-display-hispeed-change-type"),
                )
                .selected_text(change_type_label(profile.lane.hispeed_change_type))
                .show_ui(ui, |ui| {
                    for value in HispeedChangeTypeConfig::ORDER {
                        ui.selectable_value(
                            &mut profile.lane.hispeed_change_type,
                            value,
                            change_type_label(value),
                        );
                    }
                })
                .response
                .info_entry(
                    tr!(text, "profile-display-hispeed-change-type"),
                    SettingsEntryId::HispeedChangeType,
                );
                if profile.lane.hispeed_change_type == HispeedChangeTypeConfig::Ratio {
                    ui.add(
                        egui::Slider::new(
                            &mut profile.lane.hispeed_change_ratio,
                            HISPEED_CHANGE_RATIO_MIN..=HISPEED_CHANGE_RATIO_MAX,
                        )
                        .step_by(f64::from(HISPEED_CHANGE_RATIO_UNIT))
                        .text(tr!(text, "profile-display-hispeed-change-ratio")),
                    )
                    .info_entry(
                        tr!(text, "profile-display-hispeed-change-ratio"),
                        SettingsEntryId::HispeedChangeRatio,
                    );
                    ui.label(tr!(text, "profile-display-hispeed-change-ratio-help"));
                }
            }
            if preset.supports_floating() {
                ui.checkbox(
                    &mut profile.lane.hispeed_auto_adjust,
                    tr!(text, "profile-display-auto-adjust-hispeed"),
                )
                .info_entry(
                    tr!(text, "profile-display-auto-adjust-hispeed"),
                    SettingsEntryId::HispeedAutoAdjust,
                );
                ui.add(
                    egui::Slider::new(
                        &mut profile.lane.target_green_number,
                        TARGET_GREEN_NUMBER_MIN..=TARGET_GREEN_NUMBER_MAX,
                    )
                    .text(tr!(text, "profile-display-green-number")),
                )
                .info_entry(
                    tr!(text, "profile-display-green-number"),
                    SettingsEntryId::TargetGreenNumber,
                );
                let mut note_display_duration_ms =
                    crate::config::play::duration_ms_from_green_number(
                        profile.lane.target_green_number,
                    );
                let duration_changed = ui
                    .add(
                        egui::Slider::new(
                            &mut note_display_duration_ms,
                            crate::config::play::NOTE_DISPLAY_DURATION_MIN_MS
                                ..=crate::config::play::NOTE_DISPLAY_DURATION_MAX_MS,
                        )
                        .text(tr!(text, "profile-display-note-duration")),
                    )
                    .info_entry(
                        tr!(text, "profile-display-note-duration"),
                        SettingsEntryId::NoteDisplayDurationMs,
                    )
                    .changed();
                if duration_changed {
                    profile.lane.target_green_number =
                        crate::config::play::green_number_from_duration_ms(
                            note_display_duration_ms,
                        )
                        .clamp(TARGET_GREEN_NUMBER_MIN, TARGET_GREEN_NUMBER_MAX);
                }
            }
            ui.add_enabled_ui(unrestricted, |ui| {
                egui::ComboBox::from_label("HS-FIX")
                    .selected_text(hs_fix_label(profile.play.hs_fix))
                    .show_ui(ui, |ui| {
                        for (value, label) in [
                            (HsFixConfig::Off, "OFF"),
                            (HsFixConfig::StartBpm, "START BPM"),
                            (HsFixConfig::MaxBpm, "MAX BPM"),
                            (HsFixConfig::MainBpm, "MAIN BPM"),
                            (HsFixConfig::MinBpm, "MIN BPM"),
                        ] {
                            ui.selectable_value(&mut profile.play.hs_fix, value, label);
                        }
                    })
                    .response
                    .info_entry("HS-FIX", SettingsEntryId::HsFix);
            });
            let mut sudden_enabled = profile.play.lane_effect.sudden_enabled();
            if ui
                .checkbox(&mut sudden_enabled, tr!(text, "profile-display-sudden-enabled"))
                .info_entry(
                    tr!(text, "profile-display-sudden-enabled"),
                    SettingsEntryId::SuddenEnabled,
                )
                .changed()
            {
                profile.play.lane_effect =
                    profile.play.lane_effect.with_sudden_enabled(sudden_enabled);
            }
            let sudden_max = crate::config::play::lane_unit_max_for_other(profile.lane.lift);
            lane_unit_slider_with_max(ui, &mut profile.lane.sudden, "SUDDEN+", sudden_max)
                .info_entry("SUDDEN+", SettingsEntryId::Sudden);
            let lift_max = crate::config::play::lane_unit_max_for_other(profile.lane.sudden);
            ui.checkbox(&mut profile.lane.lift_enabled, tr!(text, "profile-display-lift-enabled"))
                .info_entry(
                    tr!(text, "profile-display-lift-enabled"),
                    SettingsEntryId::LiftEnabled,
                );
            lane_unit_slider_with_max(ui, &mut profile.lane.lift, "LIFT", lift_max)
                .info_entry("LIFT", SettingsEntryId::Lift);
            let mut hidden_enabled = profile.play.lane_effect.hidden_enabled();
            if ui
                .checkbox(&mut hidden_enabled, tr!(text, "profile-display-hidden-enabled"))
                .info_entry(
                    tr!(text, "profile-display-hidden-enabled"),
                    SettingsEntryId::HiddenEnabled,
                )
                .changed()
            {
                profile.play.lane_effect =
                    profile.play.lane_effect.with_hidden_enabled(hidden_enabled);
            }
            lane_unit_slider(ui, &mut profile.lane.hidden, "HIDDEN")
                .info_entry("HIDDEN", SettingsEntryId::Hidden);
            ui.checkbox(&mut profile.lane.constant_enabled, tr!(text, "profile-display-constant"))
                .info_entry(tr!(text, "profile-display-constant"), SettingsEntryId::Constant);
            ui.add_enabled(
                profile.lane.constant_enabled,
                egui::Slider::new(
                    &mut profile.lane.constant_fade_ms,
                    crate::config::play::CONSTANT_FADE_MIN_MS
                        ..=crate::config::play::CONSTANT_FADE_MAX_MS,
                )
                .text(tr!(text, "profile-display-constant-fade")),
            )
            .info_entry(
                tr!(text, "profile-display-constant-fade"),
                SettingsEntryId::ConstantFadeMs,
            );
            ui.horizontal_wrapped(|ui| {
                let label = tr!(text, "profile-display-hispeed-transition");
                ui.add(
                    egui::Slider::new(
                        &mut profile.lane.hispeed_transition_ms,
                        0..=crate::config::profile_config::HISPEED_TRANSITION_MS_MAX,
                    )
                    .suffix(" ms")
                    .text(&label),
                )
                .info_entry(&label, SettingsEntryId::HispeedTransitionMs);
                setting_help(ui, text, &label, "profile-display-hispeed-transition-help");
            });
            ui.horizontal_wrapped(|ui| {
                let label = tr!(text, "profile-display-invert-e2-key-green-number");
                ui.checkbox(&mut profile.input.invert_e2_key_green_number, &label)
                    .info_entry(&label, SettingsEntryId::InvertE2KeyGreenNumber);
                setting_help(ui, text, &label, "profile-display-invert-e2-key-green-number-help");
            });
            for id in SettingsEntryId::HISPEED_8K_ENTRIES.iter().copied() {
                let label = id.label();
                let current = format_settings_value(profile, id);
                egui::ComboBox::from_label(label)
                    .selected_text(&current)
                    .show_ui(ui, |ui| {
                        for value in ["DOWN", "UP"] {
                            // Each press of the registry's adjust flips the direction.
                            if ui.selectable_label(current == value, value).clicked()
                                && current != value
                            {
                                adjust_settings_value(profile, id, 1);
                            }
                        }
                    })
                    .response
                    .info_entry(label, id);
            }
        });
}
