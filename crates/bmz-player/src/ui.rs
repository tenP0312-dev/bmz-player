//! 本体設定 / スキン設定 / デバッグ表示のための egui レイヤ。
//!
//! `egui::Context` と winit 連携状態 (`egui_winit::State`) を所有し、毎フレーム
//! UI を構築して描画プリミティブ (`EguiFrame`) を生成する。bmz-render はその
//! プリミティブをゲーム / スキン描画の上にペイントするだけにする。

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(target_os = "windows")]
use std::process::Command;

use bmz_core::input::InputDeviceKind;
use bmz_core::lane::KeyMode;
use bmz_gameplay::input::backend::{DeviceId, PhysicalControl};
use bmz_gameplay::rule::RuleMode;
use bmz_render::skin::{
    NotesOffsetCenter, SkinDocument, SkinFilepathDef, SkinNumberDef, SkinNumericConfig,
    SkinOffsetDef, SkinPropertyDef, SkinPropertyLabels,
};
use bmz_render::skin_offset::SKIN_OFFSET_BAR_LINE;
use bmz_render::ui::EguiFrame;
use egui::{NumExt, ViewportId};
use winit::event::WindowEvent;
use winit::window::Window;

use crate::config::app_config::{
    AppConfig, AudioBackend, AudioBufferSizeMode, AudioOutputMode, AudioSampleRateMode,
    DifficultyTableSource, FrameLatencyModeConfig, GamepadBackendKind, InputBackendKind,
    InternalResolutionModeConfig, LogLevel, ObsRecordingMode, PathEntry, RendererBackend,
    UpdateChannelConfig, VsyncModeConfig, WindowMode,
};
use crate::config::app_settings_registry::AppSettingsEntryId;
use crate::config::key_config::{CaptureRejection, CapturedKey, KeyButton};
use crate::config::play::{TARGET_GREEN_NUMBER_MAX, TARGET_GREEN_NUMBER_MIN};
use crate::config::profile_config::IrProviderRoleConfig;
use crate::config::profile_config::{
    AssistLongNoteMode, AssistMineMode, AssistScrollMode, BgaExpandConfig, BgaModeConfig,
    BottomShiftableGaugeConfig, CLASSIC_HISPEED_STEP_MIN, DifficultyDisplay,
    DifficultyTableLevelDisplay, DoubleOptionConfig, FLOATING_HISPEED_STEP_MIN,
    FastSlowDisplayScope, GaugeAutoShiftConfig, GaugeTypeConfig, GhostTargetConfig,
    HISPEED_CHANGE_RATIO_MAX, HISPEED_CHANGE_RATIO_MIN, HISPEED_CHANGE_RATIO_UNIT,
    HISPEED_STEP_MAX, HispeedChangeTypeConfig, HispeedConfigPreset, HsFixConfig, IrConfig,
    IrCredentialStoreConfig, IrProviderConfig, IrSendPolicyConfig, JudgeAlgorithmConfig,
    ProfileConfig, RELEASE_BOUNCE_MS_MAX, RandomOptionConfig, ReplaySlotRule, SelectButtonAction,
    SkinConfig, SkinHistoryEntryConfig, SkinOffsetConfig, SkinSlot, TargetOptionConfig,
    normalize_classic_hispeed_step, normalized_ir_base_url,
};
use crate::config::settings_catalog::SettingsHeading;
use crate::config::settings_registry::SettingsEntryId;
use crate::distribution::{Distribution, DistributionKind, PackageDataLocation, UpdateMethod};
use crate::i18n::{AppLocale, FluentArgs, Localizer};
use crate::ir::provider_key::sync_ir_provider_roles;
use crate::ln_policy::LnPolicySetting;
use crate::logging::{LogBuffer, LogEntry, LogLevel as TracingLogLevel};
use crate::paths::AppPaths;
use crate::practice_ui::{PracticePanelContext, build_practice_panel};
use crate::profile_cmd;
use crate::quick_menu_ui::build_quick_menu_panel;
use crate::random_trainer::RandomTrainerState;
use crate::screens::course_session::CourseResultSummary;
use crate::screens::play_finish::FinishedPlaySession;
use crate::screens::select_model::SelectCourseRow;
use crate::select_options::SessionMode;
use crate::skin_loader::RANDOM_FILE_SELECTION;
use crate::songs_cmd::add_song_root_entry;
use crate::storage::difficulty_table_db::DifficultyTableRecord;
use crate::storage::replay_import::{ImportBeatorajaReplaysRequest, ReplayImportProgress};
use crate::storage::score_import::{ScoreImportKind, ScoreImportRequest};
use crate::update::{UpdateAssetKind, UpdateCandidate, current_version};
use crate::window_config::{describe_monitors, match_configured_monitor, monitor_config_summary};

const BUNDLED_THIRD_PARTY_NOTICES: &str = include_str!("../../../THIRD-PARTY-NOTICES.txt");
const THIRD_PARTY_NOTICE_PATH: &str = "licenses/third-party-notices.txt";
const RUST_DEPENDENCY_LICENSE_PATH: &str = "licenses/rust-dependency-licenses.txt";
const LOCAL_RUST_DEPENDENCY_LICENSE_FILE: &str = "rust-dependency-licenses.txt";

macro_rules! tr {
    ($text:expr, $key:literal) => {
        $text.text($key)
    };
    ($text:expr, $key:literal, $($name:literal => $value:expr),+ $(,)?) => {{
        let mut args = FluentArgs::new();
        $(args.set($name, $value);)+
        $text.format($key, &args)
    }};
}

