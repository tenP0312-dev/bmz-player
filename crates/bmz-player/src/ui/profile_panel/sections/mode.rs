//! 「プレイ」「ハイスピード・レーン」のページを、鍵盤モードを選んで編集する。
use super::*;
use bmz_core::key_mode::PlayKeyModes;

/// 鍵盤モードごとに保存する設定があるページか。
fn is_mode_page(page: SettingsPage) -> bool {
    matches!(page, SettingsPage::Play | SettingsPage::HispeedLane)
}

/// 選んでいる鍵盤モードの設定を `body` の間だけ有効にして、終わったら元へ戻す。
/// `tabs` が真のときは、先にモードの切り替えを出す。プレイ中は今のモードのまま。
pub(in crate::ui::profile_panel) fn with_edited_mode(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
    tabs: bool,
    body: impl FnOnce(&mut egui::Ui, &mut ProfileSectionContext<'_>),
) {
    if !section.unrestricted || !is_mode_page(SettingsNavigation::load(ui.ctx()).page) {
        return body(ui, section);
    }
    let source = section.profile.active_source_mode;
    let input = section.profile.active_play_mode;
    let mode = if tabs {
        let mode = PlayModeTab::show(ui, section.profile, section.text);
        ui.separator();
        mode
    } else {
        PlayModeTab::selected(ui.ctx()).unwrap_or(source.raw())
    };
    section.profile.activate_play_mode(PlayKeyModes::from_import(mode).input());
    ui.push_id(mode, |ui| body(ui, section));
    section.profile.activate_chart_modes(source, input);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bmz_core::key_mode::{InputKeyMode, SourceKeyMode};

    fn editor_frame(
        ctx: &egui::Context,
        p: &mut ProfileConfig,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let text = Localizer::new(AppLocale::En);
        PlayModeTab::observe(ctx, &p.id, Some(p.active_source_mode.raw()), None, false);
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(740., 2200.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                super::super::view::build_profile_settings_panel(
                    ui,
                    ProfileSettingsPanelContext {
                        app_paths: &AppPaths::from_dirs(
                            ".".into(),
                            ".".into(),
                            ".".into(),
                            ".".into(),
                        ),
                        profile: p,
                        app_config: &mut AppConfig::default(),
                        show_fps: &mut false,
                        ir_login: &mut Default::default(),
                        ir_manual: &mut IrManualUi::new(Default::default()),
                        profile_manager: &mut Default::default(),
                        key_config: &mut Default::default(),
                        profile_root: Path::new("."),
                        unrestricted: true,
                        text,
                    },
                );
            },
        )
    }

    fn label_center(output: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
        output.shapes.iter().rev().find_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.job.text == label => {
                Some(t.galley.rect.translate(t.pos.to_vec2()).center())
            }
            _ => None,
        })
    }

    fn click_label(ctx: &egui::Context, p: &mut ProfileConfig, label: &str) {
        editor_frame(ctx, p, vec![]);
        let output = editor_frame(ctx, p, vec![]);
        let pos = label_center(&output, label).unwrap_or_else(|| panic!("missing {label}"));
        for pressed in [true, false] {
            editor_frame(
                ctx,
                p,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    }

    #[test]
    fn judge_algorithm_clicks_and_notice_follow_the_selected_rules() {
        let text = Localizer::new(AppLocale::En);
        let reason = text.text("settings-entry-unavailable-judge-algorithm-lr2");
        let note = text.text("settings-entry-note-judge-algorithm-lr2");
        for (primary, comparison) in
            [(RuleMode::Lr2, RuleMode::Lr2Oraja), (RuleMode::Dx, RuleMode::Lr2)]
        {
            let ctx = egui::Context::default();
            let mut profile = ProfileConfig::new_default("test", "Test", 1);
            profile.normalize_play_mode_configs();
            profile.judge.judge_algorithm = JudgeAlgorithmConfig::Duration;
            profile.play.rule_mode = primary;
            let click = |p: &mut ProfileConfig, label: &str| click_label(&ctx, p, label);
            let frame = |p: &mut ProfileConfig| editor_frame(&ctx, p, vec![]);
            frame(&mut profile);
            let output = frame(&mut profile);
            assert_eq!(label_center(&output, &reason).is_some(), primary == RuleMode::Lr2);
            assert!(label_center(&output, &note).is_none());
            if primary == RuleMode::Lr2 {
                click(&mut profile, "DURATION");
                assert!(label_center(&frame(&mut profile), "LOWEST").is_none());
                assert_eq!(profile.judge.judge_algorithm, JudgeAlgorithmConfig::Duration);
            }

            click(&mut profile, comparison.display_name());
            let output = frame(&mut profile);
            assert!(label_center(&output, &reason).is_none());
            assert!(label_center(&output, &note).is_some());
            click(&mut profile, "DURATION");
            click(&mut profile, "LOWEST");
            assert_eq!(profile.judge.judge_algorithm, JudgeAlgorithmConfig::Lowest);

            click(&mut profile, comparison.display_name());
            let output = frame(&mut profile);
            assert_eq!(label_center(&output, &reason).is_some(), primary == RuleMode::Lr2);
            assert!(label_center(&output, &note).is_none());
            assert_eq!(profile.judge.judge_algorithm, JudgeAlgorithmConfig::Lowest);
        }
    }

    #[test]
    fn tabs_edit_an_independent_mode_and_copy_requires_confirmation() {
        let ctx = egui::Context::default();
        let text = Localizer::new(AppLocale::En);
        let mut profile = ProfileConfig::new_default("test", "Test", 1);
        profile.normalize_play_mode_configs();
        profile.activate_play_mode(InputKeyMode::K9);
        profile.play.rule_mode = RuleMode::Dx;
        profile.play.target = TargetOptionConfig::Max;
        profile.activate_play_mode(InputKeyMode::K7);
        let frame = |p: &mut ProfileConfig, events| editor_frame(&ctx, p, events);
        let click = |p: &mut ProfileConfig, label: &str| click_label(&ctx, p, label);
        let editing = || PlayModeTab::selected(&ctx).unwrap();
        frame(&mut profile, vec![]);
        assert_eq!(editing(), KeyMode::K7);
        click(&mut profile, "9K");
        assert_eq!(profile.active_source_mode, SourceKeyMode::K7);
        frame(&mut profile, vec![]);
        assert_eq!(editing(), KeyMode::K9);
        profile.activate_play_mode(InputKeyMode::K14);
        frame(&mut profile, vec![]);
        assert_eq!(editing(), KeyMode::K14);
        click(&mut profile, "9K");
        crate::ui::settings_navigation::open_menu_window(&ctx, &mut false);
        frame(&mut profile, vec![]);
        assert_eq!(editing(), KeyMode::K14);
        click(&mut profile, "9K");
        click(&mut profile, "LR2oraja");
        assert!(profile.play.additional_rules.is_empty());
        assert!(profile.additional_rules_for(SourceKeyMode::K9).iter().eq([RuleMode::Lr2Oraja]));
        click(&mut profile, &text.text("profile-judge-auto-adjust"));
        assert!(!profile.judge.visual_offset_auto_adjust);
        assert!(
            profile.play_mode_config(InputKeyMode::K9).judge.unwrap().visual_offset_auto_adjust
        );
        assert_eq!(profile.play.rule_mode, RuleMode::Beatoraja);
        click(&mut profile, &text.text("profile-mode-copy"));
        assert_eq!(profile.play.rule_mode, RuleMode::Beatoraja);
        assert!(PlayModeTab::copying(&ctx));
        click(&mut profile, &tr!(text, "profile-mode-confirm", "count" => "0"));
        assert!(PlayModeTab::copying(&ctx));
        click(&mut profile, &text.text("profile-play-rule"));
        click(&mut profile, &text.text("common-cancel"));
        assert!(!PlayModeTab::copying(&ctx));
        assert_eq!(profile.play.rule_mode, RuleMode::Beatoraja);
        click(&mut profile, &text.text("profile-mode-copy"));
        profile.activate_play_mode(InputKeyMode::K5);
        frame(&mut profile, vec![]);
        assert_eq!(editing(), KeyMode::K9);
        click(&mut profile, "14K");
        click(&mut profile, &text.text("profile-judge-title"));
        click(&mut profile, &text.text("profile-play-rule"));
        click(&mut profile, &tr!(text, "profile-mode-confirm", "count" => "6"));
        assert!(!PlayModeTab::copying(&ctx));
        frame(&mut profile, vec![]);
        assert_eq!(editing(), KeyMode::K5);
        assert_eq!(profile.play.rule_mode, RuleMode::Dx);
        assert!(profile.judge.visual_offset_auto_adjust);
        assert_eq!(profile.source_options_for(SourceKeyMode::K14).rule_mode, RuleMode::Beatoraja);
        assert!(
            !profile.play_mode_config(InputKeyMode::K14).judge.unwrap().visual_offset_auto_adjust
        );
        assert_ne!(profile.play.target, TargetOptionConfig::Max);
        assert_eq!(profile.source_options_for(SourceKeyMode::K48).rule_mode, RuleMode::Dx);
        assert_eq!(profile.source_options_for(SourceKeyMode::K9).target, TargetOptionConfig::Max);
    }
}
