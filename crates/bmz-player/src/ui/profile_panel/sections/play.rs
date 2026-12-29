use super::*;
use crate::config::play::{FREQ_SEMITONES_MAX, FREQ_SEMITONES_MIN, format_freq};
use crate::config::profile_config::{
    AdditionalRule, EXTRA_NOTE_MAX_DEPTH, KeyModeConversionConfig, MAX_ADDITIONAL_PLUGIN_RULES,
    PLAY_EXIT_HOLD_MAX_MS, PLAY_EXIT_HOLD_MIN_MS, PlayDefaultsConfig, SRandomCorrectionConfig,
    SevenToNinePattern, SevenToNineRuleMode, SevenToNineType,
};
/// 判定の見出しの先頭に出す、主ルールと採点ルール。
pub(in crate::ui::profile_panel) fn build_play_rule_rows(
    ui: &mut egui::Ui,
    app_paths: &AppPaths,
    profile: &mut ProfileConfig,
    text: Localizer,
) {
    egui::ComboBox::new("profile_rule", tr!(text, "profile-play-rule"))
        .selected_text(profile.play.rule_mode.display_name())
        .show_ui(ui, |ui| {
            for rule in RuleMode::SELECTABLE {
                ui.selectable_value(&mut profile.play.rule_mode, rule, rule.display_name());
            }
        })
        .response
        .info_entry(tr!(text, "profile-play-rule"), SettingsEntryId::RuleMode);
    ui.horizontal_wrapped(|ui| scoring_rules(ui, &mut profile.play, text));
    build_main_plugin_rows(ui, app_paths, profile, text);
    build_additional_plugin_rows(ui, app_paths, profile, text);
}

/// 採点する内蔵ルール。主ルールは印を付けて固定し、手で選んだ分は変えない。
fn scoring_rules(ui: &mut egui::Ui, play: &mut PlayDefaultsConfig, text: Localizer) {
    ui.label(tr!(text, "profile-play-score-rules"))
        .info(tr!(text, "profile-play-score-rules"), "settings-info-score-rules");
    for rule in RuleMode::SELECTABLE {
        let item = AdditionalRule::Builtin(rule);
        let primary = play.rule_mode == rule;
        let mut checked = primary || play.additional_rules.contains(&item);
        let checkbox = egui::Checkbox::new(&mut checked, rule.display_name());
        if ui.add_enabled(!primary, checkbox).changed() {
            play.additional_rules.retain(|r| *r != item);
            if checked {
                play.additional_rules.push(item);
            }
        }
    }
}

/// 通常モードの主判定にする判定プラグインと、そのとき IR に送る裏の判定（Issue #205）。
fn build_main_plugin_rows(
    ui: &mut egui::Ui,
    app_paths: &AppPaths,
    profile: &mut ProfileConfig,
    text: Localizer,
) {
    let dir = crate::judge_plugins::judges_dir(app_paths);
    let mut ids: Vec<String> =
        crate::judge_plugins::list_plugin_files(&dir).into_iter().map(|f| f.id).collect();
    if let Some(id) = profile.play.main_judge_plugin.as_deref()
        && !ids.iter().any(|seen| seen == id)
    {
        ids.push(id.to_owned());
    }
    if ids.is_empty() {
        return;
    }
    let off = tr!(text, "profile-play-main-judge-plugin-off");
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!(text, "profile-play-main-judge-plugin"))
            .info(tr!(text, "profile-play-main-judge-plugin"), "settings-info-main-judge-plugin");
        egui::ComboBox::new("profile_main_judge_plugin", "")
            .selected_text(profile.play.main_judge_plugin.as_deref().unwrap_or(&off))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut profile.play.main_judge_plugin, None, off.as_str());
                for id in &ids {
                    ui.selectable_value(&mut profile.play.main_judge_plugin, Some(id.clone()), id);
                }
            });
    });
    if profile.play.main_judge_plugin.is_none() {
        return;
    }
    // IR に送る裏の判定は、採点に入れた内蔵ルールのうち IR に送れるものから 1 つ選ぶ。
    let candidates: Vec<RuleMode> = profile
        .play
        .plugin_main_builtin_rules()
        .filter(|mode| bmz_gameplay::judge_id::JudgeId::Builtin(*mode).ir_eligible())
        .collect();
    if profile.play.ir_judge_rule.is_some_and(|rule| !candidates.contains(&rule)) {
        profile.play.ir_judge_rule = None;
    }
    let none = tr!(text, "profile-play-ir-judge-none");
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!(text, "profile-play-ir-judge"))
            .info(tr!(text, "profile-play-ir-judge"), "settings-info-ir-judge");
        egui::ComboBox::new("profile_ir_judge_rule", "")
            .selected_text(
                profile.play.ir_judge_rule.map_or(none.clone(), |rule| rule.display_name().into()),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut profile.play.ir_judge_rule, None, none.as_str());
                for rule in candidates {
                    ui.selectable_value(
                        &mut profile.play.ir_judge_rule,
                        Some(rule),
                        rule.display_name(),
                    );
                }
            });
    });
}

