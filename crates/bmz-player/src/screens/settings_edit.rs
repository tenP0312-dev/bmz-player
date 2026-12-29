use crate::config::app_config::{
    AppConfig, AudioConfig, GlobalInputConfig, MidiInputConfig, MusicSelectConfig, VideoConfig,
};
use crate::config::app_settings_registry::{
    AppSettingsChoices, AppSettingsEntryId, AppSettingsSection, adjust_app_settings_value,
};
use crate::config::profile_config::ProfileConfig;
use crate::config::settings_registry::{
    SettingsEntryId, adjust_settings_value, format_settings_value,
};

/// Captures only the setting being edited, including its dependent fields.
#[derive(Debug, Clone)]
pub struct SettingsEditSession {
    baseline: crate::config::settings_registry::SettingsSnapshot,
}

#[derive(Debug, Clone)]
enum AppSettingsBaseline {
    Audio(AudioConfig),
    Video(VideoConfig),
    Input(GlobalInputConfig),
    /// MIDI だけを戻す（同じ入力セクションのキーボード等の状態は残す）。
    Midi(MidiInputConfig),
    Select(MusicSelectConfig),
}

/// `data/config.toml` の設定を一項目ずつ編集するセッション。
/// 取消では、編集した項目のセクションだけを戻す。
#[derive(Debug, Clone)]
pub struct AppSettingsEditSession {
    pub entry_id: AppSettingsEntryId,
    baseline: AppSettingsBaseline,
    choices: AppSettingsChoices,
}

impl AppSettingsEditSession {
    pub fn capture(
        config: &AppConfig,
        entry_id: AppSettingsEntryId,
        choices: AppSettingsChoices,
    ) -> Self {
        let baseline = match entry_id.section() {
            AppSettingsSection::Input if entry_id.is_midi() => {
                AppSettingsBaseline::Midi(config.input.midi.clone())
            }
            AppSettingsSection::Audio => AppSettingsBaseline::Audio(config.audio.clone()),
            AppSettingsSection::Video => AppSettingsBaseline::Video(config.video.clone()),
            AppSettingsSection::Input => AppSettingsBaseline::Input(config.input.clone()),
            AppSettingsSection::Select => AppSettingsBaseline::Select(config.select.clone()),
        };
        Self { entry_id, baseline, choices }
    }

    pub fn restore(&self, config: &mut AppConfig) {
        match &self.baseline {
            AppSettingsBaseline::Audio(value) => config.audio = value.clone(),
            AppSettingsBaseline::Video(value) => config.video = value.clone(),
            AppSettingsBaseline::Input(value) => config.input = value.clone(),
            AppSettingsBaseline::Midi(value) => config.input.midi.clone_from(value),
            AppSettingsBaseline::Select(value) => config.select = value.clone(),
        }
    }

    /// The input settings before this edit, to apply only a changed backend or device.
    pub fn input_baseline(&self) -> Option<&GlobalInputConfig> {
        match &self.baseline {
            AppSettingsBaseline::Input(value) => Some(value),
            _ => None,
        }
    }

    /// The select settings before this edit.
    pub fn select_baseline(&self) -> Option<&MusicSelectConfig> {
        match &self.baseline {
            AppSettingsBaseline::Select(value) => Some(value),
            _ => None,
        }
    }

    pub fn adjust(&self, config: &mut AppConfig, direction: i32) -> bool {
        adjust_app_settings_value(config, self.entry_id, &self.choices, direction)
    }
}

/// 選曲設定で現在編集中の保存先を表す。
#[derive(Debug, Clone)]
pub enum SelectSettingsEditSession {
    Profile(SettingsEditSession),
    App(AppSettingsEditSession),
    Choice(ChoiceEditSession),
}

