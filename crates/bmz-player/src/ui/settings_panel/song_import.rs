//! 設定 → データ移行 →「beatoraja の曲 DB を取り込む」（Issue #94、S3）。
//!
//! 画面の状態の移り変わりは [`SongImportUi`] に集める（egui に依存せず、テストできる）。
//! 読み取り・書き込みはアプリ側（`app/background_jobs/song_import.rs`）が別スレッドで行い、
//! 進み具合と結果をこの状態へ返す。

use super::*;
use crate::storage::beatoraja_song_import::{ImportReport, PathMapping, SkipReason, WriteReport};

/// 要求の種類。`Preview` は読むだけ（dry-run）、`Import` は `library.db` へ仮登録を書く。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SongImportMode {
    Preview,
    Import,
}

/// アプリへ渡す要求。パスの置き換えは入力欄を整えた形。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongImportRequest {
    pub mode: SongImportMode,
    pub dir: PathBuf,
    pub mappings: Vec<PathMapping>,
}

/// 実行中の進み具合。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SongImportProgress {
    pub mode: SongImportMode,
    pub done: u64,
    pub total: u64,
}

/// 入力欄の内容を整えたもの。確認したときの入力と今の入力を比べるのに使う。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::ui) struct SongImportInputs {
    dir: String,
    mappings: Vec<(String, String)>,
}

/// 入力欄の誤り。画面では翻訳した文にする。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum SongImportInputError {
    NoFolder,
    /// パスの置き換えの片方だけが入っている。
    IncompleteMapping,
}

#[derive(Debug, Clone, Default)]
pub(in crate::ui) enum SongImportPhase {
    #[default]
    Idle,
    Running(SongImportProgress),
    /// 確認（dry-run）の結果。`inputs` は確認したときの入力。
    Previewed {
        report: Box<ImportReport>,
        inputs: SongImportInputs,
    },
    /// 取り込みの結果。
    Imported(Box<WriteReport>),
    /// 利用者が中止した。
    Cancelled(SongImportMode),
}

/// 画面の状態（入力欄・段階・直近のエラー）。
#[derive(Debug, Clone, Default)]
pub(in crate::ui) struct SongImportUi {
    pub(in crate::ui) dir: String,
    pub(in crate::ui) mappings: Vec<(String, String)>,
    pub(in crate::ui) phase: SongImportPhase,
    /// 直近のエラー（入力の誤り以外）。次に動かすまで残す。
    pub(in crate::ui) error: String,
    input_error: Option<SongImportInputError>,
    /// 中止の要求を出したあと、止まるまで待っている。
    cancel_requested: bool,
    /// 動かし始めたときの入力。動かしている間に入力欄を書き換えても、結果は始めたときの入力のもの。
    started_inputs: Option<SongImportInputs>,
}

impl SongImportUi {
    pub(in crate::ui) fn is_running(&self) -> bool {
        matches!(self.phase, SongImportPhase::Running(_))
    }

    pub(in crate::ui) fn progress(&self) -> Option<SongImportProgress> {
        match self.phase {
            SongImportPhase::Running(progress) => Some(progress),
            _ => None,
        }
    }

    pub(in crate::ui) fn cancel_requested(&self) -> bool {
        self.cancel_requested
    }

    /// 入力欄を整える。空の置き換えの行は無視し、片方だけの行は誤りにする。
    pub(in crate::ui) fn inputs(&self) -> Result<SongImportInputs, SongImportInputError> {
        let dir = self.dir.trim();
        if dir.is_empty() {
            return Err(SongImportInputError::NoFolder);
        }
        let mut mappings = Vec::new();
        for (from, to) in &self.mappings {
            let (from, to) = (from.trim(), to.trim());
            match (from.is_empty(), to.is_empty()) {
                (true, true) => {}
                (false, false) => mappings.push((from.to_string(), to.to_string())),
                _ => return Err(SongImportInputError::IncompleteMapping),
            }
        }
        Ok(SongImportInputs { dir: dir.to_string(), mappings })
    }

    /// 「取り込む」を押せるか。今の入力で確認（dry-run）した結果があり、取り込める譜面があるとき。
    pub(in crate::ui) fn can_import(&self) -> bool {
        let SongImportPhase::Previewed { report, inputs } = &self.phase else {
            return false;
        };
        report.importable > 0 && self.inputs().as_ref() == Ok(inputs)
    }

