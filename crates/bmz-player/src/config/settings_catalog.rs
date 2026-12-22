//! 設定項目のカタログ（段階2: データだけ）。
//!
//! 設定画面再編（Issue #132）の土台です。registry の全項目を、タブ・見出し・保存先・
//! 表示する面（BMZ メニュー / 選曲の設定フォルダ）に割り当てます。UI はこのカタログをまだ使いません。
//! 保存先のキーとファイル形式は変えません。
//!
//! registry に載らない項目（曲フォルダ・難易度表・IR・データ移行などのカスタム項目）は、
//! 段階4でこのカタログに見出しの位置だけ登録します。

use super::app_settings_registry::AppSettingsEntryId;
use super::settings_registry::SettingsEntryId;

/// 設定画面のタブ（oraja の分け方にそろえた9タブ。Issue #209）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    Play,
    Video,
    Audio,
    Input,
    Songs,
    Select,
    Ir,
    Integrations,
    System,
}

impl SettingsTab {
    /// BMZ メニューの左の列に並べる順。
    pub const ALL: [Self; 9] = [
        Self::Play,
        Self::Video,
        Self::Audio,
        Self::Input,
        Self::Songs,
        Self::Select,
        Self::Ir,
        Self::Integrations,
        Self::System,
    ];

    /// 設定フォルダの経路などに使う短い名前。
    pub const fn key(self) -> &'static str {
        match self {
            Self::Play => "play",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Input => "input",
            Self::Songs => "songs",
            Self::Select => "select",
            Self::Ir => "ir",
            Self::Integrations => "integrations",
            Self::System => "system",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.key() == key)
    }

    /// タブ名の Fluent キー（BMZ メニューの左の列と見出し）。
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Play => "settings-tab-play",
            Self::Video => "settings-tab-video",
            Self::Audio => "settings-tab-audio",
            Self::Input => "settings-tab-input",
            Self::Songs => "settings-tab-songs",
            Self::Select => "settings-tab-select",
            Self::Ir => "settings-tab-ir",
            Self::Integrations => "settings-tab-integrations",
            Self::System => "settings-tab-system",
        }
    }
}

/// 項目の保存先。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsScope {
    /// `profile.toml`（プロファイルごと）。
    Profile,
    /// `config.toml`（本体共通）。
    App,
}

impl SettingsScope {
    /// 保存先の印の Fluent キー。BMZ メニューの見出しと設定フォルダが同じキーを使う。
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Profile => "settings-scope-profile",
            Self::App => "settings-scope-app",
        }
    }
}

/// タブの下の見出し。保存先は見出しごとに1つです。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsHeading {
    Judge,
    Gauge,
    Layout,
    HispeedLane,
    Assist,
    InPlay,
    Replay,
    Volume,
    AudioOutput,
    Window,
    Rendering,
    Bga,
    LanguageUi,
    InputDevices,
    SelectInput,
    AnalogScratch,
    LaneCoverControl,
    Chatter,
    SelectSongs,
    Rivals,
    SelectBehavior,
}

