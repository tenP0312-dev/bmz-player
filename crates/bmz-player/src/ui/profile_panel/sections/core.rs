use super::*;

use crate::config::profile_config::{
    MOUSE_SCRATCH_DISTANCE_MAX, MOUSE_SCRATCH_DISTANCE_MIN, MOUSE_SCRATCH_STOP_MS_MAX,
    MOUSE_SCRATCH_STOP_MS_MIN, MouseScratchMode, SelectInputModeConfig,
};
use crate::config::settings_registry::SettingsEntryId;

pub(in crate::ui::profile_panel) fn build_profile_basic_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    let profile = &mut *section.profile;
    let unrestricted = section.unrestricted;
    let text = section.text;
    SettingsSection::new(SettingsPage::General, tr!(text, "profile-basic-title"))
        .info(tr!(text, "profile-basic-title"), "settings-info-profile-basic")
        .scope(tr!(text, "settings-scope-profile"))
        .id_salt("profile_basic")
        .show(ui, |ui| {
            if !unrestricted {
                ui.disable();
            }
            ui.horizontal(|ui| {
                ui.label(tr!(text, "profile-display-name"));
                ui.text_edit_singleline(&mut profile.display_name);
            });
            ui.horizontal(|ui| {
                ui.label("ID");
                ui.monospace(&profile.id);
            });
        });
}

pub(in crate::ui::profile_panel) fn build_profile_volume_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    let profile = &mut *section.profile;
    let text = section.text;
    SettingsSection::for_heading(SettingsHeading::Volume, text).show(ui, |ui| {
        ui.checkbox(
            &mut profile.audio_mix.normalize_chart_volume,
            tr!(text, "profile-volume-normalize"),
        )
        .info_entry(tr!(text, "profile-volume-normalize"), SettingsEntryId::NormalizeChartVolume);
        ui.checkbox(
            &mut profile.audio_mix.normalize_system_bgm_volume,
            tr!(text, "profile-volume-normalize-system-bgm"),
        )
        .info_entry(
            tr!(text, "profile-volume-normalize-system-bgm"),
            SettingsEntryId::NormalizeSystemBgmVolume,
        );
        volume_slider(
            ui,
            &mut profile.audio_mix.master_volume,
            &tr!(text, "profile-volume-master"),
        )
        .info_entry(tr!(text, "profile-volume-master"), SettingsEntryId::MasterVolume);
        volume_slider(ui, &mut profile.audio_mix.key_volume, &tr!(text, "profile-volume-keysound"))
            .info_entry(tr!(text, "profile-volume-keysound"), SettingsEntryId::KeyVolume);
        ui.checkbox(
            &mut profile.audio_mix.auto_keysound,
            tr!(text, "profile-volume-keysound-auto"),
        )
        .info_entry(tr!(text, "profile-volume-keysound-auto"), SettingsEntryId::AutoKeysound);
        ui.add_enabled(
            profile.audio_mix.auto_keysound,
            egui::Checkbox::new(
                &mut profile.audio_mix.auto_keysound_fallback,
                tr!(text, "profile-volume-keysound-auto-fallback"),
            ),
        )
        .info_entry(
            tr!(text, "profile-volume-keysound-auto-fallback"),
            SettingsEntryId::AutoKeysoundFallback,
        );
        ui.add_enabled(
            profile.audio_mix.auto_keysound,
            egui::Checkbox::new(
                &mut profile.audio_mix.auto_keysound_mine,
                tr!(text, "profile-volume-keysound-auto-mine"),
            ),
        )
        .info_entry(
            tr!(text, "profile-volume-keysound-auto-mine"),
            SettingsEntryId::AutoKeysoundMine,
        );
        volume_slider(ui, &mut profile.audio_mix.bgm_volume, "BGM")
            .info_entry("BGM", SettingsEntryId::BgmVolume);
        volume_slider(
            ui,
            &mut profile.audio_mix.preview_volume,
            &tr!(text, "profile-volume-preview"),
        )
        .info_entry(tr!(text, "profile-volume-preview"), SettingsEntryId::PreviewVolume);
        volume_slider(
            ui,
            &mut profile.audio_mix.system_bgm_volume,
            &tr!(text, "profile-volume-system-bgm"),
        )
        .info_entry(tr!(text, "profile-volume-system-bgm"), SettingsEntryId::SystemBgmVolume);
        volume_slider(
            ui,
            &mut profile.audio_mix.system_se_volume,
            &tr!(text, "profile-volume-system-se"),
        )
        .info_entry(tr!(text, "profile-volume-system-se"), SettingsEntryId::SystemSeVolume);
    });
}