    /// 確認した結果が、今の入力と合わなくなっているか。
    pub(in crate::ui) fn preview_is_stale(&self) -> bool {
        match &self.phase {
            SongImportPhase::Previewed { inputs, .. } => self.inputs().as_ref() != Ok(inputs),
            _ => false,
        }
    }

    pub(in crate::ui) fn input_error(&self) -> Option<SongImportInputError> {
        self.input_error
    }

    /// 「確認する」「取り込む」のボタンから要求を作る。押せない・入力が誤りのときは `None`。
    pub(in crate::ui) fn request(&mut self, mode: SongImportMode) -> Option<SongImportRequest> {
        self.input_error = None;
        if self.is_running() {
            return None;
        }
        if mode == SongImportMode::Import && !self.can_import() {
            return None;
        }
        let inputs = match self.inputs() {
            Ok(inputs) => inputs,
            Err(error) => {
                self.input_error = Some(error);
                return None;
            }
        };
        let mut mappings = Vec::with_capacity(inputs.mappings.len());
        for (from, to) in &inputs.mappings {
            match PathMapping::new(from, to) {
                Ok(mapping) => mappings.push(mapping),
                Err(_) => {
                    self.input_error = Some(SongImportInputError::IncompleteMapping);
                    return None;
                }
            }
        }
        Some(SongImportRequest { mode, dir: PathBuf::from(&inputs.dir), mappings })
    }

    /// アプリが要求を受け付けて、スレッドを始めた。
    pub(in crate::ui) fn begin(&mut self, mode: SongImportMode) {
        self.error.clear();
        self.input_error = None;
        self.cancel_requested = false;
        self.started_inputs = self.inputs().ok();
        self.phase = SongImportPhase::Running(SongImportProgress { mode, done: 0, total: 0 });
    }

    pub(in crate::ui) fn set_progress(&mut self, done: u64, total: u64) {
        if let SongImportPhase::Running(progress) = &mut self.phase {
            progress.done = done;
            progress.total = total;
        }
    }

    /// 「中止」を押した。止まるまで進み具合は残る。
    pub(in crate::ui) fn request_cancel(&mut self) -> bool {
        if !self.is_running() || self.cancel_requested {
            return false;
        }
        self.cancel_requested = true;
        true
    }

    pub(in crate::ui) fn finish_preview(&mut self, report: ImportReport) {
        self.cancel_requested = false;
        self.error.clear();
        // 動かしている間に入力欄を書き換えられたら「入力が変わった」と見えるよう、開始時の入力を使う。
        let inputs =
            self.started_inputs.take().unwrap_or_else(|| self.inputs().unwrap_or_default());
        self.phase = SongImportPhase::Previewed { report: Box::new(report), inputs };
    }

    pub(in crate::ui) fn finish_import(&mut self, report: WriteReport) {
        self.cancel_requested = false;
        self.error.clear();
        self.started_inputs = None;
        self.phase = SongImportPhase::Imported(Box::new(report));
    }

    pub(in crate::ui) fn finish_cancelled(&mut self) {
        let mode = match self.phase {
            SongImportPhase::Running(progress) => progress.mode,
            _ => SongImportMode::Preview,
        };
        self.cancel_requested = false;
        self.started_inputs = None;
        self.phase = SongImportPhase::Cancelled(mode);
    }

    /// 失敗した。動かしている途中なら、何もしていない状態へ戻す。
    pub(in crate::ui) fn fail(&mut self, message: String) {
        self.cancel_requested = false;
        self.started_inputs = None;
        if self.is_running() {
            self.phase = SongImportPhase::Idle;
        }
        self.error = message;
    }

    /// アプリが要求を断った（スキャン中など）。段階は変えず、理由だけ出す。
    pub(in crate::ui) fn reject(&mut self, message: String) {
        self.error = message;
    }

    /// プロファイルの切り替えなどで、結果と進み具合を捨てる（入力欄は残す）。
    pub(in crate::ui) fn reset_results(&mut self) {
        self.phase = SongImportPhase::Idle;
        self.error.clear();
        self.input_error = None;
        self.cancel_requested = false;
        self.started_inputs = None;
    }
}

/// 画面に出す文（翻訳したもの）を 1 つの値にしたもの。egui を使わずにテストできる。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ui) struct SongImportSummaryLine {
    pub(in crate::ui) text: String,
    pub(in crate::ui) warning: bool,
}