/// 「採点するルール」の判定プラグイン。`data/judges/` にあるものを選ぶ。
/// 見つからない設定済みのプラグインも並べ、外せるようにする。
fn build_additional_plugin_rows(
    ui: &mut egui::Ui,
    app_paths: &AppPaths,
    profile: &mut ProfileConfig,
    text: Localizer,
) {
    let dir = crate::judge_plugins::judges_dir(app_paths);
    let mut ids: Vec<String> =
        crate::judge_plugins::list_plugin_files(&dir).into_iter().map(|f| f.id).collect();
    for rule in &profile.play.additional_rules {
        if let Some(id) = rule.plugin_id()
            && !ids.iter().any(|seen| seen == id)
        {
            ids.push(id.to_owned());
        }
    }
    if ids.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!(text, "profile-play-score-rule-plugins"))
            .info(tr!(text, "profile-play-score-rule-plugins"), "settings-info-score-rule-plugins");
        let selected = profile.play.additional_plugin_rules().len();
        for id in ids {
            let position = profile
                .play
                .additional_rules
                .iter()
                .position(|rule| rule.plugin_id() == Some(id.as_str()));
            let mut checked = position.is_some();
            let enabled = checked || selected < MAX_ADDITIONAL_PLUGIN_RULES;
            if ui.add_enabled(enabled, egui::Checkbox::new(&mut checked, &id)).changed() {
                match (checked, position) {
                    (false, Some(index)) => {
                        profile.play.additional_rules.remove(index);
                    }
                    (true, None) => profile
                        .play
                        .additional_rules
                        .push(AdditionalRule::Plugin { id: id.clone(), gauge_kind: None }),
                    _ => {}
                }
            }
        }
    });
}