/// A row whose values are listed when the folder is built (controllers, ...).
/// Editing only moves the draft; nothing is written until the edit is confirmed,
/// so cancelling needs no restore.
#[derive(Debug, Clone)]
pub struct ChoiceEditSession {
    /// Index of the edited row in the select list, to show the draft value.
    pub item_index: usize,
    pub row: crate::screens::settings_model::SettingsChoiceRow,
    original: usize,
}

impl ChoiceEditSession {
    pub fn begin(
        item_index: usize,
        row: crate::screens::settings_model::SettingsChoiceRow,
    ) -> Self {
        let original = row.current;
        Self { item_index, row, original }
    }

    pub fn adjust(&mut self, direction: i32) -> bool {
        self.row.step(direction)
    }

    /// The confirmed choice, or `None` when the value did not change.
    pub fn changed_choice(&self) -> Option<&crate::screens::settings_model::SettingsChoice> {
        (self.row.current != self.original).then(|| self.row.choices.get(self.row.current))?
    }

    pub fn original(&self) -> usize {
        self.original
    }
}

impl SettingsEditSession {
    pub fn capture(profile: &ProfileConfig, entry_id: SettingsEntryId) -> Self {
        Self { baseline: entry_id.capture(profile) }
    }

    pub fn entry_id(&self) -> SettingsEntryId {
        self.baseline.entry_id()
    }

    pub fn restore(&self, profile: &mut ProfileConfig) {
        self.baseline.restore(profile);
    }

    pub fn preview_value(&self, profile: &ProfileConfig) -> String {
        format_settings_value(profile, self.entry_id())
    }
}