fn skip_reason_key(reason: SkipReason) -> &'static str {
    match reason {
        SkipReason::Archive => "settings-song-import-skip-archive",
        SkipReason::OutsideSongRoots => "settings-song-import-skip-outside",
        SkipReason::MissingFile => "settings-song-import-skip-missing",
        SkipReason::Unreadable => "settings-song-import-skip-unreadable",
        SkipReason::ModifiedMismatch => "settings-song-import-skip-modified",
        SkipReason::UnsupportedMode => "settings-song-import-skip-mode",
        SkipReason::InvalidHash => "settings-song-import-skip-hash",
    }
}

/// 確認・取り込みの結果の行。`written` があるときは取り込み後の結果。
pub(in crate::ui) fn summary_lines(
    report: &ImportReport,
    written: Option<&WriteReport>,
    text: Localizer,
) -> Vec<SongImportSummaryLine> {
    let line = |text: String| SongImportSummaryLine { text, warning: false };
    let warn = |text: String| SongImportSummaryLine { text, warning: true };
    let mut lines = vec![
        line(tr!(text, "settings-song-import-rows", "count" => report.source_rows as i64)),
        line(tr!(text, "settings-song-import-inside", "count" => report.inside_roots as i64)),
    ];
    match written {
        Some(written) => {
            lines.push(line(tr!(
                text,
                "settings-song-import-written",
                "count" => written.written as i64
            )));
            if written.already_registered > 0 {
                lines.push(line(tr!(
                    text,
                    "settings-song-import-kept",
                    "count" => written.already_registered as i64
                )));
            }
        }
        None => lines.push(line(tr!(
            text,
            "settings-song-import-importable",
            "count" => report.importable as i64
        ))),
    }
    lines.push(line(tr!(
        text,
        "settings-song-import-skipped",
        "count" => report.skipped_total() as i64
    )));
    for reason in SkipReason::ALL {
        if let Some(count) = report.skipped.get(&reason) {
            let mut args = FluentArgs::new();
            args.set("count", *count as i64);
            lines.push(line(format!("　{}", text.format(skip_reason_key(reason), &args))));
        }
    }
    if report.nothing_found_under_roots() {
        lines.push(warn(tr!(text, "settings-song-import-drive-warning")));
    }
    for (hours, count) in &report.time_offsets_hours {
        lines.push(warn(tr!(
            text,
            "settings-song-import-offset-warning",
            "count" => *count as i64,
            "hours" => format!("{hours:+}")
        )));
    }
    if report.analysis.available {
        lines.push(line(tr!(
            text,
            "settings-song-import-analysis",
            "with" => report.analysis.with_analysis as i64,
            "without" => report.analysis.without_analysis as i64
        )));
    } else {
        lines.push(line(tr!(text, "settings-song-import-analysis-unused")));
    }
    lines
}

pub(in crate::ui) fn input_error_text(error: SongImportInputError, text: Localizer) -> String {
    match error {
        SongImportInputError::NoFolder => tr!(text, "settings-song-import-error-no-folder"),
        SongImportInputError::IncompleteMapping => {
            tr!(text, "settings-song-import-error-mapping")
        }
    }
}

/// `songdata.db` を選んだら、そのフォルダを入れる。フォルダを選んだらそのまま入れる。
fn dir_from_picked(picked: &Path) -> String {
    let dir = if picked.is_file() { picked.parent().unwrap_or(picked) } else { picked };
    dir.to_string_lossy().into_owned()
}