#[path = "ui/key_config_monitor.rs"]
mod key_config_monitor;
use key_config_monitor::KeyConfigInputMonitor;
#[path = "ui/auxiliary_panels/arena.rs"]
mod auxiliary_arena;
#[path = "ui/auxiliary_panels/course.rs"]
mod auxiliary_course;
#[path = "ui/auxiliary_panels/debug.rs"]
mod auxiliary_debug;
#[path = "ui/auxiliary_panels/ir_hint.rs"]
mod auxiliary_ir_hint;
#[path = "ui/auxiliary_panels/notice.rs"]
mod auxiliary_notice;
#[path = "ui/auxiliary_panels/result.rs"]
mod auxiliary_result;
#[path = "ui/auxiliary_panels/result_ir.rs"]
mod auxiliary_result_ir;
#[path = "ui/auxiliary_panels/update.rs"]
mod auxiliary_update;
#[path = "ui/auxiliary_panels/window.rs"]
mod auxiliary_window;
#[path = "ui/course_editor.rs"]
mod course_editor;
mod course_form;
mod nonstop_editor;
mod play_mode_copy;
mod play_mode_tab;
mod profile_panel;
mod select_course_builder;
mod settings_info;
mod settings_navigation;
mod settings_panel;
mod skin_panel;
pub mod soft_keyboard;

use auxiliary_course::*;
use auxiliary_debug::*;
pub(crate) use auxiliary_ir_hint::IrConnectHint;
use auxiliary_notice::*;
use auxiliary_result::*;
use auxiliary_result_ir::*;
use auxiliary_update::*;
use auxiliary_window::*;
use course_editor::*;
use nonstop_editor::build_nonstop_editor_page;
use play_mode_tab::PlayModeTab;
use profile_panel::*;
use select_course_builder::*;
use settings_info::*;
use settings_navigation::*;
use settings_panel::*;
use skin_panel::*;
pub(crate) use skin_panel::{
    Lr2SkinItemChoices, Lr2SkinTarget, SkinPreviewStatus, SkinPreviewTarget, SkinPreviewView,
    SkinProfileAction, SkinProfileSwitch, lr2_cycle_skin_item, lr2_set_skin_item,
    lr2_skin_item_choices, lr2_skin_items,
};

#[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
pub(crate) use skin_panel::SkinProfileGroup;

mod arena_panel;
mod bmsir_arena_panel;
pub(crate) mod chart_tools;
mod delete_score_dialog;
mod download_task_list;
mod downloads;
mod fonts;
pub(crate) use arena_panel::{
    ArenaHealth, ArenaJoinedView, ArenaPanelState, ArenaRoomView, ArenaSeatView, ArenaUiAction,
    ArenaUiView,
};
pub(crate) use frame::ImportDeleteRequest;
mod frame;
mod ir_manual_ui;
mod ir_site_state;
mod ir_state;
mod menu;
mod model;
mod profile_runtime;
mod runtime;
mod song_merge;
mod widgets;

use auxiliary_arena::*;
use bmsir_arena_panel::*;
use delete_score_dialog::*;
pub use delete_score_dialog::{
    DeleteScoreBucketSummary, DeleteScoreDialogAction, DeleteScoreDialogState,
    DeleteScoreScopeChoice,
};
pub(crate) use frame::EguiChartTools;
pub use frame::{
    EguiDeviceActions, EguiDeviceStatus, EguiImportActions, EguiLibraryActions, EguiLibraryInput,
    EguiOutput, EguiOverlayInput, EguiResultInput, EguiRunContext, EguiSceneActions,
    EguiSelectInput, EguiSettingsActions, EguiSettingsInput, RemovalAction, SkinConfigAction,
    SongRescan,
};
use ir_manual_ui::*;
pub(crate) use ir_state::register_error_text;
use ir_state::*;
use menu::*;
use model::*;
pub use model::{
    COURSE_EDITOR_CHART_LIMIT, ChartTitles, CourseEditorAction, CourseEditorChart,
    CourseEditorData, CourseEditorResult, DebugInfo, DownloadUiCommand, EguiKeyConfigAction,
    EguiKeyConfigInput, EguiKeyConfigSlot, EguiLayer, ProfileManagerAction, SceneSkinDefs,
    SelectCourseBuilderAction, SelectCourseBuilderData, SkinCandidate, SkinCandidateOrigin,
    SkinCatalog, SkinConfigMeta, SkinLoadErrorMeta, SkinReloadRequest, SoftKeyboardPanel,
    SongScanRequest, UpdateDialog, UpdateDialogAction,
};
use runtime::AudioDevicePickerState;
pub use runtime::MenuEscape;

/// Registers the CJK fonts for `coverage` as egui fallbacks, as the BMZ menu does.
#[cfg(target_os = "linux")]
pub(crate) fn install_egui_cjk_fonts(
    ctx: &egui::Context,
    coverage: bmz_render::FontCoverage,
    font_search_paths: &[std::path::PathBuf],
) {
    runtime::install_cjk_fonts(ctx, coverage, font_search_paths);
}
#[cfg(test)]
use runtime::{
    blocks_game_input_for_modal_state, egui_consumed_game_input, egui_frame_needs_full_state,
    menu_escape_action,
};
pub use settings_panel::{SongImportMode, SongImportRequest};

#[cfg(test)]
#[path = "ui/tests.rs"]
mod tests;