pub(in crate::ui::profile_panel) fn build_profile_judge_section(
    ui: &mut egui::Ui,
    app_paths: &AppPaths,
    section: &mut ProfileSectionContext<'_>,
) {
    let profile = &mut *section.profile;
    let unrestricted = section.unrestricted;
    let text = section.text;
    SettingsSection::for_heading(SettingsHeading::Judge, text).show(ui, |ui| {
        // 主ルールと採点ルールは、プレイ中は変えられない。
        ui.add_enabled_ui(unrestricted, |ui| build_play_rule_rows(ui, app_paths, profile, text));
        ui.horizontal_wrapped(|ui| {
            let label = tr!(text, "profile-judge-input-offset");
            offset_ms_slider(ui, &mut profile.judge.input_offset_us, &label)
                .info_entry(&label, SettingsEntryId::InputOffsetMs);
            setting_help(ui, text, &label, "settings-entry-description-input-offset");
        });
        ui.horizontal_wrapped(|ui| {
            let label = tr!(text, "profile-judge-visual-offset");
            offset_ms_slider(ui, &mut profile.judge.visual_offset_us, &label)
                .info_entry(&label, SettingsEntryId::VisualOffsetMs);
            setting_help(ui, text, &label, "settings-entry-description-visual-offset");
        });
        ui.checkbox(
            &mut profile.judge.visual_offset_auto_adjust,
            tr!(text, "profile-judge-auto-adjust"),
        )
        .info_entry(
            tr!(text, "profile-judge-auto-adjust"),
            SettingsEntryId::VisualOffsetAutoAdjust,
        );
        ui.checkbox(
            &mut profile.judge.visual_offset_auto_adjust_restore,
            tr!(text, "profile-judge-auto-adjust-restore"),
        )
        .info_entry(
            tr!(text, "profile-judge-auto-adjust-restore"),
            SettingsEntryId::VisualOffsetAutoAdjustRestore,
        );
        judge_algorithm_row(ui, profile, text);
        ui.horizontal_wrapped(|ui| {
            let label = tr!(text, "profile-fast-slow-mode");
            egui::ComboBox::new("profile_fast_slow_scope", &label)
                .selected_text(fast_slow_scope_label(text, profile.judge.fast_slow_display_scope))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut profile.judge.fast_slow_display_scope,
                        FastSlowDisplayScope::Auto,
                        fast_slow_scope_label(text, FastSlowDisplayScope::Auto),
                    );
                    ui.selectable_value(
                        &mut profile.judge.fast_slow_display_scope,
                        FastSlowDisplayScope::ThresholdMs,
                        fast_slow_scope_label(text, FastSlowDisplayScope::ThresholdMs),
                    );
                })
                .response
                .info_entry(&label, SettingsEntryId::FastSlowDisplayScope);
            setting_help(ui, text, &label, "profile-fast-slow-mode-help");
        });
        if profile.judge.fast_slow_display_scope == FastSlowDisplayScope::ThresholdMs {
            ui.add(
                egui::Slider::new(&mut profile.judge.fast_slow_display_threshold_ms, 0..=50)
                    .text(tr!(text, "profile-fast-slow-threshold")),
            )
            .info_entry(
                tr!(text, "profile-fast-slow-threshold"),
                SettingsEntryId::FastSlowDisplayThresholdMs,
            );
            ui.label(tr!(text, "profile-fast-slow-threshold-help"));
        }
    });
}