/// 「プレイオプション」: ゲージ・配置・ターゲットと、折りたたんだ「アシスト」。
pub(in crate::ui::profile_panel) fn build_profile_play_options_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    let profile = &mut *section.profile;
    let unrestricted = section.unrestricted;
    let text = section.text;
    SettingsSection::for_heading(SettingsHeading::PlayOptions, text).show(ui, |ui| {
        if !unrestricted {
            ui.disable();
        }
        egui::ComboBox::new("profile_gauge", tr!(text, "profile-play-gauge"))
            .selected_text(gauge_label(profile.play.gauge))
            .show_ui(ui, |ui| {
                for (value, label) in [
                    (GaugeTypeConfig::AssistEasy, "ASSIST EASY"),
                    (GaugeTypeConfig::Easy, "EASY"),
                    (GaugeTypeConfig::Normal, "NORMAL"),
                    (GaugeTypeConfig::Hard, "HARD"),
                    (GaugeTypeConfig::ExHard, "EX HARD"),
                    (GaugeTypeConfig::Hazard, "HAZARD"),
                    (GaugeTypeConfig::AutoShift, "AUTO SHIFT"),
                ] {
                    ui.selectable_value(&mut profile.play.gauge, value, label);
                }
            })
            .response
            .info_entry(tr!(text, "profile-play-gauge"), SettingsEntryId::Gauge);
        ui.horizontal_wrapped(|ui| {
            let label = tr!(text, "profile-play-gauge-auto-shift");
            egui::ComboBox::new("profile_gauge_auto_shift", &label)
                .selected_text(gauge_auto_shift_label(profile.play.gauge_auto_shift))
                .show_ui(ui, |ui| {
                    for (value, label) in [
                        (GaugeAutoShiftConfig::Off, "OFF"),
                        (GaugeAutoShiftConfig::Continue, "CONTINUE"),
                        (GaugeAutoShiftConfig::HardToGroove, "HARD->GROOVE"),
                        (GaugeAutoShiftConfig::BestClear, "BEST CLEAR"),
                        (GaugeAutoShiftConfig::SelectToUnder, "SELECT UNDER"),
                    ] {
                        ui.selectable_value(&mut profile.play.gauge_auto_shift, value, label);
                    }
                })
                .response
                .info_entry(&label, SettingsEntryId::GaugeAutoShift);
            setting_help(ui, text, &label, "settings-entry-description-gauge-auto-shift");
        });
        egui::ComboBox::new("profile_gas_floor", tr!(text, "profile-play-gas-floor"))
            .selected_text(bottom_shiftable_gauge_label(profile.play.bottom_shiftable_gauge))
            .show_ui(ui, |ui| {
                for (value, label) in [
                    (BottomShiftableGaugeConfig::AssistEasy, "ASSIST EASY"),
                    (BottomShiftableGaugeConfig::Easy, "EASY"),
                    (BottomShiftableGaugeConfig::Normal, "NORMAL"),
                ] {
                    ui.selectable_value(&mut profile.play.bottom_shiftable_gauge, value, label);
                }
            })
            .response
            .info_entry(tr!(text, "profile-play-gas-floor"), SettingsEntryId::BottomShiftableGauge);
        ui.horizontal_wrapped(|ui| {
            let label = tr!(text, "profile-play-assist-easy-equal-damage");
            ui.checkbox(&mut profile.play.assist_easy_equal_damage, &label)
                .info_entry(&label, SettingsEntryId::AssistEasyEqualDamage);
            setting_help(ui, text, &label, "settings-entry-description-assist-easy-equal-damage");
        });
        ui.separator();
        egui::ComboBox::new("profile_random", tr!(text, "profile-play-random"))
            .selected_text(random_label(profile.play.random))
            .show_ui(ui, |ui| {
                for (value, label) in random_options() {
                    ui.selectable_value(&mut profile.play.random, value, label);
                }
            })
            .response
            .info_entry(tr!(text, "profile-play-random"), SettingsEntryId::Random);
        egui::ComboBox::new("profile_random_2p", tr!(text, "profile-play-random-2p"))
            .selected_text(random_label(profile.play.random2))
            .show_ui(ui, |ui| {
                for (value, label) in random_options() {
                    ui.selectable_value(&mut profile.play.random2, value, label);
                }
            })
            .response
            .info_entry(tr!(text, "profile-play-random-2p"), SettingsEntryId::Random2);
        egui::ComboBox::new("profile_dp_option", tr!(text, "profile-play-dp-option"))
            .selected_text(double_option_label(profile.play.double_option))
            .show_ui(ui, |ui| {
                for (value, label) in [
                    (DoubleOptionConfig::Off, "OFF"),
                    (DoubleOptionConfig::Flip, "FLIP"),
                    (DoubleOptionConfig::Battle, "BATTLE"),
                    (DoubleOptionConfig::BattleAutoScratch, "BATTLE AS"),
                ] {
                    ui.selectable_value(&mut profile.play.double_option, value, label);
                }
            })
            .response
            .info_entry(tr!(text, "profile-play-dp-option"), SettingsEntryId::DoubleOption);
        ui.separator();
        egui::ComboBox::new("profile_target", tr!(text, "profile-play-target"))
            .selected_text(target_label(profile.play.target))
            .show_ui(ui, |ui| {
                for (value, label) in [
                    (TargetOptionConfig::None, "NONE"),
                    (TargetOptionConfig::RankA, "RANK_A"),
                    (TargetOptionConfig::RankAaMinus, "RANK_AA-"),
                    (TargetOptionConfig::RankAa, "RANK_AA"),
                    (TargetOptionConfig::RankAaaMinus, "RANK_AAA-"),
                    (TargetOptionConfig::RankAaa, "RANK_AAA"),
                    (TargetOptionConfig::RankMaxMinus, "RANK_MAX-"),
                    (TargetOptionConfig::Max, "MAX"),
                    (TargetOptionConfig::RankNext, "RANK_NEXT"),
                    (TargetOptionConfig::IrTop, "IR_TOP"),
                    (TargetOptionConfig::IrNext, "IR_NEXT"),
                    (TargetOptionConfig::RivalTop, "RIVAL TOP"),
                    (TargetOptionConfig::RivalNext, "RIVAL NEXT"),
                ] {
                    ui.selectable_value(&mut profile.play.target, value, label);
                }
            })
            .response
            .info_entry(tr!(text, "profile-play-target"), SettingsEntryId::Target);
        for (id, label_key, entry, get, set) in [
            (
                "profile_ghost2",
                "profile-play-ghost2",
                SettingsEntryId::Ghost2Target,
                profile.play.ghost2_target,
                0,
            ),
            (
                "profile_ghost3",
                "profile-play-ghost3",
                SettingsEntryId::Ghost3Target,
                profile.play.ghost3_target,
                1,
            ),
        ] {
            let mut value = get;
            egui::ComboBox::new(id, text.text(label_key))
                .selected_text(ghost_target_label(value))
                .show_ui(ui, |ui| {
                    for candidate in ghost_target_candidates() {
                        ui.selectable_value(&mut value, candidate, ghost_target_label(candidate));
                    }
                })
                .response
                .info_entry(text.text(label_key), entry);
            if set == 0 {
                profile.play.ghost2_target = value;
            } else {
                profile.play.ghost3_target = value;
            }
        }
        ui.separator();
        // 使っているアシストがあるときは、最初から開いておく。
        egui::CollapsingHeader::new(tr!(text, "settings-heading-assist"))
            .id_salt("settings_assist")
            .default_open(assist_in_use(profile))
            .show(ui, |ui| build_assist_rows(ui, profile, text));
    });
}

