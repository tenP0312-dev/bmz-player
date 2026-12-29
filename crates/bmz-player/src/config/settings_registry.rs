use super::play::{
    CONSTANT_FADE_MAX_MS, CONSTANT_FADE_MIN_MS, FREQ_SEMITONES_MAX, FREQ_SEMITONES_MIN,
    TARGET_GREEN_NUMBER_MAX, TARGET_GREEN_NUMBER_MIN, format_freq, quantize_hispeed,
};
use super::profile_config::{
    AdditionalRule, AssistLongNoteMode, AssistMineMode, AssistOptionConfig, AssistScrollMode,
    BgaExpandConfig, BgaModeConfig, BottomShiftableGaugeConfig, CLASSIC_HISPEED_STEP_MIN,
    CLASSIC_HISPEED_STEP_UNIT, ChartReplicationModeConfig, DifficultyDisplay,
    DifficultyTableLevelDisplay, DoubleOptionConfig, FLOATING_HISPEED_STEP_MIN,
    FLOATING_HISPEED_STEP_UNIT, FastSlowDisplayScope, GaugeAutoShiftConfig, GaugeTypeConfig,
    GhostTargetConfig, HISPEED_CHANGE_RATIO_MAX, HISPEED_CHANGE_RATIO_MIN,
    HISPEED_CHANGE_RATIO_UNIT, HISPEED_STEP_MAX, HISPEED_TRANSITION_MS_MAX,
    HispeedChangeTypeConfig, HispeedConfigPreset, HispeedDirectionConfig, HsFixConfig,
    JudgeAlgorithmConfig, KeyModeConversionConfig, LaneConfig, MOUSE_SCRATCH_DISTANCE_MAX,
    MOUSE_SCRATCH_DISTANCE_MIN, MOUSE_SCRATCH_STOP_MS_MAX, MOUSE_SCRATCH_STOP_MS_MIN,
    MouseCursorMode, MouseScratchMode, PLAY_EXIT_HOLD_MAX_MS, PLAY_EXIT_HOLD_MIN_MS, ProfileConfig,
    RELEASE_BOUNCE_MS_MAX, RandomOptionConfig, ReplaySlotRule, SRandomCorrectionConfig,
    SelectButtonAction, SelectInputModeConfig, SevenToNinePattern, SevenToNineRuleMode,
    SevenToNineType, SongPreviewMode, TargetOptionConfig, normalize_classic_hispeed_step,
    normalize_floating_hispeed_step, normalize_hispeed_change_ratio,
};
use bmz_core::{freq::FreqAudioMode, lane::KeyMode};
use bmz_gameplay::rule::RuleMode;

use crate::config::profile_config::{IrJudgeChoice, SelectJudgeChoice, can_record_hidden_rule};
use crate::i18n::Localizer;

use crate::i18n::AppLocale;
use crate::ln_policy::LnPolicySetting;
use crate::select_options::SessionMode;

/// 一部のルールで使う設定は補足を表示し、どのルールでも使わない間だけ操作を止める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAvailability {
    Available,
    AvailableWithNote { note_key: &'static str },
    Unavailable { reason_key: &'static str },
}

impl SettingsAvailability {
    pub const fn is_available(self) -> bool {
        !matches!(self, Self::Unavailable { .. })
    }

    pub const fn message_key(self) -> Option<&'static str> {
        match self {
            Self::Available => None,
            Self::AvailableWithNote { note_key } => Some(note_key),
            Self::Unavailable { reason_key } => Some(reason_key),
        }
    }
}