pub(in crate::ui::profile_panel) fn build_profile_select_input_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    let profile = &mut *section.profile;
    let text = section.text;
    SettingsSection::for_heading(SettingsHeading::SelectInput, text).show(ui, |ui| {
        egui::ComboBox::new(
            "profile_select_input_device",
            tr!(text, "profile-input-select-device"),
        )
        .selected_text(profile.input.select_input_mode.display_label())
        .show_ui(ui, |ui| {
            ui.selectable_value(
                &mut profile.input.select_input_mode,
                SelectInputModeConfig::Key7Key14,
                SelectInputModeConfig::Key7Key14.display_label(),
            );
            ui.selectable_value(
                &mut profile.input.select_input_mode,
                SelectInputModeConfig::Key9,
                SelectInputModeConfig::Key9.display_label(),
            );
        })
        .response
        .info_entry(tr!(text, "profile-input-select-device"), SettingsEntryId::SelectInputMode);
        let label = tr!(text, "profile-input-separate-numpad");
        ui.checkbox(&mut profile.input.separate_numpad, &label)
            .info_entry(&label, SettingsEntryId::SeparateNumpad);
        ui.small(tr!(text, "settings-entry-description-select-input-mode"));
    });
}

pub(in crate::ui::profile_panel) fn build_profile_analog_scratch_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    let profile = &mut *section.profile;
    let text = section.text;
    SettingsSection::for_heading(SettingsHeading::AnalogScratch, text).show(ui, |ui| {
        for (label, config, ids) in [
            (
                tr!(text, "settings-input-controller-1p"),
                &mut profile.input.gamepad1,
                [
                    SettingsEntryId::AnalogScratch1P,
                    SettingsEntryId::AnalogScratchSensitivity1P,
                    SettingsEntryId::AnalogScratchThreshold1P,
                    SettingsEntryId::AnalogScratchRotationScale1P,
                ],
            ),
            (
                tr!(text, "settings-input-controller-2p"),
                &mut profile.input.gamepad2,
                [
                    SettingsEntryId::AnalogScratch2P,
                    SettingsEntryId::AnalogScratchSensitivity2P,
                    SettingsEntryId::AnalogScratchThreshold2P,
                    SettingsEntryId::AnalogScratchRotationScale2P,
                ],
            ),
        ] {
            ui.label(label);
            ui.checkbox(&mut config.analog_scratch, tr!(text, "profile-input-analog-scratch"))
                .info_entry(tr!(text, "profile-input-analog-scratch"), ids[0]);
            ui.add_enabled(
                config.analog_scratch,
                egui::Slider::new(&mut config.analog_scratch_sensitivity, 0.1..=5.0)
                    .text(tr!(text, "profile-input-analog-sensitivity")),
            )
            .info_entry(tr!(text, "profile-input-analog-sensitivity"), ids[1]);
            ui.add_enabled(
                config.analog_scratch,
                egui::Slider::new(&mut config.analog_scratch_threshold, 1..=1000)
                    .text(tr!(text, "profile-input-analog-stop-threshold")),
            )
            .info_entry(tr!(text, "profile-input-analog-stop-threshold"), ids[2]);
            ui.add_enabled(
                config.analog_scratch,
                egui::Slider::new(&mut config.analog_scratch_rotation_scale, 0.01..=10.0)
                    .step_by(0.01)
                    .fixed_decimals(2)
                    .text(tr!(text, "profile-input-analog-rotation-scale")),
            )
            .info_entry(tr!(text, "profile-input-analog-rotation-scale"), ids[3]);
            ui.separator();
        }
        let label = tr!(text, "profile-input-mouse-scratch");
        let mouse_label = |mode: MouseScratchMode| match mode {
            MouseScratchMode::Off => tr!(text, "profile-input-mouse-scratch-off"),
            MouseScratchMode::Vertical => tr!(text, "profile-input-mouse-scratch-vertical"),
            MouseScratchMode::Horizontal => tr!(text, "profile-input-mouse-scratch-horizontal"),
        };
        egui::ComboBox::from_label(&label)
            .selected_text(mouse_label(profile.input.mouse_scratch))
            .show_ui(ui, |ui| {
                for mode in MouseScratchMode::ALL {
                    ui.selectable_value(&mut profile.input.mouse_scratch, mode, mouse_label(mode));
                }
            })
            .response
            .info_entry(&label, SettingsEntryId::MouseScratch);
        let enabled = profile.input.mouse_scratch != MouseScratchMode::Off;
        let label = tr!(text, "profile-input-mouse-scratch-distance");
        ui.add_enabled(
            enabled,
            egui::Slider::new(
                &mut profile.input.mouse_scratch_distance,
                MOUSE_SCRATCH_DISTANCE_MIN..=MOUSE_SCRATCH_DISTANCE_MAX,
            )
            .text(&label),
        )
        .info_entry(&label, SettingsEntryId::MouseScratchDistance);
        let label = tr!(text, "profile-input-mouse-scratch-stop-ms");
        ui.add_enabled(
            enabled,
            egui::Slider::new(
                &mut profile.input.mouse_scratch_stop_ms,
                MOUSE_SCRATCH_STOP_MS_MIN..=MOUSE_SCRATCH_STOP_MS_MAX,
            )
            .suffix(" ms")
            .text(&label),
        )
        .info_entry(&label, SettingsEntryId::MouseScratchStopMs);
    });
}