fn assist_in_use(profile: &ProfileConfig) -> bool {
    let assist = &profile.play.assist;
    profile.play.hide_auto_scratch_notes
        || assist.auto_scratch
        || assist.expand_judge
        || assist.judge_area
        || assist.mark_note
        || assist.bpm_guide
        || assist.scroll_mode != AssistScrollMode::Off
        || assist.long_note_mode != AssistLongNoteMode::Off
        || assist.mine_mode != AssistMineMode::Off
        || assist.extra_note_depth > 0
        || assist.extra_note_scratch
}

fn build_assist_rows(ui: &mut egui::Ui, profile: &mut ProfileConfig, text: Localizer) {
    ui.horizontal_wrapped(|ui| {
        let mut auto_scratch = profile.play.assist.auto_scratch;
        if ui
            .checkbox(&mut auto_scratch, "AUTO SCRATCH")
            .info_entry("AUTO SCRATCH", SettingsEntryId::AssistAutoScratch)
            .changed()
        {
            profile.play.set_auto_scratch(auto_scratch);
        }
        setting_help(ui, text, "AUTO SCRATCH", "settings-entry-description-assist-auto-scratch");
    });
    ui.horizontal_wrapped(|ui| {
        let label = tr!(text, "profile-play-hide-auto-scratch-notes");
        ui.checkbox(&mut profile.play.hide_auto_scratch_notes, &label)
            .info_entry(&label, SettingsEntryId::HideAutoScratchNotes);
        setting_help(ui, text, &label, "settings-entry-description-hide-auto-scratch-notes");
    });
    let assist = &mut profile.play.assist;
    ui.checkbox(&mut assist.expand_judge, "EXPAND JUDGE")
        .info_entry("EXPAND JUDGE", SettingsEntryId::AssistExpandJudge);
    ui.checkbox(&mut assist.judge_area, "JUDGE AREA")
        .info_entry("JUDGE AREA", SettingsEntryId::AssistJudgeArea);
    ui.checkbox(&mut assist.mark_note, "MARK NOTE")
        .info_entry("MARK NOTE", SettingsEntryId::AssistMarkNote);
    ui.checkbox(&mut assist.bpm_guide, "BPM GUIDE")
        .info_entry("BPM GUIDE", SettingsEntryId::AssistBpmGuide);

    egui::ComboBox::from_label("SCROLL")
        .selected_text(match assist.scroll_mode {
            AssistScrollMode::Off => "OFF",
            AssistScrollMode::Remove => "REMOVE",
            AssistScrollMode::Add => "ADD",
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut assist.scroll_mode, AssistScrollMode::Off, "OFF");
            ui.selectable_value(
                &mut assist.scroll_mode,
                AssistScrollMode::Remove,
                "REMOVE (CONSTANT)",
            );
            ui.selectable_value(&mut assist.scroll_mode, AssistScrollMode::Add, "ADD");
        })
        .response
        .info_entry("SCROLL", SettingsEntryId::AssistScrollMode);
    if assist.scroll_mode == AssistScrollMode::Add {
        ui.add(egui::Slider::new(&mut assist.scroll_section, 1..=64).text("SCROLL SECTION"))
            .info_entry("SCROLL SECTION", SettingsEntryId::AssistScrollSection);
        ui.add(egui::Slider::new(&mut assist.scroll_rate, 0.0..=1.0).text("SCROLL RATE"))
            .info_entry("SCROLL RATE", SettingsEntryId::AssistScrollRate);
    }

    egui::ComboBox::from_label("LONGNOTE")
        .selected_text(match assist.long_note_mode {
            AssistLongNoteMode::Off => "OFF",
            AssistLongNoteMode::Remove => "REMOVE",
            AssistLongNoteMode::AddLn => "ADD LN",
            AssistLongNoteMode::AddCn => "ADD CN",
            AssistLongNoteMode::AddHcn => "ADD HCN",
            AssistLongNoteMode::AddAll => "ADD ALL",
        })
        .show_ui(ui, |ui| {
            for (value, label) in [
                (AssistLongNoteMode::Off, "OFF"),
                (AssistLongNoteMode::Remove, "REMOVE (LEGACY NOTE)"),
                (AssistLongNoteMode::AddLn, "ADD LN"),
                (AssistLongNoteMode::AddCn, "ADD CN"),
                (AssistLongNoteMode::AddHcn, "ADD HCN"),
                (AssistLongNoteMode::AddAll, "ADD ALL"),
            ] {
                ui.selectable_value(&mut assist.long_note_mode, value, label);
            }
        })
        .response
        .info_entry("LONGNOTE", SettingsEntryId::AssistLongNoteMode);
    if assist.long_note_mode != AssistLongNoteMode::Off {
        ui.add(egui::Slider::new(&mut assist.long_note_rate, 0.0..=1.0).text("LONGNOTE RATE"))
            .info_entry("LONGNOTE RATE", SettingsEntryId::AssistLongNoteRate);
    }

    egui::ComboBox::from_label("MINE")
        .selected_text(match assist.mine_mode {
            AssistMineMode::Off => "OFF",
            AssistMineMode::Remove => "REMOVE",
            AssistMineMode::AddRandom => "ADD RANDOM",
            AssistMineMode::AddNear => "ADD NEAR",
            AssistMineMode::AddBlank => "ADD BLANK",
        })
        .show_ui(ui, |ui| {
            for (value, label) in [
                (AssistMineMode::Off, "OFF"),
                (AssistMineMode::Remove, "REMOVE (NO MINE)"),
                (AssistMineMode::AddRandom, "ADD RANDOM"),
                (AssistMineMode::AddNear, "ADD NEAR"),
                (AssistMineMode::AddBlank, "ADD BLANK"),
            ] {
                ui.selectable_value(&mut assist.mine_mode, value, label);
            }
        })
        .response
        .info_entry("MINE", SettingsEntryId::AssistMineMode);

    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::Slider::new(&mut assist.extra_note_depth, 0..=EXTRA_NOTE_MAX_DEPTH)
                .text("EXTRA NOTE DEPTH"),
        )
        .info_entry("EXTRA NOTE DEPTH", SettingsEntryId::AssistExtraNoteDepth);
        setting_help(
            ui,
            text,
            "EXTRA NOTE DEPTH",
            "settings-entry-description-assist-extra-note-depth",
        );
    });
    ui.checkbox(&mut assist.extra_note_scratch, "EXTRA NOTE SCRATCH")
        .info_entry("EXTRA NOTE SCRATCH", SettingsEntryId::AssistExtraNoteScratch);
    ui.add(
        egui::Slider::new(&mut assist.extra_note_type, 0..=2)
            .text("EXTRA NOTE TYPE (beatoraja reserved)"),
    )
    .info_entry("EXTRA NOTE TYPE (beatoraja reserved)", SettingsEntryId::AssistExtraNoteType);

    if assist.expand_judge {
        ui.separator();
        ui.label("JUDGE WINDOW RATE (%)");
        for (value, label, entry) in [
            (&mut assist.key_pgreat_rate, "KEY PGREAT", SettingsEntryId::AssistKeyPgreatRate),
            (&mut assist.key_great_rate, "KEY GREAT", SettingsEntryId::AssistKeyGreatRate),
            (&mut assist.key_good_rate, "KEY GOOD", SettingsEntryId::AssistKeyGoodRate),
            (
                &mut assist.scratch_pgreat_rate,
                "SCRATCH PGREAT",
                SettingsEntryId::AssistScratchPgreatRate,
            ),
            (
                &mut assist.scratch_great_rate,
                "SCRATCH GREAT",
                SettingsEntryId::AssistScratchGreatRate,
            ),
            (&mut assist.scratch_good_rate, "SCRATCH GOOD", SettingsEntryId::AssistScratchGoodRate),
            (
                &mut assist.long_note_margin_rate,
                "LN MARGIN",
                SettingsEntryId::AssistLongNoteMarginRate,
            ),
        ] {
            ui.add(egui::Slider::new(value, 0..=400).text(label)).info_entry(label, entry);
        }
    }
}