pub(in crate::ui) fn build_song_import_section(
    ui: &mut egui::Ui,
    state: &mut SongImportUi,
    request: &mut Option<SongImportRequest>,
    cancel: &mut bool,
    text: Localizer,
) {
    SettingsSection::new(SettingsPage::Import, tr!(text, "settings-song-import-title"))
        .info(tr!(text, "settings-song-import-title"), "settings-song-import-help")
        .scope(tr!(text, "settings-scope-app"))
        .subpage(2)
        .id_salt("settings_song_import")
        .show(ui, |ui| {
            ui.label(tr!(text, "settings-song-import-help"));
            ui.add_space(4.0);
            let idle = !state.is_running();
            ui.add_enabled_ui(idle, |ui| {
                ui.horizontal(|ui| {
                    ui.label(tr!(text, "settings-song-import-folder"));
                    ui.add(
                        egui::TextEdit::singleline(&mut state.dir)
                            .desired_width(260.0)
                            .hint_text("/path/to/beatoraja"),
                    );
                });
                ui.horizontal(|ui| {
                    if ui.button(tr!(text, "settings-song-import-pick-db")).clicked()
                        && let Some(file) = rfd::FileDialog::new()
                            .add_filter("songdata.db", &["db"])
                            .set_file_name("songdata.db")
                            .pick_file()
                    {
                        state.dir = dir_from_picked(&file);
                    }
                    if ui.button(tr!(text, "common-choose-folder")).clicked()
                        && let Some(folder) = rfd::FileDialog::new().pick_folder()
                    {
                        state.dir = dir_from_picked(&folder);
                    }
                });
                ui.add_space(4.0);
                ui.label(egui::RichText::new(tr!(text, "settings-song-import-map-title")).strong());
                ui.label(tr!(text, "settings-song-import-map-help"));
                let mut remove = None;
                for (index, (from, to)) in state.mappings.iter_mut().enumerate() {
                    ui.push_id(index, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(from)
                                    .desired_width(180.0)
                                    .hint_text("/Volumes/BMS"),
                            );
                            ui.label("→");
                            ui.add(
                                egui::TextEdit::singleline(to)
                                    .desired_width(180.0)
                                    .hint_text("E:\\BMS"),
                            );
                            if ui.button(tr!(text, "common-delete")).clicked() {
                                remove = Some(index);
                            }
                        });
                    });
                }
                if let Some(index) = remove {
                    state.mappings.remove(index);
                }
                if ui.button(tr!(text, "settings-song-import-map-add")).clicked() {
                    state.mappings.push((String::new(), String::new()));
                }
            });
            ui.add_space(4.0);

            if let Some(progress) = state.progress() {
                let (label, fraction) = if progress.total == 0 {
                    (tr!(text, "settings-song-import-reading"), 0.0)
                } else {
                    (
                        format!("{} / {}", progress.done, progress.total),
                        progress.done as f32 / progress.total as f32,
                    )
                };
                let key = match progress.mode {
                    SongImportMode::Preview => "settings-song-import-running-preview",
                    SongImportMode::Import => "settings-song-import-running-import",
                };
                ui.label(text.text(key));
                ui.add(egui::ProgressBar::new(fraction).show_percentage().text(label));
                let cancel_text = if state.cancel_requested() {
                    tr!(text, "settings-song-import-cancelling")
                } else {
                    tr!(text, "common-cancel")
                };
                if ui
                    .add_enabled(!state.cancel_requested(), egui::Button::new(cancel_text))
                    .clicked()
                    && state.request_cancel()
                {
                    *cancel = true;
                }
            } else {
                ui.horizontal(|ui| {
                    if ui.button(tr!(text, "settings-song-import-preview-button")).clicked() {
                        *request = state.request(SongImportMode::Preview);
                    }
                    if ui
                        .add_enabled(
                            state.can_import(),
                            egui::Button::new(tr!(text, "settings-song-import-run-button")),
                        )
                        .clicked()
                    {
                        *request = state.request(SongImportMode::Import);
                    }
                });
                if matches!(state.phase, SongImportPhase::Idle) {
                    ui.label(tr!(text, "settings-song-import-preview-first"));
                }
            }

            if let Some(error) = state.input_error() {
                ui.colored_label(egui::Color32::RED, input_error_text(error, text));
            }
            if !state.error.is_empty() {
                ui.colored_label(egui::Color32::RED, &state.error);
            }
            show_phase(ui, state, text);
        });
}