pub(in crate::ui::profile_panel) fn build_profile_lane_cover_control_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    use crate::config::profile_config::{
        LANE_COVER_HOLD_DELAY_MS_MAX, LANE_COVER_HOLD_STEP_MAX, LANE_COVER_HOLD_STEP_MIN,
        LANE_COVER_STEP_MAX, LANE_COVER_STEP_MIN, LANE_COVER_WHEEL_STEP_MAX,
        LANE_COVER_WHEEL_STEP_MIN,
    };
    let input = &mut section.profile.input;
    let text = section.text;
    SettingsSection::for_heading(SettingsHeading::LaneCoverControl, text).show(ui, |ui| {
        for (value, range, suffix, id) in [
            (
                &mut input.lane_cover_step,
                LANE_COVER_STEP_MIN..=LANE_COVER_STEP_MAX,
                "",
                SettingsEntryId::LaneCoverStep,
            ),
            (
                &mut input.lane_cover_hold_delay_ms,
                0..=LANE_COVER_HOLD_DELAY_MS_MAX,
                " ms",
                SettingsEntryId::LaneCoverHoldDelayMs,
            ),
            (
                &mut input.lane_cover_hold_step,
                LANE_COVER_HOLD_STEP_MIN..=LANE_COVER_HOLD_STEP_MAX,
                "",
                SettingsEntryId::LaneCoverHoldStep,
            ),
            (
                &mut input.lane_cover_wheel_step,
                LANE_COVER_WHEEL_STEP_MIN..=LANE_COVER_WHEEL_STEP_MAX,
                "",
                SettingsEntryId::LaneCoverWheelStep,
            ),
        ] {
            ui.add(egui::Slider::new(value, range).suffix(suffix).text(id.label()))
                .info_entry(id.label(), id);
        }
    });
}

pub(in crate::ui::profile_panel) fn build_profile_chatter_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    let profile = &mut *section.profile;
    let text = section.text;
    SettingsSection::for_heading(SettingsHeading::Chatter, text).show(ui, |ui| {
        ui.add(
            egui::Slider::new(
                &mut profile.input.keyboard_release_bounce_ms,
                0..=RELEASE_BOUNCE_MS_MAX,
            )
            .text(tr!(text, "profile-input-keyboard-release-bounce-ms")),
        )
        .info_entry(
            tr!(text, "profile-input-keyboard-release-bounce-ms"),
            SettingsEntryId::KeyboardReleaseBounceMs,
        );
        ui.add(
            egui::Slider::new(
                &mut profile.input.controller_release_bounce_ms,
                0..=RELEASE_BOUNCE_MS_MAX,
            )
            .text(tr!(text, "profile-input-controller-release-bounce-ms")),
        )
        .info_entry(
            tr!(text, "profile-input-controller-release-bounce-ms"),
            SettingsEntryId::ControllerReleaseBounceMs,
        );
        ui.label(tr!(text, "profile-input-release-bounce-help"));
    });
}