pub(in crate::ui::profile_panel) fn build_profile_layout_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    let profile = &mut *section.profile;
    let unrestricted = section.unrestricted;
    let text = section.text;
    SettingsSection::for_heading(SettingsHeading::Layout, text).show(ui, |ui| {
        if !unrestricted {
            ui.disable();
        }
        egui::ComboBox::new("profile_ln_mode", tr!(text, "profile-play-ln-mode"))
            .selected_text(profile.play.ln_mode_policy.display_label())
            .show_ui(ui, |ui| {
                for value in LnPolicySetting::SELECTABLE {
                    ui.selectable_value(
                        &mut profile.play.ln_mode_policy,
                        value,
                        value.display_label(),
                    );
                }
            })
            .response
            .info_entry(tr!(text, "profile-play-ln-mode"), SettingsEntryId::LnModePolicy);
        let mut session_mode = profile.play.session_mode.unwrap_or(if profile.play.auto_play {
            SessionMode::Autoplay
        } else {
            SessionMode::Normal
        });
        ui.horizontal_wrapped(|ui| {
            let label = tr!(text, "profile-play-session-mode");
            egui::ComboBox::new("profile_session_mode", &label)
                .selected_text(session_mode.as_str())
                .show_ui(ui, |ui| {
                    for value in SessionMode::VALUES {
                        ui.selectable_value(&mut session_mode, value, value.as_str());
                    }
                })
                .response
                .info_entry(&label, SettingsEntryId::SessionMode);
            setting_help(ui, text, &label, "profile-play-session-mode-help");
        });
        profile.play.session_mode = Some(session_mode);
        profile.play.auto_play = session_mode.primary_autoplay();
        egui::ComboBox::new(
            "profile_s_random_correction",
            tr!(text, "profile-play-s-random-correction"),
        )
        .selected_text(profile.play.s_random_correction.label())
        .show_ui(ui, |ui| {
            for value in SRandomCorrectionConfig::VALUES {
                ui.selectable_value(&mut profile.play.s_random_correction, value, value.label());
            }
        })
        .response
        .info_entry(
            tr!(text, "profile-play-s-random-correction"),
            SettingsEntryId::SRandomCorrection,
        );
        ui.add(
            egui::Slider::new(
                &mut profile.play.h_random_threshold_bpm,
                0..=crate::config::profile_config::H_RANDOM_THRESHOLD_BPM_MAX,
            )
            .suffix(" BPM")
            .text(tr!(text, "profile-play-h-random-threshold")),
        )
        .info_entry(
            tr!(text, "profile-play-h-random-threshold"),
            SettingsEntryId::HRandomThresholdBpm,
        );
        let previous_conversion = profile.play.key_mode_conversion;
        egui::ComboBox::new(
            "profile_key_mode_conversion",
            tr!(text, "profile-play-key-mode-conversion"),
        )
        .selected_text(profile.play.key_mode_conversion.as_str())
        .show_ui(ui, |ui| {
            for value in KeyModeConversionConfig::VALUES {
                ui.selectable_value(&mut profile.play.key_mode_conversion, value, value.as_str());
            }
        })
        .response
        .info_entry(
            tr!(text, "profile-play-key-mode-conversion"),
            SettingsEntryId::KeyModeConversion,
        );
        ui.label(tr!(text, "profile-play-key-mode-conversion-help"));
        if profile.play.key_mode_conversion != previous_conversion
            && profile.play.key_mode_conversion != KeyModeConversionConfig::Off
        {
            profile.play.double_option = DoubleOptionConfig::Off;
        }
        if profile.play.key_mode_conversion == KeyModeConversionConfig::SevenToNine {
            egui::ComboBox::new(
                "profile_seven_to_nine_pattern",
                tr!(text, "profile-play-seven-to-nine-pattern"),
            )
            .selected_text(profile.play.seven_to_nine_pattern.label())
            .show_ui(ui, |ui| {
                for value in SevenToNinePattern::VALUES {
                    ui.selectable_value(
                        &mut profile.play.seven_to_nine_pattern,
                        value,
                        value.label(),
                    );
                }
            })
            .response
            .info_entry(
                tr!(text, "profile-play-seven-to-nine-pattern"),
                SettingsEntryId::SevenToNinePattern,
            );
            egui::ComboBox::new(
                "profile_seven_to_nine_type",
                tr!(text, "profile-play-seven-to-nine-type"),
            )
            .selected_text(profile.play.seven_to_nine_type.label())
            .show_ui(ui, |ui| {
                for value in SevenToNineType::VALUES {
                    ui.selectable_value(&mut profile.play.seven_to_nine_type, value, value.label());
                }
            })
            .response
            .info_entry(
                tr!(text, "profile-play-seven-to-nine-type"),
                SettingsEntryId::SevenToNineType,
            );
            egui::ComboBox::new("profile_seven_to_nine_rule_mode", "7K TO 9K RULE")
                .selected_text(profile.play.seven_to_nine_rule_mode.as_str())
                .show_ui(ui, |ui| {
                    for value in SevenToNineRuleMode::VALUES {
                        ui.selectable_value(
                            &mut profile.play.seven_to_nine_rule_mode,
                            value,
                            value.as_str(),
                        );
                    }
                })
                .response
                .info_entry("7K TO 9K RULE", SettingsEntryId::SevenToNineRuleMode);
            ui.label(match profile.play.seven_to_nine_rule_mode {
                SevenToNineRuleMode::Keys7 => {
                    "7K judging/gauge; score, lamp, replay and IR can be saved"
                }
                SevenToNineRuleMode::Keys9 => {
                    "9K judging/gauge; score, lamp, replay and IR are not saved"
                }
            });
        }
    });
}