impl SettingsHeading {
    pub const ALL: &'static [Self] = &[
        Self::Judge,
        Self::Gauge,
        Self::Layout,
        Self::HispeedLane,
        Self::Assist,
        Self::InPlay,
        Self::Replay,
        Self::Volume,
        Self::AudioOutput,
        Self::Window,
        Self::Rendering,
        Self::Bga,
        Self::LanguageUi,
        Self::InputDevices,
        Self::SelectInput,
        Self::AnalogScratch,
        Self::LaneCoverControl,
        Self::Chatter,
        Self::SelectSongs,
        Self::Rivals,
        Self::SelectBehavior,
    ];

    /// 設定フォルダの経路などに使う短い名前。
    pub const fn key(self) -> &'static str {
        match self {
            Self::Judge => "judge",
            Self::Gauge => "gauge",
            Self::Layout => "layout",
            Self::HispeedLane => "hispeed-lane",
            Self::Assist => "assist",
            Self::InPlay => "in-play",
            Self::Replay => "replay",
            Self::Volume => "volume",
            Self::AudioOutput => "audio-output",
            Self::Window => "window",
            Self::Rendering => "rendering",
            Self::Bga => "bga",
            Self::LanguageUi => "language-ui",
            Self::InputDevices => "input-devices",
            Self::SelectInput => "select-input",
            Self::AnalogScratch => "analog-scratch",
            Self::LaneCoverControl => "lane-cover-control",
            Self::Chatter => "chatter",
            Self::SelectSongs => "select-songs",
            Self::Rivals => "rivals",
            Self::SelectBehavior => "select-behavior",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|heading| heading.key() == key)
    }

    /// 見出し名の Fluent キー。BMZ メニューの見出しに使う。
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Judge => "settings-heading-judge",
            Self::Gauge => "settings-heading-gauge",
            Self::Layout => "settings-heading-layout",
            Self::HispeedLane => "settings-heading-hispeed-lane",
            Self::Assist => "settings-heading-assist",
            Self::InPlay => "settings-heading-in-play",
            Self::Replay => "settings-heading-replay",
            Self::Volume => "settings-heading-volume",
            Self::AudioOutput => "settings-heading-audio-output",
            Self::Window => "settings-heading-window",
            Self::Rendering => "settings-heading-rendering",
            Self::Bga => "settings-heading-bga",
            Self::LanguageUi => "settings-heading-language-ui",
            Self::InputDevices => "settings-heading-input-devices",
            Self::SelectInput => "settings-heading-select-input",
            Self::AnalogScratch => "settings-heading-analog-scratch",
            Self::LaneCoverControl => "settings-heading-lane-cover-control",
            Self::Chatter => "settings-heading-chatter",
            Self::SelectSongs => "settings-heading-select-songs",
            Self::Rivals => "settings-heading-rivals",
            Self::SelectBehavior => "settings-heading-select-behavior",
        }
    }

    pub const fn tab(self) -> SettingsTab {
        match self {
            Self::Judge
            | Self::Gauge
            | Self::Layout
            | Self::HispeedLane
            | Self::Assist
            | Self::InPlay
            | Self::Replay => SettingsTab::Play,
            Self::Window | Self::Rendering | Self::Bga | Self::LanguageUi => SettingsTab::Video,
            Self::Volume | Self::AudioOutput => SettingsTab::Audio,
            Self::InputDevices
            | Self::SelectInput
            | Self::AnalogScratch
            | Self::LaneCoverControl
            | Self::Chatter => SettingsTab::Input,
            Self::SelectSongs | Self::Rivals | Self::SelectBehavior => SettingsTab::Select,
        }
    }

    pub const fn scope(self) -> SettingsScope {
        match self {
            Self::AudioOutput
            | Self::Window
            | Self::Rendering
            | Self::InputDevices
            | Self::SelectBehavior => SettingsScope::App,
            _ => SettingsScope::Profile,
        }
    }
}

/// カタログが指す registry 項目。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CatalogId {
    Profile(SettingsEntryId),
    App(AppSettingsEntryId),
}

impl CatalogId {
    pub fn label(self) -> &'static str {
        match self {
            Self::Profile(id) => id.label(),
            Self::App(id) => id.label(),
        }
    }

    pub fn description_key(self) -> &'static str {
        match self {
            Self::Profile(id) => id.description_key(),
            Self::App(id) => id.description_key(),
        }
    }
}

/// 項目の定義。`menu` / `folder` は、その面に項目が出るかどうかです。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogEntry {
    pub id: CatalogId,
    pub heading: SettingsHeading,
    /// BMZ メニュー（F1）に出るか。
    pub menu: bool,
    /// 選曲の設定フォルダに出るか。
    pub folder: bool,
}