pub(in crate::ui::profile_panel) fn build_profile_replay_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    let profile = &mut *section.profile;
    let unrestricted = section.unrestricted;
    let text = section.text;
    SettingsSection::for_heading(SettingsHeading::Replay, text).show(ui, |ui| {
        if !unrestricted {
            ui.disable();
        }
        ui.checkbox(&mut profile.replay.auto_save, tr!(text, "profile-replay-auto-save"))
            .info_entry(tr!(text, "profile-replay-auto-save"), SettingsEntryId::ReplayAutoSave);
        for (index, rule) in profile.replay.slot_rules.iter_mut().enumerate() {
            egui::ComboBox::new(
                ("profile_replay_slot", index),
                tr!(text, "profile-replay-slot", "number" => index + 1),
            )
            .selected_text(replay_slot_rule_label(*rule))
            .show_ui(ui, |ui| {
                for value in [
                    ReplaySlotRule::Disabled,
                    ReplaySlotRule::Always,
                    ReplaySlotRule::ScoreUpdate,
                    ReplaySlotRule::BpUpdate,
                    ReplaySlotRule::MaxComboUpdate,
                    ReplaySlotRule::ClearUpdate,
                ] {
                    ui.selectable_value(rule, value, replay_slot_rule_label(value));
                }
            })
            .response
            .info_entry(
                tr!(text, "profile-replay-slot", "number" => index + 1),
                [
                    SettingsEntryId::ReplaySlot1Rule,
                    SettingsEntryId::ReplaySlot2Rule,
                    SettingsEntryId::ReplaySlot3Rule,
                    SettingsEntryId::ReplaySlot4Rule,
                ][index.min(3)],
            );
        }
    });
}

pub(in crate::ui::profile_panel) fn build_profile_system_sound_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    let profile = &mut *section.profile;
    let text = section.text;
    SettingsSection::new(SettingsPage::Audio, tr!(text, "profile-system-sound-title"))
        .scope(tr!(text, "settings-scope-profile"))
        .id_salt("profile_system_sound")
        .show(ui, |ui| {
            system_sound_path_row(
                ui,
                text,
                &tr!(text, "profile-system-sound-bgm-root"),
                &mut profile.system_sound.bgm_dir,
                "settings-info-system-sound-set-root",
            );
            system_sound_path_row(
                ui,
                text,
                &tr!(text, "profile-system-sound-se-root"),
                &mut profile.system_sound.se_dir,
                "settings-info-system-sound-se-root",
            );
            system_sound_path_row(
                ui,
                text,
                &tr!(text, "profile-system-sound-fallback"),
                &mut profile.system_sound.default_sound_dir,
                "settings-info-system-sound-fallback",
            );
            if profile.system_sound.uses_default_bgm_dir()
                || profile.system_sound.uses_default_se_dir()
            {
                ui.label(tr!(text, "profile-system-sound-bundled-help"));
            }
            ui.label(tr!(text, "profile-system-sound-rescan-help"));
        });
}

/// 主ルールと比較ルールのどちらにLR2が含まれても、設定の直後に適用範囲を示す。
fn judge_algorithm_row(ui: &mut egui::Ui, profile: &mut ProfileConfig, text: Localizer) {
    let availability = SettingsEntryId::JudgeAlgorithm.availability(profile);
    ui.add_enabled_ui(availability.is_available(), |ui| {
        egui::ComboBox::new("profile_judge_algorithm", tr!(text, "profile-judge-algorithm"))
            .selected_text(judge_algorithm_label(profile.judge.judge_algorithm))
            .show_ui(ui, |ui| {
                for value in [
                    JudgeAlgorithmConfig::Combo,
                    JudgeAlgorithmConfig::Duration,
                    JudgeAlgorithmConfig::Lowest,
                ] {
                    ui.selectable_value(
                        &mut profile.judge.judge_algorithm,
                        value,
                        judge_algorithm_label(value),
                    );
                }
            })
            .response
            .info_entry(tr!(text, "profile-judge-algorithm"), SettingsEntryId::JudgeAlgorithm);
    });
    if let Some(key) = availability.message_key() {
        ui.label(egui::RichText::new(text.text(key)).weak());
    }
}