pub(in crate::ui::profile_panel) fn build_profile_in_play_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    let profile = &mut *section.profile;
    let unrestricted = section.unrestricted;
    let text = section.text;
    SettingsSection::for_heading(SettingsHeading::InPlay, text).show(ui, |ui| {
        ui.add_enabled_ui(unrestricted, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::Slider::new(
                        &mut profile.play.freq_semitones,
                        FREQ_SEMITONES_MIN..=FREQ_SEMITONES_MAX,
                    )
                    .text("FREQ")
                    .custom_formatter(|value, _| format_freq(value as i8))
                    .custom_parser(|text| {
                        text.split_whitespace().next()?.parse::<i8>().ok().map(f64::from)
                    }),
                )
                .info_entry("FREQ", SettingsEntryId::Freq);
                setting_help(ui, text, "FREQ", "settings-entry-description-freq");
            });
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_label("FREQ AUDIO")
                    .selected_text(profile.play.freq_audio_mode.label())
                    .show_ui(ui, |ui| {
                        for mode in bmz_core::freq::FreqAudioMode::ALL {
                            ui.selectable_value(
                                &mut profile.play.freq_audio_mode,
                                mode,
                                mode.label(),
                            );
                        }
                    })
                    .response
                    .info_entry("FREQ AUDIO", SettingsEntryId::FreqAudio);
                setting_help(ui, text, "FREQ AUDIO", "settings-entry-description-freq-audio");
            });
            ui.checkbox(&mut profile.play.note_retention, tr!(text, "profile-play-note-retention"))
                .info_entry(
                    tr!(text, "profile-play-note-retention"),
                    SettingsEntryId::NoteRetention,
                );
            ui.checkbox(
                &mut profile.play.ready_first_notes,
                tr!(text, "profile-play-ready-first-notes"),
            )
            .info_entry(
                tr!(text, "profile-play-ready-first-notes"),
                SettingsEntryId::ReadyFirstNotes,
            );
            ui.checkbox(&mut profile.play.one_bass_input, tr!(text, "profile-play-one-bass-input"))
                .info_entry(tr!(text, "profile-play-one-bass-input"), SettingsEntryId::OneBassInput)
                .on_hover_text(tr!(text, "profile-play-one-bass-input-help"));
            ui.checkbox(&mut profile.play.show_ln_tail_cap, tr!(text, "profile-play-ln-tail-cap"))
                .info_entry(tr!(text, "profile-play-ln-tail-cap"), SettingsEntryId::ShowLnTailCap);
            ui.checkbox(&mut profile.play.guide_se, tr!(text, "profile-play-guide-se"))
                .info_entry(tr!(text, "profile-play-guide-se"), SettingsEntryId::GuideSe);
            ui.horizontal_wrapped(|ui| {
                let label = tr!(text, "profile-play-wait-all-notes-result");
                ui.checkbox(&mut profile.play.wait_all_notes_result, &label)
                    .info_entry(&label, SettingsEntryId::WaitAllNotesResult);
                setting_help(ui, text, &label, "settings-entry-description-wait-all-notes-result");
            });
            ui.horizontal_wrapped(|ui| {
                let label = tr!(text, "profile-play-play-keysound-on-miss");
                ui.checkbox(&mut profile.play.play_keysound_on_miss, &label)
                    .info_entry(&label, SettingsEntryId::PlayKeysoundOnMiss);
                setting_help(ui, text, &label, "settings-entry-description-play-keysound-on-miss");
            });
            ui.horizontal_wrapped(|ui| {
                let label = tr!(text, "profile-play-end-play-at-last-note");
                ui.checkbox(&mut profile.play.end_play_at_last_note, &label)
                    .info_entry(&label, SettingsEntryId::EndPlayAtLastNote);
                setting_help(ui, text, &label, "settings-entry-description-end-play-at-last-note");
            });
            ui.add(
                egui::Slider::new(
                    &mut profile.play.play_exit_hold_ms,
                    PLAY_EXIT_HOLD_MIN_MS..=PLAY_EXIT_HOLD_MAX_MS,
                )
                .step_by(1.0)
                .text(tr!(text, "profile-play-exit-hold-duration")),
            )
            .info_entry(
                tr!(text, "profile-play-exit-hold-duration"),
                SettingsEntryId::PlayExitHoldMs,
            );
            ui.checkbox(
                &mut profile.play.playback_seek_controls,
                tr!(text, "profile-playback-seek-controls"),
            )
            .info_entry(
                tr!(text, "profile-playback-seek-controls"),
                SettingsEntryId::PlaybackSeekControls,
            );
            ui.small(tr!(text, "profile-playback-seek-controls-help"));
            ui.checkbox(
                &mut profile.play.pre_start_e3_quick_retry,
                tr!(text, "profile-pre-start-e3-quick-retry"),
            )
            .info_entry(
                tr!(text, "profile-pre-start-e3-quick-retry"),
                SettingsEntryId::PreStartE3QuickRetry,
            );
            ui.small(tr!(text, "profile-pre-start-e3-quick-retry-help"));
        });
        // 隠しノーツの表示は、プレイ中も変えられる。
        ui.horizontal_wrapped(|ui| {
            let label = tr!(text, "profile-display-show-hidden-notes");
            ui.checkbox(&mut profile.play.show_hidden_notes, &label)
                .info_entry(&label, SettingsEntryId::ShowHiddenNotes);
            setting_help(ui, text, &label, "settings-entry-description-show-hidden-notes");
        });
        ui.horizontal_wrapped(|ui| {
            let label = tr!(text, "profile-display-show-replay-inputs");
            ui.checkbox(&mut profile.play.show_replay_inputs, &label)
                .info_entry(&label, SettingsEntryId::ShowReplayInputs);
            setting_help(ui, text, &label, "settings-entry-description-show-replay-inputs");
        });
    });
}