impl SettingsEntryId {
    pub const VOLUME_ENTRIES: &'static [Self] = &[
        Self::NormalizeChartVolume,
        Self::NormalizeSystemBgmVolume,
        Self::MasterVolume,
        Self::KeyVolume,
        Self::BgmVolume,
        Self::PreviewVolume,
        Self::SystemBgmVolume,
        Self::SystemSeVolume,
        Self::SongPreviewMode,
        Self::AutoKeysound,
        Self::AutoKeysoundFallback,
        Self::AutoKeysoundMine,
    ];

    pub const JUDGE_ENTRIES: &'static [Self] = &[
        Self::InputOffsetMs,
        Self::VisualOffsetMs,
        Self::VisualOffsetAutoAdjust,
        Self::VisualOffsetAutoAdjustRestore,
        Self::JudgeAlgorithm,
        Self::FastSlowDisplayScope,
        Self::FastSlowDisplayThresholdMs,
    ];

    // 旧単一行の `Assist` はLEGACY NOTEだけを切り替えるため一覧から除外し、
    // 個別項目は下位のASSISTフォルダで公開する。
    pub const PLAY_ENTRIES: &'static [Self] = &[
        Self::Gauge,
        Self::RuleMode,
        Self::IrJudge,
        Self::SelectJudge,
        Self::LnModePolicy,
        Self::GaugeAutoShift,
        Self::BottomShiftableGauge,
        Self::Random,
        Self::Random2,
        Self::DoubleOption,
        Self::HsFix,
        Self::Target,
        Self::Ghost2Target,
        Self::Ghost3Target,
        Self::ChartReplicationMode,
        Self::BgaMode,
        Self::BgaExpand,
        Self::BgaCropBlackBars,
        Self::SessionMode,
        Self::SRandomCorrection,
        Self::KeyModeConversion,
        Self::HRandomThresholdBpm,
        Self::MisslayerDurationMs,
        Self::WaitAllNotesResult,
        Self::HideMisslayerOnGood,
        Self::PlayKeysoundOnMiss,
        Self::EndPlayAtLastNote,
        Self::AssistEasyEqualDamage,
        Self::PlayExitHoldMs,
        Self::NoteRetention,
        Self::ReadyFirstNotes,
        Self::OneBassInput,
        Self::ShowLnTailCap,
        Self::GuideSe,
    ];

    pub const SEVEN_TO_NINE_ENTRIES: &'static [Self] =
        &[Self::SevenToNinePattern, Self::SevenToNineType, Self::SevenToNineRuleMode];

    pub const ASSIST_ENTRIES: &'static [Self] = &[
        Self::AssistExpandJudge,
        Self::AssistJudgeArea,
        Self::AssistMarkNote,
        Self::AssistBpmGuide,
        Self::AssistScrollMode,
        Self::AssistLongNoteMode,
        Self::AssistMineMode,
        Self::AssistAutoScratch,
        Self::HideAutoScratchNotes,
    ];

    pub const ASSIST_NOTE_ENTRIES: &'static [Self] = &[
        Self::AssistScrollSection,
        Self::AssistScrollRate,
        Self::AssistLongNoteRate,
        Self::AssistExtraNoteDepth,
        Self::AssistExtraNoteScratch,
        Self::AssistExtraNoteType,
        Self::Freq,
        Self::FreqAudio,
    ];

    pub const ASSIST_JUDGE_ENTRIES: &'static [Self] = &[
        Self::AssistKeyPgreatRate,
        Self::AssistKeyGreatRate,
        Self::AssistKeyGoodRate,
        Self::AssistScratchPgreatRate,
        Self::AssistScratchGreatRate,
        Self::AssistScratchGoodRate,
        Self::AssistLongNoteMarginRate,
    ];

    pub const DISPLAY_ENTRIES: &'static [Self] = &[
        Self::HispeedMode,
        Self::NormalHispeedLevel,
        Self::Hispeed,
        Self::ClassicHispeedStep,
        Self::FloatingHispeedStep,
        Self::HispeedChangeType,
        Self::HispeedChangeRatio,
        Self::TargetGreenNumber,
        Self::NoteDisplayDurationMs,
        Self::HispeedAutoAdjust,
        Self::SuddenEnabled,
        Self::Sudden,
        Self::LiftEnabled,
        Self::Lift,
        Self::HiddenEnabled,
        Self::Hidden,
        Self::Constant,
        Self::ConstantFadeMs,
        Self::HispeedTransitionMs,
        Self::InvertE2KeyGreenNumber,
        Self::ShowHiddenNotes,
        Self::ShowReplayInputs,
    ];

    pub const fn visible_for_hispeed_config(self, preset: HispeedConfigPreset) -> bool {
        match self {
            Self::NormalHispeedLevel => preset.supports_normal(),
            Self::Hispeed | Self::ClassicHispeedStep => preset.supports_classic(),
            Self::HispeedChangeType | Self::HispeedChangeRatio => {
                preset.supports_classic() || preset.supports_floating()
            }
            Self::FloatingHispeedStep
            | Self::TargetGreenNumber
            | Self::NoteDisplayDurationMs
            | Self::HispeedAutoAdjust => preset.supports_floating(),
            _ => true,
        }
    }

    /// 現在のprofileでその設定が使われるか。
    pub fn availability(self, profile: &ProfileConfig) -> SettingsAvailability {
        // 表示する判定との組み合わせで、送らない・記録しないときは、理由を添える。
        let note = |note_key| SettingsAvailability::AvailableWithNote { note_key };
        let display = profile.play.rule_mode;
        if self == Self::IrJudge {
            return match profile.play.ir_judge.resolve(display) {
                Some(rule) if rule != display && !can_record_hidden_rule(display, rule) => {
                    note("settings-entry-note-judge-lr2-mix")
                }
                None if profile.play.ir_judge == IrJudgeChoice::Display => {
                    note("settings-entry-note-ir-judge-not-eligible")
                }
                _ => SettingsAvailability::Available,
            };
        }
        if self == Self::SelectJudge {
            let rule = profile.play.select_judge.resolve(display);
            return if rule != display && !can_record_hidden_rule(display, rule) {
                note("settings-entry-note-judge-lr2-mix")
            } else {
                SettingsAvailability::Available
            };
        }
        if self != Self::JudgeAlgorithm {
            return SettingsAvailability::Available;
        }
        let play = &profile.play;
        let lr2 = AdditionalRule::Builtin(RuleMode::Lr2);
        let primary_lr2 = play.rule_mode == RuleMode::Lr2;
        if primary_lr2 && play.additional_rules.iter().all(|rule| *rule == lr2) {
            SettingsAvailability::Unavailable {
                reason_key: "settings-entry-unavailable-judge-algorithm-lr2",
            }
        } else if primary_lr2 || play.additional_rules.contains(&lr2) {
            SettingsAvailability::AvailableWithNote {
                note_key: "settings-entry-note-judge-algorithm-lr2",
            }
        } else {
            SettingsAvailability::Available
        }
    }

    pub const INPUT_ENTRIES: &'static [Self] = &[
        Self::SelectInputMode,
        Self::SeparateNumpad,
        Self::AnalogScratch1P,
        Self::AnalogScratchSensitivity1P,
        Self::AnalogScratchThreshold1P,
        Self::AnalogScratchRotationScale1P,
        Self::AnalogScratch2P,
        Self::AnalogScratchSensitivity2P,
        Self::AnalogScratchThreshold2P,
        Self::AnalogScratchRotationScale2P,
        Self::MouseScratch,
        Self::MouseScratchDistance,
        Self::MouseScratchStopMs,
        Self::AnalogTicksPerScroll,
        Self::AnalogScrollEnabled,
        Self::LaneCoverStep,
        Self::LaneCoverHoldDelayMs,
        Self::LaneCoverHoldStep,
        Self::LaneCoverWheelStep,
        Self::KeyboardReleaseBounceMs,
        Self::ControllerReleaseBounceMs,
    ];

    pub const SELECT_ENTRIES: &'static [Self] = &[
        Self::DifficultyTableLevelDisplay,
        Self::SelectDifficultyDisplay,
        Self::SelectStartButtonAction,
        Self::SelectSelectButtonAction,
        Self::SelectRandomSelect,
        Self::SelectRandomNoPlay,
        Self::SelectRandomFailed,
        Self::SelectRandomNotEasy,
        Self::SelectRandomNotClear,
        Self::SelectRandomNotHard,
        Self::SelectRandomNotExHard,
        Self::SelectRandomNotFullCombo,
        Self::RandomMixTargetLevel,
        Self::RandomMixMaxLevel,
        Self::RandomMixMinLevel,
        Self::RandomMixBpmRange,
        Self::RandomMixMaxBpm,
        Self::RandomMixMinBpm,
        Self::RandomMixStages,
    ];

    pub const HISPEED_8K_ENTRIES: &'static [Self] = &[
        Self::Hispeed8Key1,
        Self::Hispeed8Key2,
        Self::Hispeed8Key3,
        Self::Hispeed8Key4,
        Self::Hispeed8Key5,
        Self::Hispeed8Key6,
        Self::Hispeed8Key7,
        Self::Hispeed8Key8,
    ];

    pub const REPLAY_ENTRIES: &'static [Self] = &[
        Self::ReplayAutoSave,
        Self::ReplaySlot1Rule,
        Self::ReplaySlot2Rule,
        Self::ReplaySlot3Rule,
        Self::ReplaySlot4Rule,
    ];

    pub const UI_ENTRIES: &'static [Self] =
        &[Self::Language, Self::ShowFps, Self::UiScale, Self::MouseCursorMode];

    pub fn is_play_setting(self) -> bool {
        Self::PLAY_ENTRIES.contains(&self)
            || Self::SEVEN_TO_NINE_ENTRIES.contains(&self)
            || Self::ASSIST_ENTRIES.contains(&self)
            || Self::ASSIST_NOTE_ENTRIES.contains(&self)
            || Self::ASSIST_JUDGE_ENTRIES.contains(&self)
            || matches!(self, Self::SuddenEnabled | Self::HiddenEnabled)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::NormalizeChartVolume => "NORMALIZE",
            Self::NormalizeSystemBgmVolume => "SYS BGM NORM",
            Self::MasterVolume => "MASTER",
            Self::KeyVolume => "KEY",
            Self::BgmVolume => "BGM",
            Self::PreviewVolume => "PREVIEW",
            Self::SystemBgmVolume => "SYS BGM",
            Self::SystemSeVolume => "SYS SE",
            Self::SongPreviewMode => "SONG PREVIEW",
            Self::InputOffsetMs => "INPUT OFFSET",
            Self::VisualOffsetMs => "VISUAL OFFSET",
            Self::VisualOffsetAutoAdjust => "AUTO ADJUST",
            Self::VisualOffsetAutoAdjustRestore => "AUTO ADJUST RESTORE",
            Self::JudgeAlgorithm => "JUDGE ALGO",
            Self::FastSlowDisplayScope => "FAST/SLOW MODE",
            Self::FastSlowDisplayThresholdMs => "FAST/SLOW LIMIT",
            Self::RuleMode => "RULE MODE",
            Self::IrJudge => "IR JUDGE",
            Self::SelectJudge => "SELECT JUDGE",
            Self::PrimaryIr => "PRIMARY IR",
            Self::LnModePolicy => "LN MODE",
            Self::Gauge => "GAUGE",
            Self::GaugeAutoShift => "GAUGE SHIFT",
            Self::BottomShiftableGauge => "GAS BOTTOM",
            Self::Random => "RANDOM",
            Self::Random2 => "RANDOM 2P",
            Self::DoubleOption => "DP OPTION",
            Self::HsFix => "HS-FIX",
            Self::Target => "TARGET",
            Self::Ghost2Target => "GHOST 2",
            Self::Ghost3Target => "GHOST 3",
            Self::Assist => "ASSIST",
            Self::BgaMode => "BGA",
            Self::BgaExpand => "BGA FIT",
            Self::BgaCropBlackBars => "BGA CROP BLACK BARS",
            Self::SessionMode => "SESSION MODE",
            Self::SRandomCorrection => "S-RANDOM CORRECTION",
            Self::HRandomThresholdBpm => "H-RANDOM THRESHOLD",
            Self::KeyModeConversion => "KEY CONVERSION",
            Self::Freq => "FREQ",
            Self::FreqAudio => "FREQ AUDIO",
            Self::SevenToNinePattern => "7K TO 9K PATTERN",
            Self::SevenToNineType => "7K TO 9K TYPE",
            Self::SevenToNineRuleMode => "7K TO 9K RULE",
            Self::PlayExitHoldMs => "PLAY EXIT HOLD",
            Self::PlaybackSeekControls => "SEEK CONTROLS",
            Self::PreStartE3QuickRetry => "E3 QUICK RETRY",
            Self::SelectExitHoldMs => "SELECT EXIT HOLD",
            Self::AssistExpandJudge => "EXPAND JUDGE",
            Self::AssistJudgeArea => "JUDGE AREA",
            Self::AssistMarkNote => "MARK NOTE",
            Self::AssistBpmGuide => "BPM GUIDE",
            Self::AssistAutoScratch => "AUTO SCRATCH",
            Self::HideAutoScratchNotes => "HIDE AUTO SCRATCH NOTES",
            Self::AssistScrollMode => "SCROLL",
            Self::AssistLongNoteMode => "LONGNOTE",
            Self::AssistMineMode => "MINE",
            Self::AssistScrollSection => "SCROLL SECTION",
            Self::AssistScrollRate => "SCROLL RATE",
            Self::AssistLongNoteRate => "LONGNOTE RATE",
            Self::AssistExtraNoteDepth => "EXTRA NOTE DEPTH",
            Self::AssistExtraNoteScratch => "EXTRA NOTE SCRATCH",
            Self::AssistExtraNoteType => "EXTRA NOTE TYPE",
            Self::AssistKeyPgreatRate => "KEY PGREAT",
            Self::AssistKeyGreatRate => "KEY GREAT",
            Self::AssistKeyGoodRate => "KEY GOOD",
            Self::AssistScratchPgreatRate => "SCRATCH PGREAT",
            Self::AssistScratchGreatRate => "SCRATCH GREAT",
            Self::AssistScratchGoodRate => "SCRATCH GOOD",
            Self::AssistLongNoteMarginRate => "LN MARGIN",
            Self::MisslayerDurationMs => "MISSLAYER",
            Self::WaitAllNotesResult => "RESULT WAIT",
            Self::HideMisslayerOnGood => "MISSLAYER GOOD CLEAR",
            Self::PlayKeysoundOnMiss => "MISS KEYSOUND",
            Self::EndPlayAtLastNote => "END AT LAST NOTE",
            Self::AssistEasyEqualDamage => "ASSIST EASY = EASY DAMAGE",
            Self::NoteRetention => "NOTE RETENTION",
            Self::ReadyFirstNotes => "READY FIRST NOTES",
            Self::OneBassInput => "ONE BASS",
            Self::ShowLnTailCap => "LN TAIL CAP",
            Self::ShowHiddenNotes => "SHOW HIDDEN NOTES",
            Self::ShowReplayInputs => "SHOW REPLAY INPUTS",
            Self::GuideSe => "GUIDE SE",
            Self::ChartReplicationMode => "CHART REPLICATION",
            Self::Hispeed => "CLASSIC HS",
            Self::HispeedMode => "HS CONFIG",
            Self::NormalHispeedLevel => "NORMAL HS",
            Self::ClassicHispeedStep => "CLASSIC HS STEP",
            Self::FloatingHispeedStep => "FLOATING HS STEP",
            Self::HispeedChangeType => "HS CHANGE",
            Self::HispeedChangeRatio => "HS RATIO",
            Self::SuddenEnabled => "SUDDEN+ ENABLED",
            Self::Sudden => "SUDDEN+",
            Self::LiftEnabled => "LIFT ENABLED",
            Self::Lift => "LIFT",
            Self::HispeedAutoAdjust => "HS AUTO ADJUST",
            Self::HiddenEnabled => "HIDDEN+ ENABLED",
            Self::Hidden => "HIDDEN",
            Self::TargetGreenNumber => "GREEN NO.",
            Self::NoteDisplayDurationMs => "DURATION",
            Self::Constant => "CONSTANT",
            Self::ConstantFadeMs => "CONSTANT FADE",
            Self::HispeedTransitionMs => "HS ANIMATION",
            Self::InvertE2KeyGreenNumber => "E2+KEY GREEN INVERT",
            Self::SelectInputMode => "SELECT INPUT DEVICE",
            Self::AnalogScratch1P => "1P ANALOG SCRATCH",
            Self::AnalogScratchSensitivity1P => "1P ANALOG SENS",
            Self::AnalogScratchThreshold1P => "1P ANALOG STOP",
            Self::AnalogScratchRotationScale1P => "1P ANALOG ROTATION SCALE",
            Self::AnalogScratch2P => "2P ANALOG SCRATCH",
            Self::AnalogScratchSensitivity2P => "2P ANALOG SENS",
            Self::AnalogScratchThreshold2P => "2P ANALOG STOP",
            Self::AnalogScratchRotationScale2P => "2P ANALOG ROTATION SCALE",
            Self::AnalogTicksPerScroll => "ANALOG SCROLL",
            Self::AnalogScrollEnabled => "ANALOG SCROLL SWITCH",
            Self::SeparateNumpad => "SEPARATE NUMPAD",
            Self::MouseScratch => "MOUSE SCRATCH",
            Self::MouseScratchDistance => "MOUSE SCRATCH DISTANCE",
            Self::MouseScratchStopMs => "MOUSE SCRATCH STOP",
            Self::LaneCoverStep => "LANE COVER STEP",
            Self::LaneCoverHoldDelayMs => "LANE COVER HOLD DELAY",
            Self::LaneCoverHoldStep => "LANE COVER HOLD STEP",
            Self::LaneCoverWheelStep => "LANE COVER WHEEL STEP",
            Self::KeyboardReleaseBounceMs => "KEYBOARD BOUNCE",
            Self::ControllerReleaseBounceMs => "CONTROLLER BOUNCE",
            Self::Hispeed8Key1 => "KEY 1 HS DIRECTION",
            Self::Hispeed8Key2 => "KEY 2 HS DIRECTION",
            Self::Hispeed8Key3 => "KEY 3 HS DIRECTION",
            Self::Hispeed8Key4 => "KEY 4 HS DIRECTION",
            Self::Hispeed8Key5 => "KEY 5 HS DIRECTION",
            Self::Hispeed8Key6 => "KEY 6 HS DIRECTION",
            Self::Hispeed8Key7 => "KEY 7 HS DIRECTION",
            Self::Hispeed8Key8 => "KEY 8 HS DIRECTION",
            Self::DifficultyTableLevelDisplay => "TABLE LEVEL DISPLAY",
            Self::SelectDifficultyDisplay => "DIFFICULTY DISPLAY",
            Self::SelectStartButtonAction => "START SHORT PRESS",
            Self::SelectSelectButtonAction => "SELECT SHORT PRESS",
            Self::SelectRandomSelect => "RANDOM SELECT",
            Self::SelectRandomNoPlay => "NO PLAY RANDOM SELECT",
            Self::SelectRandomFailed => "FAILED RANDOM SELECT",
            Self::SelectRandomNotEasy => "NOT EASY RANDOM SELECT",
            Self::SelectRandomNotClear => "NOT CLEAR RANDOM SELECT",
            Self::SelectRandomNotHard => "NOT HARD RANDOM SELECT",
            Self::SelectRandomNotExHard => "NOT EX-HARD RANDOM SELECT",
            Self::SelectRandomNotFullCombo => "NOT FULL COMBO RANDOM SELECT",
            Self::RandomMixTargetLevel => "MIX TARGET LEVEL",
            Self::RandomMixMaxLevel => "MIX MAX LEVEL",
            Self::RandomMixMinLevel => "MIX MIN LEVEL",
            Self::RandomMixBpmRange => "MIX BPM RANGE",
            Self::RandomMixMaxBpm => "MIX MAX BPM",
            Self::RandomMixMinBpm => "MIX MIN BPM",
            Self::RandomMixStages => "MIX STAGES",
            Self::ReplayAutoSave => "REPLAY SAVE",
            Self::ReplaySlot1Rule => "REPLAY 1",
            Self::ReplaySlot2Rule => "REPLAY 2",
            Self::ReplaySlot3Rule => "REPLAY 3",
            Self::ReplaySlot4Rule => "REPLAY 4",
            Self::Language => "LANGUAGE",
            Self::ShowFps => "SHOW FPS",
            Self::UiScale => "UI SCALE",
            Self::AutoKeysound => "AUTO KEYSOUND",
            Self::AutoKeysoundFallback => "AUTO KEYSOUND EMPTY POOR",
            Self::AutoKeysoundMine => "AUTO KEYSOUND MINE",
            Self::MouseCursorMode => "MOUSE CURSOR",
        }
    }

    /// 選曲スキンの詳細欄へ表示する、設定項目自体の説明文キー。
    pub const fn description_key(self) -> &'static str {
        match self {
            Self::NormalizeChartVolume => "settings-entry-description-normalize-chart-volume",
            Self::NormalizeSystemBgmVolume => {
                "settings-entry-description-normalize-system-bgm-volume"
            }
            Self::MasterVolume => "settings-entry-description-master-volume",
            Self::KeyVolume => "settings-entry-description-key-volume",
            Self::BgmVolume => "settings-entry-description-bgm-volume",
            Self::PreviewVolume => "settings-entry-description-preview-volume",
            Self::SystemBgmVolume => "settings-entry-description-system-bgm-volume",
            Self::SystemSeVolume => "settings-entry-description-system-se-volume",
            Self::SongPreviewMode => "settings-entry-description-song-preview-mode",
            Self::InputOffsetMs => "settings-entry-description-input-offset",
            Self::VisualOffsetMs => "settings-entry-description-visual-offset",
            Self::VisualOffsetAutoAdjust => "settings-entry-description-visual-offset-auto-adjust",
            Self::VisualOffsetAutoAdjustRestore => {
                "settings-entry-description-visual-offset-auto-adjust-restore"
            }
            Self::JudgeAlgorithm => "settings-entry-description-judge-algorithm",
            Self::FastSlowDisplayScope => "settings-entry-description-fast-slow-display-scope",
            Self::FastSlowDisplayThresholdMs => {
                "settings-entry-description-fast-slow-display-threshold"
            }
            Self::RuleMode => "settings-entry-description-rule-mode",
            Self::IrJudge => "settings-entry-description-ir-judge",
            Self::SelectJudge => "settings-entry-description-select-judge",
            Self::PrimaryIr => "settings-entry-description-primary-ir",
            Self::LnModePolicy => "settings-entry-description-ln-mode-policy",
            Self::Gauge => "settings-entry-description-gauge",
            Self::GaugeAutoShift => "settings-entry-description-gauge-auto-shift",
            Self::BottomShiftableGauge => "settings-entry-description-bottom-shiftable-gauge",
            Self::Random => "settings-entry-description-random",
            Self::Random2 => "settings-entry-description-random2",
            Self::DoubleOption => "settings-entry-description-double-option",
            Self::HsFix => "settings-entry-description-hs-fix",
            Self::Target => "settings-entry-description-target",
            Self::Ghost2Target => "settings-entry-description-ghost2-target",
            Self::Ghost3Target => "settings-entry-description-ghost3-target",
            Self::Assist => "settings-entry-description-assist",
            Self::BgaMode => "settings-entry-description-bga-mode",
            Self::BgaExpand => "settings-entry-description-bga-expand",
            Self::BgaCropBlackBars => "settings-entry-description-bga-crop-black-bars",
            Self::SessionMode => "settings-entry-description-session-mode",
            Self::SRandomCorrection => "settings-entry-description-s-random-correction",
            Self::HRandomThresholdBpm => "settings-entry-description-h-random-threshold",
            Self::KeyModeConversion => "settings-entry-description-key-mode-conversion",
            Self::Freq => "settings-entry-description-freq",
            Self::FreqAudio => "settings-entry-description-freq-audio",
            Self::SevenToNinePattern => "settings-entry-description-seven-to-nine-pattern",
            Self::SevenToNineType => "settings-entry-description-seven-to-nine-type",
            Self::SevenToNineRuleMode => "settings-entry-description-seven-to-nine-rule-mode",
            Self::PlayExitHoldMs => "settings-entry-description-play-exit-hold",
            Self::PlaybackSeekControls => "profile-playback-seek-controls-help",
            Self::PreStartE3QuickRetry => "profile-pre-start-e3-quick-retry-help",
            Self::SelectExitHoldMs => "profile-select-exit-hold-help",
            Self::AssistExpandJudge => "settings-entry-description-assist-expand-judge",
            Self::AssistJudgeArea => "settings-entry-description-assist-judge-area",
            Self::AssistMarkNote => "settings-entry-description-assist-mark-note",
            Self::AssistBpmGuide => "settings-entry-description-assist-bpm-guide",
            Self::AssistAutoScratch => "settings-entry-description-assist-auto-scratch",
            Self::HideAutoScratchNotes => "settings-entry-description-hide-auto-scratch-notes",
            Self::AssistScrollMode => "settings-entry-description-assist-scroll-mode",
            Self::AssistLongNoteMode => "settings-entry-description-assist-long-note-mode",
            Self::AssistMineMode => "settings-entry-description-assist-mine-mode",
            Self::AssistScrollSection => "settings-entry-description-assist-scroll-section",
            Self::AssistScrollRate => "settings-entry-description-assist-scroll-rate",
            Self::AssistLongNoteRate => "settings-entry-description-assist-long-note-rate",
            Self::AssistExtraNoteDepth => "settings-entry-description-assist-extra-note-depth",
            Self::AssistExtraNoteScratch => "settings-entry-description-assist-extra-note-scratch",
            Self::AssistExtraNoteType => "settings-entry-description-assist-extra-note-type",
            Self::AssistKeyPgreatRate => "settings-entry-description-assist-key-pgreat-rate",
            Self::AssistKeyGreatRate => "settings-entry-description-assist-key-great-rate",
            Self::AssistKeyGoodRate => "settings-entry-description-assist-key-good-rate",
            Self::AssistScratchPgreatRate => {
                "settings-entry-description-assist-scratch-pgreat-rate"
            }
            Self::AssistScratchGreatRate => "settings-entry-description-assist-scratch-great-rate",
            Self::AssistScratchGoodRate => "settings-entry-description-assist-scratch-good-rate",
            Self::AssistLongNoteMarginRate => {
                "settings-entry-description-assist-long-note-margin-rate"
            }
            Self::MisslayerDurationMs => "settings-entry-description-misslayer-duration",
            Self::WaitAllNotesResult => "settings-entry-description-wait-all-notes-result",
            Self::HideMisslayerOnGood => "settings-entry-description-hide-misslayer-on-good",
            Self::PlayKeysoundOnMiss => "settings-entry-description-play-keysound-on-miss",
            Self::EndPlayAtLastNote => "settings-entry-description-end-play-at-last-note",
            Self::AssistEasyEqualDamage => "settings-entry-description-assist-easy-equal-damage",
            Self::NoteRetention => "settings-entry-description-note-retention",
            Self::ReadyFirstNotes => "settings-entry-description-ready-first-notes",
            Self::OneBassInput => "settings-entry-description-one-bass-input",
            Self::ShowLnTailCap => "settings-entry-description-show-ln-tail-cap",
            Self::ShowHiddenNotes => "settings-entry-description-show-hidden-notes",
            Self::ShowReplayInputs => "settings-entry-description-show-replay-inputs",
            Self::GuideSe => "settings-entry-description-guide-se",
            Self::ChartReplicationMode => "settings-entry-description-chart-replication-mode",
            Self::Hispeed => "settings-entry-description-hispeed",
            Self::HispeedMode => "settings-entry-description-hispeed-mode",
            Self::NormalHispeedLevel => "settings-entry-description-normal-hispeed-level",
            Self::ClassicHispeedStep => "settings-entry-description-classic-hispeed-step",
            Self::FloatingHispeedStep => "settings-entry-description-floating-hispeed-step",
            Self::HispeedChangeType => "settings-entry-description-hispeed-change-type",
            Self::HispeedChangeRatio => "settings-entry-description-hispeed-change-ratio",
            Self::SuddenEnabled => "settings-entry-description-sudden-enabled",
            Self::Sudden => "settings-entry-description-sudden",
            Self::LiftEnabled => "settings-entry-description-lift-enabled",
            Self::Lift => "settings-entry-description-lift",
            Self::HispeedAutoAdjust => "settings-entry-description-hispeed-auto-adjust",
            Self::HiddenEnabled => "settings-entry-description-hidden-enabled",
            Self::Hidden => "settings-entry-description-hidden",
            Self::TargetGreenNumber => "settings-entry-description-target-green-number",
            Self::NoteDisplayDurationMs => "settings-entry-description-note-display-duration",
            Self::Constant => "settings-entry-description-constant",
            Self::ConstantFadeMs => "settings-entry-description-constant-fade",
            Self::HispeedTransitionMs => "settings-entry-description-hispeed-transition",
            Self::InvertE2KeyGreenNumber => "settings-entry-description-invert-e2-key-green-number",
            Self::SelectInputMode => "settings-entry-description-select-input-mode",
            Self::AnalogScratch1P => "settings-entry-description-analog-scratch-1p",
            Self::AnalogScratch2P => "settings-entry-description-analog-scratch-2p",
            Self::AnalogScratchSensitivity1P => {
                "settings-entry-description-analog-scratch-sensitivity-1p"
            }
            Self::AnalogScratchSensitivity2P => {
                "settings-entry-description-analog-scratch-sensitivity-2p"
            }
            Self::AnalogScratchThreshold1P => {
                "settings-entry-description-analog-scratch-threshold-1p"
            }
            Self::AnalogScratchThreshold2P => {
                "settings-entry-description-analog-scratch-threshold-2p"
            }
            Self::AnalogScratchRotationScale1P => {
                "settings-entry-description-analog-rotation-scale-1p"
            }
            Self::AnalogScratchRotationScale2P => {
                "settings-entry-description-analog-rotation-scale-2p"
            }
            Self::AnalogTicksPerScroll => "settings-entry-description-analog-ticks-per-scroll",
            Self::AnalogScrollEnabled => "settings-entry-description-analog-scroll-enabled",
            Self::SeparateNumpad => "settings-entry-description-separate-numpad",
            Self::MouseScratch => "settings-entry-description-mouse-scratch",
            Self::MouseScratchDistance => "settings-entry-description-mouse-scratch-distance",
            Self::MouseScratchStopMs => "settings-entry-description-mouse-scratch-stop-ms",
            Self::LaneCoverStep => "settings-entry-description-lane-cover-step",
            Self::LaneCoverHoldDelayMs => "settings-entry-description-lane-cover-hold-delay-ms",
            Self::LaneCoverHoldStep => "settings-entry-description-lane-cover-hold-step",
            Self::LaneCoverWheelStep => "settings-entry-description-lane-cover-wheel-step",
            Self::KeyboardReleaseBounceMs => "settings-entry-description-keyboard-release-bounce",
            Self::ControllerReleaseBounceMs => {
                "settings-entry-description-controller-release-bounce"
            }
            Self::Hispeed8Key1 => "settings-entry-description-hispeed-direction-key-1",
            Self::Hispeed8Key2 => "settings-entry-description-hispeed-direction-key-2",
            Self::Hispeed8Key3 => "settings-entry-description-hispeed-direction-key-3",
            Self::Hispeed8Key4 => "settings-entry-description-hispeed-direction-key-4",
            Self::Hispeed8Key5 => "settings-entry-description-hispeed-direction-key-5",
            Self::Hispeed8Key6 => "settings-entry-description-hispeed-direction-key-6",
            Self::Hispeed8Key7 => "settings-entry-description-hispeed-direction-key-7",
            Self::Hispeed8Key8 => "settings-entry-description-hispeed-direction-key-8",
            Self::DifficultyTableLevelDisplay => {
                "settings-entry-description-difficulty-table-level-display"
            }
            Self::SelectDifficultyDisplay => "settings-entry-description-select-difficulty-display",
            Self::SelectStartButtonAction => {
                "settings-entry-description-select-start-button-action"
            }
            Self::SelectSelectButtonAction => {
                "settings-entry-description-select-select-button-action"
            }
            Self::SelectRandomSelect => "settings-entry-description-random-select",
            Self::SelectRandomNoPlay => "settings-entry-description-random-select-no-play",
            Self::SelectRandomFailed => "settings-entry-description-random-select-failed",
            Self::SelectRandomNotEasy => "settings-entry-description-random-select-not-easy",
            Self::SelectRandomNotClear => "settings-entry-description-random-select-not-clear",
            Self::SelectRandomNotHard => "settings-entry-description-random-select-not-hard",
            Self::SelectRandomNotExHard => "settings-entry-description-random-select-not-ex-hard",
            Self::SelectRandomNotFullCombo => {
                "settings-entry-description-random-select-not-full-combo"
            }
            Self::RandomMixTargetLevel => "settings-entry-description-random-mix-target-level",
            Self::RandomMixMaxLevel => "settings-entry-description-random-mix-max-level",
            Self::RandomMixMinLevel => "settings-entry-description-random-mix-min-level",
            Self::RandomMixBpmRange => "settings-entry-description-random-mix-bpm-range",
            Self::RandomMixMaxBpm => "settings-entry-description-random-mix-max-bpm",
            Self::RandomMixMinBpm => "settings-entry-description-random-mix-min-bpm",
            Self::RandomMixStages => "settings-entry-description-random-mix-stages",
            Self::ReplayAutoSave => "settings-entry-description-replay-auto-save",
            Self::ReplaySlot1Rule => "settings-entry-description-replay-slot-1-rule",
            Self::ReplaySlot2Rule => "settings-entry-description-replay-slot-2-rule",
            Self::ReplaySlot3Rule => "settings-entry-description-replay-slot-3-rule",
            Self::ReplaySlot4Rule => "settings-entry-description-replay-slot-4-rule",
            Self::Language => "settings-entry-description-language",
            Self::ShowFps => "settings-entry-description-show-fps",
            Self::UiScale => "settings-entry-description-ui-scale",
            Self::AutoKeysound => "settings-entry-description-auto-keysound",
            Self::AutoKeysoundFallback => "settings-entry-description-auto-keysound-fallback",
            Self::AutoKeysoundMine => "settings-entry-description-auto-keysound-mine",
            Self::MouseCursorMode => "settings-entry-description-mouse-cursor-mode",
        }
    }
}