impl CatalogEntry {
    pub const fn tab(&self) -> SettingsTab {
        self.heading.tab()
    }

    pub const fn scope(&self) -> SettingsScope {
        self.heading.scope()
    }
}

const fn profile(id: SettingsEntryId, heading: SettingsHeading, menu: bool) -> CatalogEntry {
    CatalogEntry { id: CatalogId::Profile(id), heading, menu, folder: true }
}

const fn app(id: AppSettingsEntryId, heading: SettingsHeading, menu: bool) -> CatalogEntry {
    CatalogEntry { id: CatalogId::App(id), heading, menu, folder: true }
}

/// registry の全項目の定義。並びは見出し内の表示順（現行のフォルダの並びに近い順）です。
///
/// 旧単一行の `SettingsEntryId::Assist`（LEGACY NOTE だけを切り替える）は、
/// どの面にも出さないため意図的に含めません。
pub const CATALOG: &[CatalogEntry] = &[
    profile(SettingsEntryId::RuleMode, SettingsHeading::Judge, true),
    profile(SettingsEntryId::JudgeAlgorithm, SettingsHeading::Judge, true),
    profile(SettingsEntryId::InputOffsetMs, SettingsHeading::Judge, true),
    profile(SettingsEntryId::VisualOffsetMs, SettingsHeading::Judge, true),
    profile(SettingsEntryId::VisualOffsetAutoAdjust, SettingsHeading::Judge, true),
    profile(SettingsEntryId::VisualOffsetAutoAdjustRestore, SettingsHeading::Judge, true),
    profile(SettingsEntryId::FastSlowDisplayScope, SettingsHeading::Judge, true),
    profile(SettingsEntryId::FastSlowDisplayThresholdMs, SettingsHeading::Judge, true),
    profile(SettingsEntryId::Gauge, SettingsHeading::Gauge, true),
    profile(SettingsEntryId::GaugeAutoShift, SettingsHeading::Gauge, true),
    profile(SettingsEntryId::BottomShiftableGauge, SettingsHeading::Gauge, true),
    profile(SettingsEntryId::Random, SettingsHeading::Layout, true),
    profile(SettingsEntryId::Random2, SettingsHeading::Layout, true),
    profile(SettingsEntryId::DoubleOption, SettingsHeading::Layout, true),
    profile(SettingsEntryId::HsFix, SettingsHeading::Layout, true),
    profile(SettingsEntryId::SRandomCorrection, SettingsHeading::Layout, true),
    profile(SettingsEntryId::KeyModeConversion, SettingsHeading::Layout, true),
    profile(SettingsEntryId::HRandomThresholdBpm, SettingsHeading::Layout, true),
    profile(SettingsEntryId::SevenToNinePattern, SettingsHeading::Layout, true),
    profile(SettingsEntryId::SevenToNineType, SettingsHeading::Layout, true),
    profile(SettingsEntryId::SevenToNineRuleMode, SettingsHeading::Layout, true),
    profile(SettingsEntryId::LnModePolicy, SettingsHeading::Layout, true),
    profile(SettingsEntryId::Target, SettingsHeading::Layout, true),
    profile(SettingsEntryId::Ghost2Target, SettingsHeading::Layout, true),
    profile(SettingsEntryId::Ghost3Target, SettingsHeading::Layout, true),
    profile(SettingsEntryId::ChartReplicationMode, SettingsHeading::Rivals, true),
    profile(SettingsEntryId::SessionMode, SettingsHeading::Layout, true),
    profile(SettingsEntryId::HispeedMode, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::NormalHispeedLevel, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::Hispeed, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::ClassicHispeedStep, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::FloatingHispeedStep, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::HispeedChangeType, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::HispeedChangeRatio, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::TargetGreenNumber, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::NoteDisplayDurationMs, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::HispeedAutoAdjust, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::SuddenEnabled, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::Sudden, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::LiftEnabled, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::Lift, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::HiddenEnabled, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::Hidden, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::Constant, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::ConstantFadeMs, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::HispeedTransitionMs, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::InvertE2KeyGreenNumber, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::Hispeed8Key1, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::Hispeed8Key2, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::Hispeed8Key3, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::Hispeed8Key4, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::Hispeed8Key5, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::Hispeed8Key6, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::Hispeed8Key7, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::Hispeed8Key8, SettingsHeading::HispeedLane, true),
    profile(SettingsEntryId::AssistExpandJudge, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistJudgeArea, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistMarkNote, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistBpmGuide, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistScrollMode, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistLongNoteMode, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistMineMode, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistAutoScratch, SettingsHeading::Assist, true),
    profile(SettingsEntryId::HideAutoScratchNotes, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistScrollSection, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistScrollRate, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistLongNoteRate, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistExtraNoteDepth, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistExtraNoteScratch, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistExtraNoteType, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistKeyPgreatRate, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistKeyGreatRate, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistKeyGoodRate, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistScratchPgreatRate, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistScratchGreatRate, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistScratchGoodRate, SettingsHeading::Assist, true),
    profile(SettingsEntryId::AssistLongNoteMarginRate, SettingsHeading::Assist, true),
    profile(SettingsEntryId::WaitAllNotesResult, SettingsHeading::InPlay, true),
    profile(SettingsEntryId::PlayKeysoundOnMiss, SettingsHeading::InPlay, true),
    profile(SettingsEntryId::EndPlayAtLastNote, SettingsHeading::InPlay, true),
    profile(SettingsEntryId::NoteRetention, SettingsHeading::InPlay, true),
    profile(SettingsEntryId::ReadyFirstNotes, SettingsHeading::InPlay, true),
    profile(SettingsEntryId::OneBassInput, SettingsHeading::InPlay, true),
    profile(SettingsEntryId::ShowLnTailCap, SettingsHeading::InPlay, true),
    profile(SettingsEntryId::GuideSe, SettingsHeading::InPlay, true),
    profile(SettingsEntryId::ShowHiddenNotes, SettingsHeading::InPlay, true),
    profile(SettingsEntryId::PlayExitHoldMs, SettingsHeading::InPlay, true),
    profile(SettingsEntryId::PlaybackSeekControls, SettingsHeading::InPlay, true),
    profile(SettingsEntryId::PreStartE3QuickRetry, SettingsHeading::InPlay, true),
    profile(SettingsEntryId::Freq, SettingsHeading::InPlay, true),
    profile(SettingsEntryId::FreqAudio, SettingsHeading::InPlay, true),
    profile(SettingsEntryId::ReplayAutoSave, SettingsHeading::Replay, true),
    profile(SettingsEntryId::ReplaySlot1Rule, SettingsHeading::Replay, true),
    profile(SettingsEntryId::ReplaySlot2Rule, SettingsHeading::Replay, true),
    profile(SettingsEntryId::ReplaySlot3Rule, SettingsHeading::Replay, true),
    profile(SettingsEntryId::ReplaySlot4Rule, SettingsHeading::Replay, true),
    profile(SettingsEntryId::NormalizeChartVolume, SettingsHeading::Volume, true),
    profile(SettingsEntryId::NormalizeSystemBgmVolume, SettingsHeading::Volume, true),
    profile(SettingsEntryId::MasterVolume, SettingsHeading::Volume, true),
    profile(SettingsEntryId::KeyVolume, SettingsHeading::Volume, true),
    profile(SettingsEntryId::BgmVolume, SettingsHeading::Volume, true),
    profile(SettingsEntryId::PreviewVolume, SettingsHeading::Volume, true),
    profile(SettingsEntryId::SystemBgmVolume, SettingsHeading::Volume, true),
    profile(SettingsEntryId::SystemSeVolume, SettingsHeading::Volume, true),
    profile(SettingsEntryId::AutoKeysound, SettingsHeading::Volume, true),
    profile(SettingsEntryId::AutoKeysoundFallback, SettingsHeading::Volume, true),
    profile(SettingsEntryId::AutoKeysoundMine, SettingsHeading::Volume, true),
    profile(SettingsEntryId::BgaMode, SettingsHeading::Bga, true),
    profile(SettingsEntryId::BgaExpand, SettingsHeading::Bga, true),
    profile(SettingsEntryId::BgaCropBlackBars, SettingsHeading::Bga, true),
    profile(SettingsEntryId::MisslayerDurationMs, SettingsHeading::Bga, true),
    profile(SettingsEntryId::HideMisslayerOnGood, SettingsHeading::Bga, true),
    profile(SettingsEntryId::Language, SettingsHeading::LanguageUi, true),
    profile(SettingsEntryId::ShowFps, SettingsHeading::LanguageUi, true),
    profile(SettingsEntryId::UiScale, SettingsHeading::LanguageUi, true),
    profile(SettingsEntryId::SelectInputMode, SettingsHeading::SelectInput, true),
    profile(SettingsEntryId::SeparateNumpad, SettingsHeading::SelectInput, true),
    profile(SettingsEntryId::AnalogScratch1P, SettingsHeading::AnalogScratch, true),
    profile(SettingsEntryId::AnalogScratchSensitivity1P, SettingsHeading::AnalogScratch, true),
    profile(SettingsEntryId::AnalogScratchThreshold1P, SettingsHeading::AnalogScratch, true),
    profile(SettingsEntryId::AnalogScratchRotationScale1P, SettingsHeading::AnalogScratch, true),
    profile(SettingsEntryId::AnalogScratch2P, SettingsHeading::AnalogScratch, true),
    profile(SettingsEntryId::AnalogScratchSensitivity2P, SettingsHeading::AnalogScratch, true),
    profile(SettingsEntryId::AnalogScratchThreshold2P, SettingsHeading::AnalogScratch, true),
    profile(SettingsEntryId::AnalogScratchRotationScale2P, SettingsHeading::AnalogScratch, true),
    profile(SettingsEntryId::MouseScratch, SettingsHeading::AnalogScratch, true),
    profile(SettingsEntryId::MouseScratchDistance, SettingsHeading::AnalogScratch, true),
    profile(SettingsEntryId::MouseScratchStopMs, SettingsHeading::AnalogScratch, true),
    profile(SettingsEntryId::LaneCoverStep, SettingsHeading::LaneCoverControl, true),
    profile(SettingsEntryId::LaneCoverHoldDelayMs, SettingsHeading::LaneCoverControl, true),
    profile(SettingsEntryId::LaneCoverHoldStep, SettingsHeading::LaneCoverControl, true),
    profile(SettingsEntryId::LaneCoverWheelStep, SettingsHeading::LaneCoverControl, true),
    profile(SettingsEntryId::KeyboardReleaseBounceMs, SettingsHeading::Chatter, true),
    profile(SettingsEntryId::ControllerReleaseBounceMs, SettingsHeading::Chatter, true),
    profile(SettingsEntryId::DifficultyTableLevelDisplay, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::SelectDifficultyDisplay, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::SelectStartButtonAction, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::SelectSelectButtonAction, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::SelectExitHoldMs, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::SelectRandomSelect, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::SelectRandomNoPlay, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::SelectRandomFailed, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::SelectRandomNotEasy, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::SelectRandomNotClear, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::SelectRandomNotHard, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::SelectRandomNotExHard, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::SelectRandomNotFullCombo, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::RandomMixTargetLevel, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::RandomMixMaxLevel, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::RandomMixMinLevel, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::RandomMixBpmRange, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::RandomMixMaxBpm, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::RandomMixMinBpm, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::RandomMixStages, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::SongPreviewMode, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::AnalogTicksPerScroll, SettingsHeading::SelectSongs, true),
    profile(SettingsEntryId::AnalogScrollEnabled, SettingsHeading::SelectSongs, true),
    app(AppSettingsEntryId::AudioBackend, SettingsHeading::AudioOutput, true),
    app(AppSettingsEntryId::AudioOutputMode, SettingsHeading::AudioOutput, true),
    app(AppSettingsEntryId::AudioSampleRate, SettingsHeading::AudioOutput, true),
    app(AppSettingsEntryId::AudioBufferMode, SettingsHeading::AudioOutput, true),
    app(AppSettingsEntryId::AudioBufferSize, SettingsHeading::AudioOutput, true),
    app(AppSettingsEntryId::AudioOutputDevice, SettingsHeading::AudioOutput, true),
    app(AppSettingsEntryId::AudioAsioDriver, SettingsHeading::AudioOutput, true),
    app(AppSettingsEntryId::AudioOutputChannelPair, SettingsHeading::AudioOutput, true),
    app(AppSettingsEntryId::VideoWindowMode, SettingsHeading::Window, true),
    app(AppSettingsEntryId::VideoWidth, SettingsHeading::Window, true),
    app(AppSettingsEntryId::VideoHeight, SettingsHeading::Window, true),
    app(AppSettingsEntryId::VideoInternalResolution, SettingsHeading::Window, true),
    app(AppSettingsEntryId::VideoMonitor, SettingsHeading::Window, true),
    app(AppSettingsEntryId::VideoVsyncMode, SettingsHeading::Rendering, true),
    app(AppSettingsEntryId::VideoFrameLatencyMode, SettingsHeading::Rendering, true),
    app(AppSettingsEntryId::VideoTargetFps, SettingsHeading::Rendering, true),
    app(AppSettingsEntryId::VideoBackgroundFps, SettingsHeading::Rendering, true),
    app(AppSettingsEntryId::VideoPrepareFps, SettingsHeading::Rendering, true),
    app(AppSettingsEntryId::VideoPresentLatencyCompensation, SettingsHeading::Rendering, true),
    app(AppSettingsEntryId::VideoRenderer, SettingsHeading::Rendering, true),
    app(AppSettingsEntryId::InputKeyboardEnabled, SettingsHeading::InputDevices, true),
    app(AppSettingsEntryId::InputAcceptUnfocused, SettingsHeading::InputDevices, true),
    app(AppSettingsEntryId::MidiEnabled, SettingsHeading::InputDevices, true),
    app(AppSettingsEntryId::MidiPort, SettingsHeading::InputDevices, true),
    app(AppSettingsEntryId::MidiChannel, SettingsHeading::InputDevices, true),
    app(AppSettingsEntryId::InputKeyboardBackend, SettingsHeading::InputDevices, true),
    app(AppSettingsEntryId::InputGamepadBackend, SettingsHeading::InputDevices, true),
    app(AppSettingsEntryId::SelectExperimentalDetailOptions, SettingsHeading::SelectBehavior, true),
    app(AppSettingsEntryId::SelectScrollDurationLow, SettingsHeading::SelectBehavior, true),
    app(AppSettingsEntryId::SelectScrollDurationHigh, SettingsHeading::SelectBehavior, true),
    app(AppSettingsEntryId::SelectMaxSearchResults, SettingsHeading::SelectBehavior, true),
];

/// フォルダだけにあり、BMZ メニューのウィジェットが無い項目（意図した差）。
/// 段階5で全項目を BMZ メニューにも出したため、今は空。意図した差を足すときはここで一覧にする。
pub fn folder_only_entries() -> impl Iterator<Item = &'static CatalogEntry> {
    CATALOG.iter().filter(|entry| entry.folder && !entry.menu)
}

pub fn entries_under(heading: SettingsHeading) -> impl Iterator<Item = &'static CatalogEntry> {
    CATALOG.iter().filter(move |entry| entry.heading == heading)
}

#[cfg(test)]
mod tests;