pub(in crate::ui::profile_panel) fn build_profile_bga_body(
    ui: &mut egui::Ui,
    profile: &mut ProfileConfig,
    unrestricted: bool,
    text: Localizer,
) {
    SettingsSection::for_heading(SettingsHeading::Bga, text).show(ui, |ui| {
        if !unrestricted {
            ui.disable();
        }
        egui::ComboBox::from_label("BGA")
            .selected_text(bga_mode_label(profile.play.bga))
            .show_ui(ui, |ui| {
                for (value, label) in [
                    (BgaModeConfig::On, "ON"),
                    (BgaModeConfig::Auto, "AUTO"),
                    (BgaModeConfig::Off, "OFF"),
                ] {
                    ui.selectable_value(&mut profile.play.bga, value, label);
                }
            })
            .response
            .info_entry("BGA", SettingsEntryId::BgaMode);
        egui::ComboBox::new("profile_bga_expand", tr!(text, "profile-play-bga-display"))
            .selected_text(bga_expand_label(profile.play.bga_expand))
            .show_ui(ui, |ui| {
                for (value, label) in [
                    (BgaExpandConfig::KeepAspect, "KEEP ASPECT"),
                    (BgaExpandConfig::Full, "FULL"),
                    (BgaExpandConfig::Off, "OFF"),
                ] {
                    ui.selectable_value(&mut profile.play.bga_expand, value, label);
                }
            })
            .response
            .info_entry(tr!(text, "profile-play-bga-display"), SettingsEntryId::BgaExpand);
        ui.checkbox(
            &mut profile.play.bga_crop_black_bars,
            tr!(text, "profile-play-bga-crop-black-bars"),
        )
        .info_entry(
            tr!(text, "profile-play-bga-crop-black-bars"),
            SettingsEntryId::BgaCropBlackBars,
        );
        ui.add(
            egui::Slider::new(&mut profile.play.misslayer_duration_ms, 0..=5000)
                .text(tr!(text, "profile-play-miss-layer-duration")),
        )
        .info_entry(
            tr!(text, "profile-play-miss-layer-duration"),
            SettingsEntryId::MisslayerDurationMs,
        );
        ui.checkbox(
            &mut profile.play.hide_misslayer_on_good,
            tr!(text, "profile-play-hide-misslayer-on-good"),
        )
        .info_entry(
            tr!(text, "profile-play-hide-misslayer-on-good"),
            SettingsEntryId::HideMisslayerOnGood,
        );
    });
}