/// 設定値 1 ステップの増減量。
mod adjust;
mod entries;
mod support;
mod value;

pub use adjust::eight_key_hispeed_lane;
pub(crate) use entries::SettingsSnapshot;
pub use entries::{SettingsEntryId, adjust_settings_value, format_settings_value};
pub(crate) use support::{RULE_MODES, format_bottom_shiftable_gauge, format_hispeed_mode};
pub use value::settings_adjust_step;

use support::*;
/// 「IR に送る判定」の選択肢の表示名。
pub fn ir_judge_choice_name(text: Localizer, choice: IrJudgeChoice) -> String {
    match choice {
        IrJudgeChoice::Display => text.text("settings-judge-same-as-display"),
        IrJudgeChoice::Beatoraja => RuleMode::Beatoraja.display_name().to_string(),
        IrJudgeChoice::Lr2Oraja => RuleMode::Lr2Oraja.display_name().to_string(),
        IrJudgeChoice::Off => text.text("settings-judge-ir-off"),
    }
}

/// 「選曲画面でスコアとランプを表示する判定」の選択肢の表示名。
pub fn select_judge_choice_name(text: Localizer, choice: SelectJudgeChoice) -> String {
    match choice {
        SelectJudgeChoice::Display => text.text("settings-judge-same-as-display"),
        other => other.resolve(RuleMode::Beatoraja).display_name().to_string(),
    }
}