pub fn adjust_settings_draft(
    profile: &mut ProfileConfig,
    session: &SettingsEditSession,
    delta: i32,
) -> bool {
    adjust_settings_value(profile, session.entry_id(), delta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::app_config::AppConfig;
    use crate::config::profile_config::{
        DifficultyTableLevelDisplay, DoubleOptionConfig, GaugeTypeConfig, KeyModeConversionConfig,
        ProfileConfig, ReplaySlotRule,
    };
    use crate::select_options::SessionMode;

    #[test]
    fn editing_the_primary_rule_preserves_every_checkbox_combination() {
        use bmz_gameplay::rule::RuleMode;
        let mut profile = ProfileConfig::new_default("test", "Test", 1);
        for mask in 0..(1 << RuleMode::ALL.len()) {
            let checked: Vec<crate::config::profile_config::AdditionalRule> = RuleMode::ALL
                .into_iter()
                .enumerate()
                .filter_map(|(i, rule)| (mask & (1 << i) != 0).then_some(rule.into()))
                .collect();
            profile.play.additional_rules.clone_from(&checked);
            let session = SettingsEditSession::capture(&profile, SettingsEntryId::RuleMode);
            for next in [RuleMode::Lr2Oraja, RuleMode::NantokaMania, RuleMode::Lr2] {
                assert!(adjust_settings_draft(&mut profile, &session, 1));
                assert_eq!(profile.play.rule_mode, next);
                assert_eq!(profile.play.additional_rules, checked);
            }
            session.restore(&mut profile);
            assert_eq!(profile.play.rule_mode, RuleMode::Beatoraja);
            assert_eq!(profile.play.additional_rules, checked);
        }
    }

    #[test]
    fn every_setting_cancel_restores_its_values_and_preserves_unrelated_edits() {
        let mut default = ProfileConfig::new_default("default", "Default", 0);
        // Direction editing materializes this optional section even when the
        // effective default is restored. Compare explicit sections on both sides.
        default
            .input
            .play
            .entry(bmz_core::lane::KeyMode::K8.play_map_key().to_string())
            .or_default();
        let mut adjusted = default.clone();
        for &entry in SettingsEntryId::ALL {
            adjust_settings_value(&mut adjusted, entry, 1);
        }
        for original in [default, adjusted] {
            for &entry in SettingsEntryId::ALL {
                for delta in [-10_000, -1, 0, 1, 10_000] {
                    let mut profile = original.clone();
                    let session = SettingsEditSession::capture(&profile, entry);
                    assert_eq!(session.entry_id(), entry);
                    let display = session.preview_value(&profile);
                    adjust_settings_draft(&mut profile, &session, delta);
                    profile.display_name = "Changed independently".to_string();
                    session.restore(&mut profile);
                    let mut expected = original.clone();
                    expected.display_name.clone_from(&profile.display_name);
                    assert_eq!(
                        serde_json::to_value(&profile).unwrap(),
                        serde_json::to_value(&expected).unwrap(),
                        "cancel {entry:?}, delta={delta}",
                    );
                    assert_eq!(session.preview_value(&profile), display, "{entry:?}");
                }
            }
        }
    }

    #[test]
    fn edit_session_restore_reverts_volume() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        let session = SettingsEditSession::capture(&profile, SettingsEntryId::MasterVolume);
        profile.audio_mix.master_volume = 20;
        session.restore(&mut profile);
        assert_eq!(profile.audio_mix.master_volume, 50);

        let normalize_session =
            SettingsEditSession::capture(&profile, SettingsEntryId::NormalizeChartVolume);
        profile.audio_mix.normalize_chart_volume = false;
        normalize_session.restore(&mut profile);
        assert!(profile.audio_mix.normalize_chart_volume);

        let system_bgm_session =
            SettingsEditSession::capture(&profile, SettingsEntryId::NormalizeSystemBgmVolume);
        profile.audio_mix.normalize_system_bgm_volume = false;
        system_bgm_session.restore(&mut profile);
        assert!(profile.audio_mix.normalize_system_bgm_volume);
    }

    #[test]
    fn app_edit_session_restores_the_edited_config_section() {
        let mut config = AppConfig::default();
        let audio = AppSettingsEditSession::capture(
            &config,
            AppSettingsEntryId::AudioBufferSize,
            AppSettingsChoices::None,
        );
        config.audio.buffer_size = 64;
        audio.restore(&mut config);
        assert_eq!(config.audio.buffer_size, 256);

        let video = AppSettingsEditSession::capture(
            &config,
            AppSettingsEntryId::VideoTargetFps,
            AppSettingsChoices::None,
        );
        config.video.target_fps = 0;
        video.restore(&mut config);
        assert_eq!(config.video.target_fps, 240);
    }

    #[test]
    fn cancelling_midi_edit_restores_the_app_setting_and_keeps_keyboard_state() {
        let mut config = AppConfig::default();
        config.input.midi.channel = 15;
        let midi = AppSettingsEditSession::capture(
            &config,
            AppSettingsEntryId::MidiChannel,
            AppSettingsChoices::None,
        );
        assert!(midi.adjust(&mut config, 1));
        assert_eq!(config.input.midi.channel, 16);
        assert!(!midi.adjust(&mut config, 1));
        config.input.keyboard_enabled = false;
        midi.restore(&mut config);
        assert_eq!(config.input.midi.channel, 15);
        assert!(!config.input.keyboard_enabled);
    }

    #[test]
    fn edit_session_restore_reverts_gauge() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        let session = SettingsEditSession::capture(&profile, SettingsEntryId::Gauge);
        profile.play.gauge = GaugeTypeConfig::Hazard;
        session.restore(&mut profile);
        assert_eq!(profile.play.gauge, GaugeTypeConfig::Normal);
    }

    #[test]
    fn edit_session_restore_reverts_input_and_replay_settings() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        let table_level_session =
            SettingsEditSession::capture(&profile, SettingsEntryId::DifficultyTableLevelDisplay);
        profile.select.difficulty_table_level_display = DifficultyTableLevelDisplay::Chart;
        table_level_session.restore(&mut profile);
        assert_eq!(
            profile.select.difficulty_table_level_display,
            DifficultyTableLevelDisplay::Table
        );

        let analog_2p_session =
            SettingsEditSession::capture(&profile, SettingsEntryId::AnalogScratch2P);
        profile.input.gamepad2.analog_scratch = false;
        analog_2p_session.restore(&mut profile);
        assert!(profile.input.gamepad2.analog_scratch);

        let controller_bounce_session =
            SettingsEditSession::capture(&profile, SettingsEntryId::ControllerReleaseBounceMs);
        profile.input.controller_release_bounce_ms = 12;
        controller_bounce_session.restore(&mut profile);
        assert_eq!(profile.input.controller_release_bounce_ms, 0);

        let replay_session =
            SettingsEditSession::capture(&profile, SettingsEntryId::ReplaySlot2Rule);
        profile.replay.slot_rules[1] = ReplaySlotRule::ClearUpdate;
        replay_session.restore(&mut profile);
        assert_eq!(profile.replay.slot_rules[1], ReplaySlotRule::ScoreUpdate);
    }

    #[test]
    fn edit_session_restore_reverts_new_dependent_settings() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);

        let session_mode = SettingsEditSession::capture(&profile, SettingsEntryId::SessionMode);
        assert!(adjust_settings_draft(&mut profile, &session_mode, 1));
        assert!(adjust_settings_draft(&mut profile, &session_mode, 1));
        assert_eq!(profile.play.session_mode, Some(SessionMode::Autoplay));
        assert!(profile.play.auto_play);
        session_mode.restore(&mut profile);
        assert_eq!(profile.play.session_mode, Some(SessionMode::Normal));
        assert!(!profile.play.auto_play);

        profile.play.double_option = DoubleOptionConfig::Battle;
        let conversion = SettingsEditSession::capture(&profile, SettingsEntryId::KeyModeConversion);
        assert!(adjust_settings_draft(&mut profile, &conversion, 1));
        assert_eq!(profile.play.double_option, DoubleOptionConfig::Off);
        conversion.restore(&mut profile);
        assert_eq!(profile.play.key_mode_conversion, KeyModeConversionConfig::Off);
        assert_eq!(profile.play.double_option, DoubleOptionConfig::Battle);

        let assist = SettingsEditSession::capture(&profile, SettingsEntryId::AssistScrollRate);
        assert!(adjust_settings_draft(&mut profile, &assist, 5));
        assist.restore(&mut profile);
        assert!((profile.play.assist.scroll_rate - 0.5).abs() < f64::EPSILON);

        let note_retention = SettingsEditSession::capture(&profile, SettingsEntryId::NoteRetention);
        assert!(adjust_settings_draft(&mut profile, &note_retention, 1));
        assert!(profile.play.note_retention);
        note_retention.restore(&mut profile);
        assert!(!profile.play.note_retention);

        let duration =
            SettingsEditSession::capture(&profile, SettingsEntryId::NoteDisplayDurationMs);
        assert!(adjust_settings_draft(&mut profile, &duration, 10));
        assert_eq!(profile.lane.target_green_number, 306);
        duration.restore(&mut profile);
        assert_eq!(profile.lane.target_green_number, 300);

        let language = SettingsEditSession::capture(&profile, SettingsEntryId::Language);
        assert!(adjust_settings_draft(&mut profile, &language, 1));
        language.restore(&mut profile);
        assert_eq!(profile.ui.language, "ja");
    }

    #[test]
    fn mouse_cursor_mode_cycles_and_can_be_cancelled() {
        use crate::config::profile_config::MouseCursorMode;
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        let edit = SettingsEditSession::capture(&profile, SettingsEntryId::MouseCursorMode);
        for expected in [
            MouseCursorMode::HideDuringPlay,
            MouseCursorMode::AlwaysShow,
            MouseCursorMode::AutoHide,
        ] {
            assert!(adjust_settings_draft(&mut profile, &edit, 1));
            assert_eq!(profile.ui.mouse_cursor_mode, expected);
        }
        assert!(adjust_settings_draft(&mut profile, &edit, -1));
        assert_eq!(profile.ui.mouse_cursor_mode, MouseCursorMode::AlwaysShow);
        edit.restore(&mut profile);
        assert_eq!(profile.ui.mouse_cursor_mode, MouseCursorMode::AutoHide);
    }

    #[test]
    fn random_select_settings_toggle_independently_and_cancel() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        let entries = [
            SettingsEntryId::SelectRandomSelect,
            SettingsEntryId::SelectRandomNoPlay,
            SettingsEntryId::SelectRandomFailed,
            SettingsEntryId::SelectRandomNotEasy,
            SettingsEntryId::SelectRandomNotClear,
            SettingsEntryId::SelectRandomNotHard,
            SettingsEntryId::SelectRandomNotExHard,
            SettingsEntryId::SelectRandomNotFullCombo,
        ];
        for (index, entry) in entries.into_iter().enumerate() {
            assert!(SettingsEntryId::SELECT_ENTRIES.contains(&entry));
            let session = SettingsEditSession::capture(&profile, entry);
            assert!(!adjust_settings_draft(&mut profile, &session, 0));
            assert!(adjust_settings_draft(&mut profile, &session, 1));
            let mut expected = [false; 8];
            expected[index] = true;
            assert_eq!(profile.select.random_select_flags(), expected);
            session.restore(&mut profile);
            assert_eq!(profile.select.random_select_flags(), [false; 8]);
        }
    }

    #[test]
    fn choice_edit_reports_a_change_only_when_the_value_moved() {
        use crate::screens::settings_model::{
            SettingsChoice, SettingsChoiceRow, SettingsChoiceTarget,
        };
        let row = SettingsChoiceRow {
            target: SettingsChoiceTarget::GamepadSlot(0),
            label: "1P".into(),
            description: String::new(),
            choices: vec![SettingsChoice::new("", "AUTO"), SettingsChoice::new("pad", "Pad")],
            current: 1,
        };
        let mut session = ChoiceEditSession::begin(3, row);
        assert_eq!(session.item_index, 3);
        assert!(session.changed_choice().is_none());
        assert!(session.adjust(1));
        assert_eq!(session.changed_choice().map(|choice| choice.key.as_str()), Some(""));
        assert!(session.adjust(-1));
        assert!(session.changed_choice().is_none());
        assert_eq!(session.original(), 1);
    }

    #[test]
    fn accept_unfocused_input_toggles_and_restores_with_the_input_section() {
        let mut config = AppConfig::default();
        config.input.accept_unfocused_input = false;
        let session = AppSettingsEditSession::capture(
            &config,
            AppSettingsEntryId::InputAcceptUnfocused,
            AppSettingsChoices::None,
        );
        assert!(!config.input.accept_unfocused_input);
        assert!(session.adjust(&mut config, 1));
        assert!(config.input.accept_unfocused_input);
        session.restore(&mut config);
        assert!(!config.input.accept_unfocused_input);
        assert!(session.input_baseline().is_some());
    }

    #[test]
    fn app_edit_session_restores_only_its_own_section() {
        let mut config = AppConfig::default();
        let input = AppSettingsEditSession::capture(
            &config,
            AppSettingsEntryId::InputKeyboardEnabled,
            AppSettingsChoices::None,
        );
        assert!(input.adjust(&mut config, 1));
        config.select.scroll_duration_low_ms = 77;
        input.restore(&mut config);
        assert!(config.input.keyboard_enabled);
        assert_eq!(config.select.scroll_duration_low_ms, 77, "other sections stay");
        assert!(input.input_baseline().is_some());
        assert!(input.select_baseline().is_none());

        let select = AppSettingsEditSession::capture(
            &config,
            AppSettingsEntryId::SelectScrollDurationLow,
            AppSettingsChoices::None,
        );
        assert!(select.adjust(&mut config, 1));
        select.restore(&mut config);
        assert_eq!(config.select.scroll_duration_low_ms, 77);
        assert!(select.select_baseline().is_some());
    }
}