#[test]
fn primary_checkbox_masks_but_never_changes_the_manual_choice() {
    let ctx = egui::Context::default();
    let mut play = ProfileConfig::new_default("test", "Test", 1).play;
    let click_dx = |play: &mut PlayDefaultsConfig| {
        let mut frame = |events| {
            ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                scoring_rules(ui, play, Localizer::new(AppLocale::En));
            })
        };
        frame(vec![]);
        // The active primary is checked and disabled.
        let pos = frame(vec![])
            .shapes
            .iter()
            .rev()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(label) if label.galley.job.text == "ナントカマニア" => {
                    Some(label.galley.rect.translate(label.pos.to_vec2()).center())
                }
                _ => None,
            })
            .expect("ナントカマニア checkbox");
        for pressed in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
    };
    play.rule_mode = RuleMode::NantokaMania;
    click_dx(&mut play);
    assert!(play.additional_rules.is_empty());
    play.rule_mode = RuleMode::Beatoraja;
    click_dx(&mut play);
    assert_eq!(play.additional_rules, [AdditionalRule::Builtin(RuleMode::NantokaMania)]);
    play.rule_mode = RuleMode::NantokaMania;
    click_dx(&mut play);
    assert_eq!(play.additional_rules, [AdditionalRule::Builtin(RuleMode::NantokaMania)]);
    play.rule_mode = RuleMode::Beatoraja;
    click_dx(&mut play);
    assert!(play.additional_rules.is_empty());
}

#[test]
fn scoring_rules_offer_all_four_rules_for_every_primary() {
    let ctx = egui::Context::default();
    let text = Localizer::new(AppLocale::En);
    let mut play = ProfileConfig::new_default("test", "Test", 1).play;
    play.additional_rules.push(RuleMode::NantokaMania.into());
    for primary in RuleMode::SELECTABLE {
        play.rule_mode = primary;
        let output = ctx.run_ui(Default::default(), |ui| scoring_rules(ui, &mut play, text));
        let visible = |label: &str| {
            output.shapes.iter().any(
                |shape| matches!(&shape.shape, egui::Shape::Text(t) if t.galley.job.text == label),
            )
        };
        // This group contains only comparisons, the primary selector is above it.
        assert!(visible(&text.text("profile-play-score-rules")));
        for rule in RuleMode::SELECTABLE {
            assert!(visible(rule.display_name()));
        }
        assert_eq!(play.additional_rules, [AdditionalRule::Builtin(RuleMode::NantokaMania)]);
    }
}