/// 判定の 2 項目の、今の値の表示名。
pub fn judge_choice_label(text: Localizer, profile: &ProfileConfig, id: SettingsEntryId) -> String {
    match id {
        SettingsEntryId::IrJudge => ir_judge_choice_name(text, profile.play.ir_judge),
        SettingsEntryId::SelectJudge => select_judge_choice_name(text, profile.play.select_judge),
        _ => format_settings_value(profile, id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::profile_config::{
        BaseHispeedConfig, FloatingPolicyConfig, LaneEffectConfig, ProfileConfig,
    };

    #[test]
    fn adjust_volume_clamps_to_range() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert!(profile.audio_mix.normalize_chart_volume);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::NormalizeChartVolume, 1));
        assert!(!profile.audio_mix.normalize_chart_volume);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::NormalizeChartVolume), "OFF");
        assert!(profile.audio_mix.normalize_system_bgm_volume);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::NormalizeSystemBgmVolume, 1,));
        assert!(!profile.audio_mix.normalize_system_bgm_volume);
        assert_eq!(
            format_settings_value(&profile, SettingsEntryId::NormalizeSystemBgmVolume),
            "OFF"
        );
        profile.audio_mix.master_volume = 98;
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::MasterVolume, 5));
        assert_eq!(profile.audio_mix.master_volume, 100);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::MasterVolume, -200));
        assert_eq!(profile.audio_mix.master_volume, 0);
    }

    #[test]
    fn adjust_judge_offset_in_millisecond_steps() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::InputOffsetMs, 3));
        assert_eq!(profile.judge.input_offset_us, 3_000);
    }

    #[test]
    fn visual_offset_auto_adjust_toggles() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert!(SettingsEntryId::JUDGE_ENTRIES.contains(&SettingsEntryId::VisualOffsetAutoAdjust));
        assert_eq!(format_settings_value(&profile, SettingsEntryId::VisualOffsetAutoAdjust), "OFF");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::VisualOffsetAutoAdjust, 1));
        assert!(profile.judge.visual_offset_auto_adjust);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::VisualOffsetAutoAdjust), "ON");
    }

    #[test]
    fn cycle_judge_algorithm_uses_beatoraja_order() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);

        assert_eq!(format_settings_value(&profile, SettingsEntryId::JudgeAlgorithm), "COMBO");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::JudgeAlgorithm, 1));
        assert_eq!(profile.judge.judge_algorithm, JudgeAlgorithmConfig::Duration);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::JudgeAlgorithm, 1));
        assert_eq!(profile.judge.judge_algorithm, JudgeAlgorithmConfig::Lowest);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::JudgeAlgorithm, 1));
        assert_eq!(profile.judge.judge_algorithm, JudgeAlgorithmConfig::Combo);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::JudgeAlgorithm), "COMBO");
    }

    #[test]
    fn judge_algorithm_is_unavailable_only_for_lr2_alone() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        for rule in [RuleMode::Beatoraja, RuleMode::Lr2Oraja, RuleMode::Dx] {
            profile.play.rule_mode = rule;
            assert_eq!(
                SettingsEntryId::JudgeAlgorithm.availability(&profile),
                SettingsAvailability::Available,
                "{rule:?}"
            );
        }
        profile.play.rule_mode = RuleMode::Lr2;
        assert_eq!(
            SettingsEntryId::JudgeAlgorithm.availability(&profile),
            SettingsAvailability::Unavailable {
                reason_key: "settings-entry-unavailable-judge-algorithm-lr2"
            }
        );
        for id in SettingsEntryId::ALL.iter().copied() {
            // LR2 は IR に送れないので、「IR に送る判定」にはその注記が付く。
            if !matches!(id, SettingsEntryId::JudgeAlgorithm | SettingsEntryId::IrJudge) {
                assert_eq!(id.availability(&profile), SettingsAvailability::Available, "{id:?}");
            }
        }
    }

    #[test]
    fn judge_algorithm_stays_editable_for_each_rule_paired_with_lr2() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        let id = SettingsEntryId::JudgeAlgorithm;
        for other in [RuleMode::Beatoraja, RuleMode::Lr2Oraja, RuleMode::Dx] {
            for (primary, comparison) in [(RuleMode::Lr2, other), (other, RuleMode::Lr2)] {
                profile.play.rule_mode = primary;
                profile.play.additional_rules = vec![comparison.into()];
                profile.judge.judge_algorithm = JudgeAlgorithmConfig::Combo;
                assert!(id.availability(&profile).is_available());
                assert!(adjust_settings_value(&mut profile, id, 1));
                assert_eq!(profile.judge.judge_algorithm, JudgeAlgorithmConfig::Duration);
            }
        }
        profile.play.rule_mode = RuleMode::Lr2;
        profile.play.additional_rules = vec![RuleMode::Lr2.into()];
        assert!(!adjust_settings_value(&mut profile, id, 1));
        assert_eq!(profile.judge.judge_algorithm, JudgeAlgorithmConfig::Duration);
    }

    #[test]
    fn lr2_blocks_judge_algorithm_adjust_and_keeps_stored_value() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        profile.judge.judge_algorithm = JudgeAlgorithmConfig::Duration;
        profile.play.rule_mode = RuleMode::Lr2;
        for delta in [1, -1] {
            assert!(!adjust_settings_value(&mut profile, SettingsEntryId::JudgeAlgorithm, delta));
            assert_eq!(profile.judge.judge_algorithm, JudgeAlgorithmConfig::Duration);
        }
        assert_eq!(format_settings_value(&profile, SettingsEntryId::JudgeAlgorithm), "DURATION");
        profile.play.rule_mode = RuleMode::Beatoraja;
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::JudgeAlgorithm, 1));
        assert_eq!(profile.judge.judge_algorithm, JudgeAlgorithmConfig::Lowest);
    }

    #[test]
    fn lr2_blocks_judge_algorithm_adjust_in_both_directions_for_every_value() {
        for value in JudgeAlgorithmConfig::ORDER.iter().copied() {
            let mut profile = ProfileConfig::new_default("default", "Default", 0);
            profile.judge.judge_algorithm = value;
            profile.play.rule_mode = RuleMode::Lr2;
            for delta in [1, -1] {
                assert!(
                    !adjust_settings_value(&mut profile, SettingsEntryId::JudgeAlgorithm, delta),
                    "{value:?} {delta}"
                );
                assert_eq!(profile.judge.judge_algorithm, value, "{value:?} {delta}");
            }
        }
    }

    #[test]
    fn judge_algorithm_adjusts_for_every_non_lr2_rule() {
        for rule in RuleMode::ALL.into_iter().filter(|&rule| rule != RuleMode::Lr2) {
            let mut profile = ProfileConfig::new_default("default", "Default", 0);
            profile.play.rule_mode = rule;
            profile.judge.judge_algorithm = JudgeAlgorithmConfig::Combo;
            assert!(
                SettingsEntryId::JudgeAlgorithm.availability(&profile).is_available(),
                "{rule:?}"
            );
            assert!(
                adjust_settings_value(&mut profile, SettingsEntryId::JudgeAlgorithm, 1),
                "{rule:?}"
            );
            assert_eq!(profile.judge.judge_algorithm, JudgeAlgorithmConfig::Duration, "{rule:?}");
        }
    }

    #[test]
    fn judge_algorithm_round_trip_through_lr2_restores_stored_value() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        profile.judge.judge_algorithm = JudgeAlgorithmConfig::Lowest;
        profile.play.rule_mode = RuleMode::Lr2;
        assert!(!SettingsEntryId::JudgeAlgorithm.availability(&profile).is_available());
        profile.play.rule_mode = RuleMode::Beatoraja;
        assert!(SettingsEntryId::JudgeAlgorithm.availability(&profile).is_available());
        assert_eq!(profile.judge.judge_algorithm, JudgeAlgorithmConfig::Lowest);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::JudgeAlgorithm), "LOWEST");
    }

    #[test]
    fn cycling_rule_mode_through_lr2_keeps_judge_algorithm() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        profile.judge.judge_algorithm = JudgeAlgorithmConfig::Lowest;
        let mut seen_lr2 = false;
        for _ in 0..4 {
            assert!(adjust_settings_value(&mut profile, SettingsEntryId::RuleMode, 1));
            seen_lr2 |= profile.play.rule_mode == RuleMode::Lr2;
            assert_eq!(profile.judge.judge_algorithm, JudgeAlgorithmConfig::Lowest);
        }
        assert!(seen_lr2);
    }

    #[test]
    fn adjust_classic_hispeed_uses_classic_step() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Hispeed, 1));
        assert!((profile.lane.hispeed - 2.25).abs() < f32::EPSILON);

        profile.lane.floating_policy = FloatingPolicyConfig::Locked;
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Hispeed, 1));
        assert!((profile.lane.hispeed - 2.50).abs() < f32::EPSILON);
    }

    #[test]
    fn adjust_hispeed_step_settings_use_classic_hundredths_and_floating_five_hundredths() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::ClassicHispeedStep), "0.25");
        assert_eq!(format_settings_value(&profile, SettingsEntryId::FloatingHispeedStep), "0.50");

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::ClassicHispeedStep, 1));
        assert!((profile.lane.classic_hispeed_step - 0.26).abs() < f32::EPSILON);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::FloatingHispeedStep, -1));
        assert!((profile.lane.floating_hispeed_step - 0.45).abs() < f32::EPSILON);
    }

    #[test]
    fn classic_hispeed_step_reaches_hundredth_but_floating_stays_at_five_hundredths() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        profile.lane.classic_hispeed_step = 0.02;
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::ClassicHispeedStep, -1));
        assert_eq!(profile.lane.classic_hispeed_step, 0.01);
        assert!(!adjust_settings_value(&mut profile, SettingsEntryId::ClassicHispeedStep, -1));
        assert_eq!(format_settings_value(&profile, SettingsEntryId::ClassicHispeedStep), "0.01");

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Hispeed, 1));
        assert_eq!(profile.lane.hispeed, 2.01);

        profile.lane.floating_hispeed_step = 0.05;
        assert!(!adjust_settings_value(&mut profile, SettingsEntryId::FloatingHispeedStep, -1));
        assert_eq!(profile.lane.floating_hispeed_step, 0.05);
    }

    #[test]
    fn hispeed_change_type_and_ratio_settings_cycle_and_clamp() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::HispeedChangeType), "FIXED");
        assert_eq!(format_settings_value(&profile, SettingsEntryId::HispeedChangeRatio), "0.25");

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HispeedChangeType, 1));
        assert_eq!(profile.lane.hispeed_change_type, HispeedChangeTypeConfig::Ratio);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::HispeedChangeType), "RATIO");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HispeedChangeType, 1));
        assert_eq!(profile.lane.hispeed_change_type, HispeedChangeTypeConfig::Fixed);

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HispeedChangeRatio, 1));
        assert_eq!(profile.lane.hispeed_change_ratio, 0.26);
        profile.lane.hispeed_change_ratio = 0.01;
        assert!(!adjust_settings_value(&mut profile, SettingsEntryId::HispeedChangeRatio, -1));
        profile.lane.hispeed_change_ratio = 9.99;
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HispeedChangeRatio, 1));
        assert_eq!(profile.lane.hispeed_change_ratio, 10.0);
        assert!(!adjust_settings_value(&mut profile, SettingsEntryId::HispeedChangeRatio, 1));
        assert_eq!(format_settings_value(&profile, SettingsEntryId::HispeedChangeRatio), "10.00");
    }

    #[test]
    fn adjust_lane_cover_and_lift_keep_combined_range() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        profile.lane.sudden = 900;
        profile.lane.lift = 200;

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Sudden, 1));
        assert_eq!(profile.lane.sudden, 800);

        profile.lane.sudden = 300;
        profile.lane.lift = 700;
        assert!(!adjust_settings_value(&mut profile, SettingsEntryId::Lift, 1));
        assert_eq!(profile.lane.lift, 700);
    }

    #[test]
    fn independent_cover_enable_entries_preserve_the_other_flag() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);

        assert_eq!(format_settings_value(&profile, SettingsEntryId::SuddenEnabled), "OFF");
        assert_eq!(format_settings_value(&profile, SettingsEntryId::HiddenEnabled), "OFF");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::SuddenEnabled, 1));
        assert_eq!(profile.play.lane_effect, LaneEffectConfig::Sudden);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HiddenEnabled, 1));
        assert_eq!(profile.play.lane_effect, LaneEffectConfig::HiddenSudden);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::SuddenEnabled, -1));
        assert_eq!(profile.play.lane_effect, LaneEffectConfig::Hidden);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::HiddenEnabled), "ON");
    }

    #[test]
    fn cycle_gauge_wraps() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        profile.play.gauge = GaugeTypeConfig::Hazard;
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Gauge, 1));
        assert_eq!(profile.play.gauge, GaugeTypeConfig::AutoShift);
    }

    #[test]
    fn cycle_rule_mode_and_format_value() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::RuleMode), "beatoraja");

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::RuleMode, 1));
        assert_eq!(profile.play.rule_mode, RuleMode::Lr2Oraja);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::RuleMode), "LR2oraja");

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::RuleMode, 1));
        assert_eq!(profile.play.rule_mode, RuleMode::NantokaMania);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::RuleMode), "ナントカマニア");

        // 一回りしても DX は出ない。
        for _ in 0..8 {
            assert!(adjust_settings_value(&mut profile, SettingsEntryId::RuleMode, 1));
            assert_ne!(profile.play.rule_mode, RuleMode::Dx);
        }
    }

    #[test]
    fn cycle_hs_fix_uses_beatoraja_order() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::HsFix), "OFF");

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HsFix, 1));
        assert_eq!(profile.play.hs_fix, HsFixConfig::StartBpm);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HsFix, 1));
        assert_eq!(profile.play.hs_fix, HsFixConfig::MaxBpm);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HsFix, 1));
        assert_eq!(profile.play.hs_fix, HsFixConfig::MainBpm);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HsFix, 1));
        assert_eq!(profile.play.hs_fix, HsFixConfig::MinBpm);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HsFix, 1));
        assert_eq!(profile.play.hs_fix, HsFixConfig::Off);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HsFix, -1));
        assert_eq!(profile.play.hs_fix, HsFixConfig::MinBpm);
    }

    #[test]
    fn session_mode_cycles_and_mirrors_legacy_auto_play() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert!(!profile.play.auto_play);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::SessionMode, 1));
        assert_eq!(profile.play.session_mode, Some(SessionMode::Practice));
        assert!(!profile.play.auto_play);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::SessionMode, 1));
        assert_eq!(profile.play.session_mode, Some(SessionMode::Autoplay));
        assert!(profile.play.auto_play);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::SessionMode), "AUTOPLAY");
    }

    #[test]
    fn key_mode_conversion_clears_dp_option_and_cycles_conversion_details() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        profile.play.double_option = DoubleOptionConfig::Battle;

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::KeyModeConversion, 1));
        assert_eq!(profile.play.key_mode_conversion, KeyModeConversionConfig::SpToDp);
        assert_eq!(profile.play.double_option, DoubleOptionConfig::Off);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::KeyModeConversion), "SP TO DP");

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::SevenToNinePattern, 1));
        assert_eq!(profile.play.seven_to_nine_pattern, SevenToNinePattern::Sc9Key2To8);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::SevenToNineType, 1));
        assert_eq!(profile.play.seven_to_nine_type, SevenToNineType::NoMashing);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::SevenToNineRuleMode, 1));
        assert_eq!(profile.play.seven_to_nine_rule_mode, SevenToNineRuleMode::Keys9);
    }

    #[test]
    fn display_entries_finish_with_scroll_controls_and_note_overlays() {
        let display = SettingsEntryId::DISPLAY_ENTRIES;
        assert_eq!(
            &display[display.len() - 5..],
            &[
                SettingsEntryId::ConstantFadeMs,
                SettingsEntryId::HispeedTransitionMs,
                SettingsEntryId::InvertE2KeyGreenNumber,
                SettingsEntryId::ShowHiddenNotes,
                SettingsEntryId::ShowReplayInputs,
            ]
        );

        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::ShowReplayInputs), "OFF");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::ShowReplayInputs, 1));
        assert!(profile.play.show_replay_inputs);
        assert!(!profile.play.show_hidden_notes);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::ShowReplayInputs), "ON");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::ShowReplayInputs, -1));
        assert!(!profile.play.show_replay_inputs);

        let step = settings_adjust_step(SettingsEntryId::HispeedTransitionMs);
        assert_eq!(step, 10);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::HispeedTransitionMs), "150 ms");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HispeedTransitionMs, step));
        assert_eq!(profile.lane.hispeed_transition_ms, 160);
        profile.lane.hispeed_transition_ms = HISPEED_TRANSITION_MS_MAX;
        assert!(!adjust_settings_value(&mut profile, SettingsEntryId::HispeedTransitionMs, step));
        profile.lane.hispeed_transition_ms = 0;
        assert!(!adjust_settings_value(&mut profile, SettingsEntryId::HispeedTransitionMs, -step));

        assert_eq!(format_settings_value(&profile, SettingsEntryId::InvertE2KeyGreenNumber), "OFF");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::InvertE2KeyGreenNumber, 1));
        assert!(profile.input.invert_e2_key_green_number);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::InvertE2KeyGreenNumber), "ON");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::InvertE2KeyGreenNumber, -1));
        assert!(!profile.input.invert_e2_key_green_number);
    }

    #[test]
    fn s_random_correction_sits_between_session_mode_and_key_conversion_and_cycles() {
        let play = SettingsEntryId::PLAY_ENTRIES;
        let index = play.iter().position(|&entry| entry == SettingsEntryId::SRandomCorrection);
        let index = index.expect("S-RANDOM correction is a play entry");
        assert_eq!(play[index - 1], SettingsEntryId::SessionMode);
        assert_eq!(play[index + 1], SettingsEntryId::KeyModeConversion);

        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::SRandomCorrection), "LM 120HZ");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::SRandomCorrection, 1));
        assert_eq!(profile.play.s_random_correction, SRandomCorrectionConfig::Lr2);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::SRandomCorrection, 1));
        assert_eq!(profile.play.s_random_correction, SRandomCorrectionConfig::Beatoraja);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::SRandomCorrection, -1));
        assert_eq!(profile.play.s_random_correction, SRandomCorrectionConfig::Lr2);
        assert!(SettingsEntryId::SRandomCorrection.is_play_setting());
    }

    #[test]
    fn freq_follows_extra_note_type_and_steps_semitones_within_one_octave() {
        let play = SettingsEntryId::ASSIST_NOTE_ENTRIES;
        let index = play.iter().position(|&entry| entry == SettingsEntryId::Freq);
        let index = index.expect("FREQ is a play entry");
        assert_eq!(play[index - 1], SettingsEntryId::AssistExtraNoteType);
        assert_eq!(play[index + 1], SettingsEntryId::FreqAudio);
        assert!(SettingsEntryId::Freq.is_play_setting());
        assert_eq!(SettingsEntryId::Freq.label(), "FREQ");
        assert_eq!(settings_adjust_step(SettingsEntryId::Freq), 1);

        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert_eq!(profile.play.freq_semitones, 0);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::Freq), "0 (100%)");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Freq, 3));
        assert_eq!(format_settings_value(&profile, SettingsEntryId::Freq), "+3 (119%)");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Freq, 20));
        assert_eq!(profile.play.freq_semitones, 12);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::Freq), "+12 (200%)");
        assert!(!adjust_settings_value(&mut profile, SettingsEntryId::Freq, 1));
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Freq, -30));
        assert_eq!(profile.play.freq_semitones, -12);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::Freq), "-12 (50%)");
        assert!(!adjust_settings_value(&mut profile, SettingsEntryId::Freq, -1));
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Freq, 1));
        assert_eq!(format_settings_value(&profile, SettingsEntryId::Freq), "-11 (53%)");
    }

    #[test]
    fn assist_entries_edit_individual_fields() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::AssistExpandJudge, 1));
        assert!(profile.play.assist.expand_judge);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::AssistScrollMode, 1));
        assert_eq!(profile.play.assist.scroll_mode, AssistScrollMode::Remove);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::AssistScrollRate, 5));
        assert!((profile.play.assist.scroll_rate - 0.55).abs() < f64::EPSILON);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::AssistScrollRate), "55%");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::AssistKeyPgreatRate, -5));
        assert_eq!(profile.play.assist.key_pgreat_rate, 395);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::AssistKeyPgreatRate), "395%");
    }

    #[test]
    fn auto_scratch_entry_switches_battle_and_battle_as_together() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert!(SettingsEntryId::ASSIST_ENTRIES.contains(&SettingsEntryId::AssistAutoScratch));
        assert_eq!(format_settings_value(&profile, SettingsEntryId::AssistAutoScratch), "OFF");

        profile.play.double_option = DoubleOptionConfig::Battle;
        let before = SettingsEntryId::AssistAutoScratch.capture(&profile);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::AssistAutoScratch, 1));
        assert!(profile.play.assist.auto_scratch);
        assert_eq!(profile.play.double_option, DoubleOptionConfig::BattleAutoScratch);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::AssistAutoScratch), "ON");
        // Cancelling restores both settings.
        before.restore(&mut profile);
        assert!(!profile.play.assist.auto_scratch);
        assert_eq!(profile.play.double_option, DoubleOptionConfig::Battle);

        // Other DP options are left alone.
        profile.play.double_option = DoubleOptionConfig::Flip;
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::AssistAutoScratch, 1));
        assert_eq!(profile.play.double_option, DoubleOptionConfig::Flip);
    }

    #[test]
    fn additional_scalar_settings_adjust_and_format() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::FastSlowDisplayScope, 1));
        assert_eq!(profile.judge.fast_slow_display_scope, FastSlowDisplayScope::ThresholdMs);
        assert!(adjust_settings_value(
            &mut profile,
            SettingsEntryId::FastSlowDisplayThresholdMs,
            5,
        ));
        assert_eq!(
            format_settings_value(&profile, SettingsEntryId::FastSlowDisplayThresholdMs),
            "5 ms"
        );

        // 新規profileのLIFTは既定でOFF。
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::LiftEnabled, 1));
        assert!(profile.lane.lift_enabled);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HispeedAutoAdjust, 1));
        assert!(!profile.lane.hispeed_auto_adjust);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::ShowFps, 1));
        assert!(!profile.ui.show_fps);

        let initial_locale = profile.ui.locale();
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Language, 1));
        assert_ne!(profile.ui.locale(), initial_locale);
        assert_eq!(
            format_settings_value(&profile, SettingsEntryId::Language),
            profile.ui.locale().native_name()
        );
    }

    #[test]
    fn cycle_ln_mode_policy_and_hispeed_mode() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::LnModePolicy), "AUTO(LN)");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::LnModePolicy, 1));
        // AUTO(CN) / AUTO(HCN) は飛ばして FORCE(LN) へ進む。
        assert_eq!(profile.play.ln_mode_policy, crate::ln_policy::LnPolicySetting::ForceLn);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::LnModePolicy, -1));
        assert_eq!(profile.play.ln_mode_policy, crate::ln_policy::LnPolicySetting::AutoLn);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::LnModePolicy, -1));
        assert_eq!(profile.play.ln_mode_policy, crate::ln_policy::LnPolicySetting::ForceHcn);

        assert_eq!(
            format_settings_value(&profile, SettingsEntryId::HispeedMode),
            "CLASSIC+FLOATING"
        );
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HispeedMode, 1));
        assert_eq!(profile.lane.hispeed_config(), HispeedConfigPreset::Lr2);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::HispeedMode), "LR2");
        assert_eq!(profile.lane.base_hispeed, BaseHispeedConfig::Lr2);
        assert_eq!(profile.lane.floating_policy, FloatingPolicyConfig::Disabled);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::HispeedMode, 1));
        assert_eq!(profile.lane.hispeed_config(), HispeedConfigPreset::Normal);
    }

    #[test]
    fn hispeed_config_order_matches_skin_index_and_parts() {
        for (position, preset) in HispeedConfigPreset::ORDER.into_iter().enumerate() {
            assert_eq!(preset.index(), position as i32);
            let (base, floating) = preset.parts();
            assert_eq!(HispeedConfigPreset::from_parts(base, floating), preset);
        }
        // LR2はFloatingを持たない。
        assert_eq!(
            HispeedConfigPreset::from_parts(BaseHispeedConfig::Lr2, FloatingPolicyConfig::Toggle),
            HispeedConfigPreset::Lr2
        );
        assert!(HispeedConfigPreset::Lr2.supports_classic());
        assert!(!HispeedConfigPreset::Lr2.supports_floating());
    }

    #[test]
    fn ghost_targets_cycle_through_off_target_my_best_and_the_target_list() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::Ghost2Target), "OFF");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Ghost2Target, 1));
        assert_eq!(profile.play.ghost2_target, GhostTargetConfig::Target);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Ghost2Target, 1));
        assert_eq!(format_settings_value(&profile, SettingsEntryId::Ghost2Target), "MY BEST");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Ghost2Target, 1));
        assert_eq!(format_settings_value(&profile, SettingsEntryId::Ghost2Target), "RANK_A");
        // Ghost 3 is independent of ghost 2 and wraps around backwards.
        assert_eq!(profile.play.ghost3_target, GhostTargetConfig::Off);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Ghost3Target, -1));
        assert_eq!(format_settings_value(&profile, SettingsEntryId::Ghost3Target), "RIVAL NEXT");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Ghost3Target, 1));
        assert_eq!(profile.play.ghost3_target, GhostTargetConfig::Off);
        assert!(SettingsEntryId::PLAY_ENTRIES.contains(&SettingsEntryId::Ghost3Target));
    }

    #[test]
    fn adjust_green_number_misslayer_and_analog_settings() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        profile.lane.target_green_number = 5_995;
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::TargetGreenNumber, 10));
        assert_eq!(profile.lane.target_green_number, 6_000);
        assert_eq!(
            format_settings_value(&profile, SettingsEntryId::NoteDisplayDurationMs),
            "10000 ms"
        );

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::NoteDisplayDurationMs, -10,));
        assert_eq!(profile.lane.target_green_number, 5_994);
        assert_eq!(
            format_settings_value(&profile, SettingsEntryId::NoteDisplayDurationMs),
            "9990 ms"
        );
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Constant, 1));
        assert!(profile.lane.constant_enabled);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::GuideSe, 1));
        assert!(profile.play.guide_se);
        assert!(SettingsEntryId::PLAY_ENTRIES.contains(&SettingsEntryId::ChartReplicationMode));
        assert_eq!(
            format_settings_value(&profile, SettingsEntryId::ChartReplicationMode),
            "RIVALCHART"
        );
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::ChartReplicationMode, 1));
        assert_eq!(
            format_settings_value(&profile, SettingsEntryId::ChartReplicationMode),
            "RIVALCHART MIRROR"
        );
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::ChartReplicationMode, -1));
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::ChartReplicationMode, -1));
        assert_eq!(format_settings_value(&profile, SettingsEntryId::ChartReplicationMode), "NONE");
        // NONE wraps backward to RIVALOPTION and forward again to NONE, like skin event 344.
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::ChartReplicationMode, -1));
        assert_eq!(profile.rival.chart_replication_mode, ChartReplicationModeConfig::RivalOption);
        assert_eq!(
            format_settings_value(&profile, SettingsEntryId::ChartReplicationMode),
            "RIVALOPTION"
        );
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::ChartReplicationMode, 1));
        assert_eq!(profile.rival.chart_replication_mode, ChartReplicationModeConfig::None);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::NoteRetention), "OFF");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::NoteRetention, 1));
        assert!(profile.play.note_retention);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::NoteRetention), "ON");
        assert!(profile.play.ready_first_notes, "READY FIRST NOTES defaults to ON");
        assert_eq!(format_settings_value(&profile, SettingsEntryId::ReadyFirstNotes), "ON");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::ReadyFirstNotes, 1));
        assert!(!profile.play.ready_first_notes);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::ReadyFirstNotes), "OFF");
        assert!(profile.play.one_bass_input, "ONE BASS defaults to ON");
        assert_eq!(format_settings_value(&profile, SettingsEntryId::OneBassInput), "ON");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::OneBassInput, 1));
        assert!(!profile.play.one_bass_input);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::OneBassInput), "OFF");

        profile.play.misslayer_duration_ms = 4_980;
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::MisslayerDurationMs, 50));
        assert_eq!(profile.play.misslayer_duration_ms, 5_000);

        assert!(adjust_settings_value(
            &mut profile,
            SettingsEntryId::AnalogScratchSensitivity1P,
            1,
        ));
        assert!((profile.input.gamepad1.analog_scratch_sensitivity - 1.1).abs() < f32::EPSILON);

        let scale = SettingsEntryId::AnalogScratchRotationScale1P;
        assert_eq!(format_settings_value(&profile, scale), "1.00");
        assert!(adjust_settings_value(&mut profile, scale, -1));
        assert_eq!(format_settings_value(&profile, scale), "0.99");
        assert!(adjust_settings_value(&mut profile, scale, 9999));
        assert_eq!(format_settings_value(&profile, scale), "10.00");
        assert_eq!(profile.input.gamepad2.analog_scratch_rotation_scale, 1.);
        profile.input.gamepad1.analog_scratch_threshold = 995;
        assert!(
            adjust_settings_value(&mut profile, SettingsEntryId::AnalogScratchThreshold1P, 10,)
        );
        assert_eq!(profile.input.gamepad1.analog_scratch_threshold, 1_000);
        assert_eq!(
            format_settings_value(&profile, SettingsEntryId::AnalogScratchThreshold1P),
            "1000 ticks"
        );

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::AnalogScratch2P, 1));
        assert!(!profile.input.gamepad2.analog_scratch);

        for id in
            [SettingsEntryId::KeyboardReleaseBounceMs, SettingsEntryId::ControllerReleaseBounceMs]
        {
            assert!(adjust_settings_value(&mut profile, id, 99));
            assert_eq!(format_settings_value(&profile, id), "99 ms");
            assert!(adjust_settings_value(&mut profile, id, 1));
            assert!(!adjust_settings_value(&mut profile, id, 1));
            assert_eq!(format_settings_value(&profile, id), "100 ms");
        }
        assert_eq!(profile.input.keyboard_release_bounce_ms, 100);
        assert_eq!(profile.input.controller_release_bounce_ms, 100);
    }

    #[test]
    fn cycle_input_and_replay_settings() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::SelectInputMode), "7K/14K");
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::SelectInputMode, 1));
        assert_eq!(
            profile.input.select_input_mode,
            crate::config::profile_config::SelectInputModeConfig::Key9
        );

        assert!(profile.replay.auto_save);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::ReplayAutoSave, 1));
        assert!(!profile.replay.auto_save);

        assert_eq!(
            format_settings_value(&profile, SettingsEntryId::ReplaySlot2Rule),
            "SCORE UPDATE"
        );
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::ReplaySlot2Rule, 1));
        assert_eq!(
            profile.replay.slot_rules[1],
            crate::config::profile_config::ReplaySlotRule::BpUpdate
        );
    }

    #[test]
    fn random_mix_settings_use_lr2_ranges_and_labels() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::RandomMixTargetLevel), "OFF");
        assert_eq!(
            format_settings_value(&profile, SettingsEntryId::RandomMixBpmRange),
            "+- 10 BPM"
        );
        assert_eq!(format_settings_value(&profile, SettingsEntryId::RandomMixStages), "5 STAGE");

        assert_eq!(settings_adjust_step(SettingsEntryId::RandomMixMaxBpm), 10);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::RandomMixTargetLevel, 120,));
        assert_eq!(profile.select.random_mix.target_level, 99);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::RandomMixMaxBpm, 1_000,));
        assert_eq!(profile.select.random_mix.max_bpm, 990);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::RandomMixStages, -5,));
        assert_eq!(format_settings_value(&profile, SettingsEntryId::RandomMixStages), "RANDOM");
    }

    #[test]
    fn difficulty_table_level_display_cycles_between_table_and_chart() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert_eq!(
            format_settings_value(&profile, SettingsEntryId::DifficultyTableLevelDisplay),
            "TABLE LEVEL"
        );

        assert!(adjust_settings_value(
            &mut profile,
            SettingsEntryId::DifficultyTableLevelDisplay,
            1,
        ));
        assert_eq!(
            profile.select.difficulty_table_level_display,
            DifficultyTableLevelDisplay::Chart
        );
        assert_eq!(
            format_settings_value(&profile, SettingsEntryId::DifficultyTableLevelDisplay),
            "CHART LEVEL"
        );
    }

    #[test]
    fn eight_key_hispeed_direction_rows_toggle_independently() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::Hispeed8Key1), "UP");
        assert_eq!(format_settings_value(&profile, SettingsEntryId::Hispeed8Key2), "DOWN");

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Hispeed8Key1, 1));
        assert_eq!(format_settings_value(&profile, SettingsEntryId::Hispeed8Key1), "DOWN");
        assert_eq!(format_settings_value(&profile, SettingsEntryId::Hispeed8Key2), "DOWN");
        assert_eq!(
            profile.input.play[KeyMode::K8.play_map_key()].hispeed.get(&LaneConfig::Key1),
            Some(&HispeedDirectionConfig::Down),
        );

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::Hispeed8Key1, -1));
        assert!(profile.input.play[KeyMode::K8.play_map_key()].hispeed.is_empty());
    }

    #[test]
    fn ui_scale_cycles_through_the_menu_choices() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        profile.ui.scale_percent = 200;
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::UiScale, 1));
        assert_eq!(profile.ui.scale_percent, 100);
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::UiScale, -1));
        assert_eq!(profile.ui.scale_percent, 200);
        profile.ui.scale_percent = 110;
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::UiScale, 1));
        assert_eq!(profile.ui.scale_percent, 125);
        profile.ui.scale_percent = 110;
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::UiScale, -1));
        assert_eq!(profile.ui.scale_percent, 100);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::UiScale), "100%");
    }

    #[test]
    fn auto_keysound_entries_toggle_their_own_flag() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        let before = profile.audio_mix.clone();
        assert!(adjust_settings_value(&mut profile, SettingsEntryId::AutoKeysoundMine, 1));
        assert_eq!(profile.audio_mix.auto_keysound_mine, !before.auto_keysound_mine);
        assert_eq!(profile.audio_mix.auto_keysound, before.auto_keysound);
        assert_eq!(profile.audio_mix.auto_keysound_fallback, before.auto_keysound_fallback);
    }

    #[test]
    fn play_exit_hold_ms_steps_by_1ms_from_zero_to_max() {
        let mut profile = ProfileConfig::new_default("default", "Default", 0);
        let step = settings_adjust_step(SettingsEntryId::PlayExitHoldMs);
        assert_eq!(step, 1);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::PlayExitHoldMs), "300 ms");

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::PlayExitHoldMs, -step));
        assert_eq!(profile.play.play_exit_hold_ms, 299);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::PlayExitHoldMs), "299 ms");

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::PlayExitHoldMs, -1_000));
        assert_eq!(profile.play.play_exit_hold_ms, PLAY_EXIT_HOLD_MIN_MS);
        assert_eq!(profile.play.play_exit_hold_ms, 0);
        assert_eq!(format_settings_value(&profile, SettingsEntryId::PlayExitHoldMs), "0 ms");
        assert!(!adjust_settings_value(&mut profile, SettingsEntryId::PlayExitHoldMs, -step));

        assert!(adjust_settings_value(&mut profile, SettingsEntryId::PlayExitHoldMs, step));
        assert_eq!(profile.play.play_exit_hold_ms, 1);

        profile.play.play_exit_hold_ms = PLAY_EXIT_HOLD_MAX_MS;
        assert!(!adjust_settings_value(&mut profile, SettingsEntryId::PlayExitHoldMs, step));
        assert_eq!(profile.play.play_exit_hold_ms, PLAY_EXIT_HOLD_MAX_MS);
    }
}