fn show_phase(ui: &mut egui::Ui, state: &SongImportUi, text: Localizer) {
    let show_lines = |ui: &mut egui::Ui, lines: Vec<SongImportSummaryLine>| {
        for line in lines {
            if line.warning {
                ui.colored_label(egui::Color32::from_rgb(230, 170, 60), line.text);
            } else {
                ui.label(line.text);
            }
        }
    };
    match &state.phase {
        SongImportPhase::Idle | SongImportPhase::Running(_) => {}
        SongImportPhase::Previewed { report, .. } => {
            ui.separator();
            ui.label(egui::RichText::new(tr!(text, "settings-song-import-preview-title")).strong());
            show_lines(ui, summary_lines(report, None, text));
            if state.preview_is_stale() {
                ui.colored_label(
                    egui::Color32::from_rgb(230, 170, 60),
                    tr!(text, "settings-song-import-stale"),
                );
            } else if report.importable == 0 {
                ui.label(tr!(text, "settings-song-import-nothing"));
            } else {
                ui.label(tr!(text, "settings-song-import-ready"));
            }
        }
        SongImportPhase::Imported(written) => {
            ui.separator();
            ui.label(egui::RichText::new(tr!(text, "settings-song-import-done-title")).strong());
            show_lines(ui, summary_lines(&written.import, Some(written), text));
            ui.colored_label(egui::Color32::LIGHT_GREEN, tr!(text, "settings-song-import-after"));
        }
        SongImportPhase::Cancelled(mode) => {
            let key = match mode {
                SongImportMode::Preview => "settings-song-import-cancelled-preview",
                SongImportMode::Import => "settings-song-import-cancelled-import",
            };
            ui.separator();
            ui.label(text.text(key));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::beatoraja_song_import::SkipReason;

    fn report(importable: u64) -> ImportReport {
        ImportReport { source_rows: 10, importable, inside_roots: importable, ..Default::default() }
    }

    fn ui_with(dir: &str) -> SongImportUi {
        SongImportUi { dir: dir.to_string(), ..Default::default() }
    }

    #[test]
    fn empty_folder_is_rejected_and_nothing_starts() {
        let mut state = ui_with("  ");
        assert!(state.request(SongImportMode::Preview).is_none());
        assert_eq!(state.input_error(), Some(SongImportInputError::NoFolder));
        assert!(!state.is_running());
    }

    #[test]
    fn preview_request_trims_folder_and_builds_mappings() {
        let mut state = ui_with(" /bea ");
        state.mappings =
            vec![("/Volumes/BMS/".into(), r"E:\BMS".into()), (String::new(), "  ".into())];
        let request = state.request(SongImportMode::Preview).expect("request");
        assert_eq!(request.mode, SongImportMode::Preview);
        assert_eq!(request.dir, PathBuf::from("/bea"));
        assert_eq!(request.mappings, vec![PathMapping::new("/Volumes/BMS", "E:/BMS").unwrap()]);
        assert_eq!(state.input_error(), None);
    }

    #[test]
    fn half_filled_mapping_is_an_input_error() {
        let mut state = ui_with("/bea");
        state.mappings = vec![("/Volumes/BMS".into(), String::new())];
        assert!(state.request(SongImportMode::Preview).is_none());
        assert_eq!(state.input_error(), Some(SongImportInputError::IncompleteMapping));
    }

    #[test]
    fn import_needs_a_matching_preview_with_importable_charts() {
        let mut state = ui_with("/bea");
        // 確認の前は取り込めない。
        assert!(!state.can_import());
        assert!(state.request(SongImportMode::Import).is_none());

        state.begin(SongImportMode::Preview);
        assert!(state.is_running());
        state.set_progress(5, 10);
        assert_eq!(state.progress().map(|p| (p.done, p.total)), Some((5, 10)));
        state.finish_preview(report(3));
        assert!(!state.is_running());
        assert!(state.can_import());
        let request = state.request(SongImportMode::Import).expect("import request");
        assert_eq!(request.mode, SongImportMode::Import);

        // 取り込める譜面が 0 件なら取り込めない。
        state.begin(SongImportMode::Preview);
        state.finish_preview(report(0));
        assert!(!state.can_import());
        assert!(state.request(SongImportMode::Import).is_none());
    }

    #[test]
    fn editing_inputs_after_preview_makes_it_stale() {
        let mut state = ui_with("/bea");
        state.begin(SongImportMode::Preview);
        state.finish_preview(report(3));
        assert!(state.can_import());
        assert!(!state.preview_is_stale());

        state.dir = "/other".into();
        assert!(state.preview_is_stale());
        assert!(!state.can_import());
        assert!(state.request(SongImportMode::Import).is_none());

        // 元に戻せば、また取り込める。
        state.dir = "/bea".into();
        assert!(state.can_import());

        // パスの置き換えを足しても確認し直しが要る。
        state.mappings.push(("/a".into(), "/b".into()));
        assert!(state.preview_is_stale());
        // 空の行を足しただけなら、結果は古くならない。
        state.mappings = vec![(String::new(), String::new())];
        assert!(!state.preview_is_stale());
    }

    #[test]
    fn inputs_edited_while_running_do_not_validate_the_preview() {
        let mut state = ui_with("/bea");
        state.begin(SongImportMode::Preview);
        state.dir = "/changed".into();
        state.finish_preview(report(3));
        assert!(state.preview_is_stale());
        assert!(!state.can_import());
    }

    #[test]
    fn nothing_starts_while_running() {
        let mut state = ui_with("/bea");
        state.begin(SongImportMode::Preview);
        assert!(state.request(SongImportMode::Preview).is_none());
        assert!(state.request(SongImportMode::Import).is_none());
    }

    #[test]
    fn import_finishes_and_a_new_preview_is_needed_for_another_import() {
        let mut state = ui_with("/bea");
        state.begin(SongImportMode::Preview);
        state.finish_preview(report(3));
        state.begin(SongImportMode::Import);
        state.finish_import(WriteReport { import: report(3), written: 3, ..Default::default() });
        assert!(matches!(state.phase, SongImportPhase::Imported(_)));
        assert!(!state.can_import());
        assert!(state.request(SongImportMode::Import).is_none());
        // もう一度確認はできる。
        assert!(state.request(SongImportMode::Preview).is_some());
    }

    #[test]
    fn cancel_is_requested_once_and_ends_in_cancelled() {
        let mut state = ui_with("/bea");
        assert!(!state.request_cancel(), "nothing to cancel while idle");
        state.begin(SongImportMode::Import);
        assert!(state.request_cancel());
        assert!(state.cancel_requested());
        assert!(!state.request_cancel(), "a second request is ignored");
        state.finish_cancelled();
        assert!(!state.is_running());
        assert!(!state.cancel_requested());
        assert!(matches!(state.phase, SongImportPhase::Cancelled(SongImportMode::Import)));
        assert!(!state.can_import());
    }

    #[test]
    fn failure_returns_to_idle_with_the_message_and_clears_on_next_start() {
        let mut state = ui_with("/bea");
        state.begin(SongImportMode::Preview);
        state.fail("songdata.db not found".into());
        assert!(matches!(state.phase, SongImportPhase::Idle));
        assert_eq!(state.error, "songdata.db not found");
        state.begin(SongImportMode::Preview);
        assert!(state.error.is_empty());
    }

    #[test]
    fn rejected_request_keeps_the_preview() {
        let mut state = ui_with("/bea");
        state.begin(SongImportMode::Preview);
        state.finish_preview(report(3));
        state.reject("a scan is running".into());
        assert!(state.can_import(), "the preview is still valid");
        assert_eq!(state.error, "a scan is running");
    }

    #[test]
    fn reset_results_keeps_the_inputs() {
        let mut state = ui_with("/bea");
        state.mappings = vec![("/a".into(), "/b".into())];
        state.begin(SongImportMode::Preview);
        state.finish_preview(report(3));
        state.reset_results();
        assert!(matches!(state.phase, SongImportPhase::Idle));
        assert_eq!(state.dir, "/bea");
        assert_eq!(state.mappings.len(), 1);
    }

    #[test]
    fn summary_lines_list_counts_reasons_and_warnings() {
        let mut report = report(0);
        report.inside_roots = 4;
        report.skipped.insert(SkipReason::MissingFile, 4);
        report.skipped.insert(SkipReason::Archive, 2);
        report.time_offsets_hours.insert(9, 3);
        let text = Localizer::new(crate::i18n::AppLocale::En);
        let lines = summary_lines(&report, None, text);
        let joined = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
        assert!(joined.contains("10"), "{joined}");
        assert!(joined.contains('6'), "skipped total: {joined}");
        // ドライブ未接続の警告と、時刻のずれの警告は目立つ行になる。
        assert_eq!(lines.iter().filter(|l| l.warning).count(), 2, "{joined}");
        assert!(joined.contains("+9"), "{joined}");
    }

    #[test]
    fn summary_lines_for_a_finished_import_show_written_and_kept() {
        let written = WriteReport {
            import: report(5),
            written: 4,
            already_registered: 1,
            ..Default::default()
        };
        let text = Localizer::new(crate::i18n::AppLocale::En);
        let lines = summary_lines(&written.import, Some(&written), text);
        let joined = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
        assert!(joined.contains('4') && joined.contains('1'), "{joined}");
    }

    #[test]
    fn dir_from_picked_uses_the_parent_of_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("songdata.db");
        std::fs::write(&db, b"").unwrap();
        assert_eq!(dir_from_picked(&db), dir.path().to_string_lossy());
        assert_eq!(dir_from_picked(dir.path()), dir.path().to_string_lossy());
    }
}
