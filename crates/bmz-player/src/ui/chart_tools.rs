use crate::{
    cli::{self, Command},
    config::profile_config::{ProfileConfig, VideoExportSettings},
    i18n::Localizer,
    ir::table::RianTableIdentity,
    paths::AppPaths,
    screens::select_model::SelectChartRow,
    storage::library_db::LibraryDatabase,
    video_export::{
        ExportPublication, ensure_output_available,
        queued::{QueuedExport, QueuedExportProfile, STAGED_OUTPUT, WORKER_ARG},
    },
};
use anyhow::{Context, Result, ensure};
use bmz_render::scene::SelectRowTaskProgress;
use fluent_bundle::FluentArgs;
use std::{
    collections::{HashMap, VecDeque},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{ChildStdin, Command as Process, ExitStatus, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};

mod page;

#[derive(Default)]
pub(crate) struct VideoExportPanel {
    values: HashMap<&'static str, String>,
    /// 入力へ読み込んだプロファイルの id と、その保存値。
    loaded: Option<(String, VideoExportSettings)>,
    /// 「ファイルサイズ」で「MB で指定」を選んでいる。
    custom_size: bool,
    profile: Option<String>,
    overwrite: bool,
    metadata: bool,
    battle: bool,
    ir_ranking: bool,
    output: String,
    /// The summary key and the full text of the last page action that failed.
    action_error: Option<(&'static str, String)>,
    active: Option<ActiveExport>,
    owner: Option<ExportOwner>,
    pending: VecDeque<ExportRequest>,
    status: Arc<Mutex<ExportStatus>>,
    on_finished: Option<Arc<dyn Fn() + Send + Sync>>,
    #[cfg(all(test, windows))]
    test_worker: Option<Arc<dyn Fn() -> Process + Send + Sync>>,
}

#[derive(Clone)]
struct ActiveExport {
    sha256: [u8; 32],
    title: String,
    inspect: bool,
}

struct ExportRequest {
    chart: ActiveExport,
    paths: AppPaths,
    table: String,
    output: PathBuf,
    use_default_directory: bool,
    args: Vec<String>,
    profile: QueuedExportProfile,
    /// リザルトの「動画を保存」で、プレイ中に録った手元の映像。待機中も出力中も、出力が終わる
    /// （または取り消される）まで一時ファイルを持ち続け、捨てるときに消える。
    hand_camera: Option<HandCameraJob>,
    /// 判定プラグインのプレイのスロットを出力するときの、そのプラグイン。
    judge_plugin: Option<cli::ExportJudgePlugin>,
    /// リザルトの「動画を保存」で、実際のリザルトに出ていた比較の値。
    result_values: Option<cli::ExportResultValues>,
}

struct HandCameraJob {
    spec: crate::hand_camera_recording::HandCameraExport,
    /// 持っている間だけ一時ファイルが残る。
    _file: bmz_camera::RecordingFile,
}

#[derive(Default)]
struct ExportControl {
    cancelled: bool,
    publishing: bool,
    process: Option<ExportProcess>,
}

struct ExportProcess {
    #[cfg(windows)]
    _job: crate::video_export::job::ExportJob,
    _input: ChildStdin,
}

struct ExportOwner(Arc<Mutex<ExportControl>>);

impl ExportOwner {
    fn cancel(&self) {
        let mut control = self.0.lock().unwrap();
        if !control.publishing {
            control.cancelled = true;
            control.process = None;
        }
    }
}

impl Drop for ExportOwner {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[derive(Default)]
enum ExportStatus {
    #[default]
    Idle,
    Running {
        percent: u8,
        detail: String,
    },
    /// The published path, and the size line when `--max-size` was given.
    Exported(String, Option<String>),
    Inspected(String),
    Error(String),
    Cancelled,
}

impl VideoExportPanel {
    pub(crate) fn new(on_finished: impl Fn() + Send + Sync + 'static) -> Self {
        Self { on_finished: Some(Arc::new(on_finished)), ..Self::default() }
    }

    pub(crate) fn is_running(&self) -> bool {
        self.active.is_some()
    }

    pub(crate) fn shutdown(&mut self) {
        self.pending.clear();
        self.owner = None;
    }

    /// 保存の空きを作るために、待機中の出力が持つ手元の録画を捨てる（動画は手元なしで出力する）。
    pub(crate) fn release_pending_hand_cameras(&mut self) -> bool {
        let mut released = false;
        for request in &mut self.pending {
            released |= request.hand_camera.take().is_some();
        }
        released
    }

    pub(crate) fn chart_progress(&self) -> Option<([u8; 32], SelectRowTaskProgress)> {
        let chart = self.active.as_ref().filter(|chart| !chart.inspect)?;
        let ExportStatus::Running { percent, .. } = *self.status.lock().unwrap() else {
            return None;
        };
        Some((
            chart.sha256,
            SelectRowTaskProgress { fraction: f32::from(percent) / 100.0, lamp: 4 },
        ))
    }

    pub(crate) fn overlay_text(&self, text: Localizer) -> Option<String> {
        let chart = self.active.as_ref()?;
        let status = self.status.lock().unwrap();
        let ExportStatus::Running { percent, .. } = *status else { return None };
        let mut message =
            format!("{} {percent}%  {}", tr!(text, "chart-tools-export"), chart.title);
        if !self.pending.is_empty() {
            message.push_str(" · ");
            message.push_str(&self.pending_text(text));
        }
        Some(message)
    }

    pub(crate) fn poll(&mut self, text: Localizer) -> Option<String> {
        let chart = self.active.as_ref()?;
        let message = match &*self.status.lock().unwrap() {
            ExportStatus::Running { .. } => return None,
            ExportStatus::Exported(path, size) if !chart.inspect => {
                let message = tr!(text, "chart-tools-exported", "path" => path.as_str());
                Some(match size {
                    Some(size) => format!("{message}\n{size}"),
                    None => message,
                })
            }
            ExportStatus::Error(error) if !chart.inspect => {
                tracing::warn!(%error, chart = %chart.title, "video export failed");
                let error = if crate::disk_space::mentions_disk_full(error) {
                    text.text("toast-video-export-disk-full")
                } else {
                    error.clone()
                };
                Some(format!("{} · {}\n{error}", tr!(text, "chart-tools-export"), chart.title))
            }
            ExportStatus::Cancelled if !chart.inspect => Some(tr!(text, "chart-tools-cancelled")),
            _ => None,
        };
        self.active = None;
        self.owner = None;
        if let Some(request) = self.pending.pop_front() {
            self.launch(request);
        }
        message
    }

    fn pending_text(&self, text: Localizer) -> String {
        tr!(text, "chart-tools-pending", "count" => self.pending.len() as u32)
    }

    pub(super) fn progress_overlay(&self, ctx: &egui::Context, text: Localizer) {
        if !self.is_running() {
            return;
        }
        egui::Area::new(egui::Id::new("video_export_progress"))
            .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(12.0, -24.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    self.show_progress(ui, text);
                    if !self.pending.is_empty() {
                        ui.small(self.pending_text(text));
                    }
                });
            });
    }

    fn show_progress(&self, ui: &mut egui::Ui, text: Localizer) {
        let Some((percent, detail)) = self.running() else { return };
        if let Some(chart) = &self.active {
            ui.label(format!("{} · {}", tr!(text, "chart-tools-export"), chart.title));
        }
        ui.add(
            egui::ProgressBar::new(f32::from(percent) / 100.0)
                .desired_width(255.0)
                .show_percentage(),
        );
        if detail.is_empty() {
            ui.small(tr!(text, "chart-tools-running"));
        } else {
            ui.small(progress_detail(&detail, text));
        }
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }

    fn args(&self, profile_id: &str, output: &Path, inspect: bool) -> Vec<String> {
        let mut args = vec!["export".into(), "video".into()];
        args.push(format!("--profile={}", self.profile.as_deref().unwrap_or(profile_id)));
        for field in page::all_fields() {
            let flag = field.flag;
            if let Some(value) = self.values.get(flag).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                args.push(format!("{flag}={value}"));
            }
        }
        args.push(format!("--output={}", output.display()));
        if self.overwrite {
            args.push("--overwrite".into());
        }
        if self.metadata {
            args.push("--metadata".into());
        }
        if self.battle {
            args.push(cli::VIEWER_BATTLE_ARG.into());
        }
        if self.ir_ranking {
            args.push("--ir-ranking".into());
        }
        if inspect {
            args.push("--print-effective-options".into());
        }
        args
    }

    /// プロファイルに保存した値を入力へ読み込む。同じプロファイルの同じ値なら、入力中の内容を残す。
    fn sync(&mut self, paths: &AppPaths, profile: &ProfileConfig) {
        if self
            .loaded
            .as_ref()
            .is_some_and(|(id, saved)| *id == profile.id && *saved == profile.video_export)
        {
            return;
        }
        let saved = &profile.video_export;
        self.loaded = Some((profile.id.clone(), saved.clone()));
        for field in page::all_fields().filter(|field| field.is_saved()) {
            let value = match field.flag {
                "--max-size" => Some(&saved.max_size_mb),
                flag => saved.options.get(&flag[2..]),
            };
            let value = value.filter(|value| field.accepts(value)).cloned().unwrap_or_else(|| {
                if field.flag == "--max-size" {
                    VideoExportSettings::default().max_size_mb
                } else {
                    String::new()
                }
            });
            self.values.insert(field.flag, value);
        }
        // 「MB で指定」で数値が無いと出力できないため、既定へ戻す。
        self.custom_size = saved.custom_size && cli::parse_max_size_mb(&saved.max_size_mb).is_ok();
        let size = self.value("--max-size");
        if saved.custom_size && !self.custom_size {
            self.values.insert("--max-size", VideoExportSettings::default().max_size_mb);
        } else if !size.is_empty() && !page::is_size_preset(size) {
            self.custom_size = true;
        }
        self.ir_ranking = saved.ir_ranking;
        self.metadata = saved.metadata;
        self.battle = saved.battle;
        self.profile = saved.profile.clone().filter(|id| {
            crate::paths::resolve_profile_paths(paths, id)
                .is_ok_and(|profile| profile.profile_toml.is_file())
        });
    }

    /// 入力のうち、プロファイルに残す値。
    fn settings(&self) -> VideoExportSettings {
        let options = page::all_fields()
            .filter(|field| field.is_saved() && field.flag != "--max-size")
            .filter_map(|field| {
                let value = self.values.get(field.flag).filter(|value| !value.trim().is_empty())?;
                Some((field.flag[2..].to_owned(), value.clone()))
            })
            .collect();
        VideoExportSettings {
            max_size_mb: self.values.get("--max-size").cloned().unwrap_or_default(),
            custom_size: self.custom_size,
            ir_ranking: self.ir_ranking,
            metadata: self.metadata,
            battle: self.battle,
            profile: self.profile.clone(),
            options,
        }
    }

    /// 画面で値が変わっていれば、プロファイルへ書き込む。ファイルへの保存は呼び出し側が行う。
    fn store(&mut self, profile: &mut ProfileConfig) -> bool {
        let settings = self.settings();
        if settings == profile.video_export {
            return false;
        }
        profile.video_export = settings.clone();
        self.loaded = Some((profile.id.clone(), settings));
        true
    }

    /// ファイルサイズの指定と同時に使えない指定がある項目の、案内のキー。
    fn size_conflicts(&self) -> impl Iterator<Item = &'static str> {
        let limited = !self.value("--max-size").is_empty();
        [
            (!self.value("--bitrate").is_empty(), "chart-tools-max-size-conflict-bitrate"),
            (
                matches!(self.value("--codec"), "h265" | "av1"),
                "chart-tools-max-size-conflict-codec",
            ),
        ]
        .into_iter()
        .filter_map(move |(set, key)| (limited && set).then_some(key))
    }

    /// 出力を予約する前の入力の確認。
    fn check_options(&self, profile: &ProfileConfig) -> Result<()> {
        let text = Localizer::new(profile.ui.locale());
        let conflicts: Vec<_> = self.size_conflicts().map(|key| text.text(key)).collect();
        ensure!(conflicts.is_empty(), "{}", conflicts.join("\n"));
        self.check_size_options()?;
        for field in &page::FFMPEG_FIELDS {
            if let Some(value) = self.values.get(field.flag) {
                cli::parse_ffmpeg_args(field.flag, value)?;
            }
        }
        Ok(())
    }

    fn value(&self, flag: &str) -> &str {
        self.values.get(flag).map_or("", |value| value.trim())
    }

    /// Rejects file size settings before the export is queued.
    fn check_size_options(&self) -> Result<()> {
        let size = self.value("--max-size");
        ensure!(!self.custom_size || !size.is_empty(), "enter the file size in MB (--max-size)");
        if size.is_empty() {
            return Ok(());
        }
        let codec = match self.value("--codec") {
            "h265" => cli::VideoCodec::Hevc,
            "av1" => cli::VideoCodec::Av1,
            _ => cli::VideoCodec::H264,
        };
        let size = cli::parse_max_size_mb(size)?;
        cli::check_max_size_options(Some(size), codec, !self.value("--bitrate").is_empty())
    }

    pub(crate) fn start(
        &mut self,
        row: &SelectChartRow,
        paths: &AppPaths,
        profile: &ProfileConfig,
        inspect: bool,
    ) -> Result<()> {
        let chart = row.chart.as_ref().context("select a chart to export")?;
        self.sync(paths, profile);
        self.check_options(profile)?;
        let output = output_path(paths, &self.output);
        let args = self.args(&profile.id, &output, inspect);
        let profile = self.export_profile(paths, profile)?;
        let request = ExportRequest {
            chart: ActiveExport { sha256: chart.sha256, title: chart.title.clone(), inspect },
            paths: paths.clone(),
            table: row.table_text.table_level.clone(),
            output,
            use_default_directory: !Path::new(self.output.trim()).is_absolute(),
            args,
            profile,
            hand_camera: None,
            judge_plugin: None,
            result_values: None,
        };
        self.enqueue(request);
        Ok(())
    }

    /// リザルトの「動画を保存」。保存済みのリプレイスロット（1〜4）から動画を作る。
    /// `hand_camera` があれば、出力が終わるまでキューがその一時ファイルを持つ。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start_result_video(
        &mut self,
        sha256: [u8; 32],
        title: String,
        table: String,
        paths: &AppPaths,
        profile: &ProfileConfig,
        replay_slot: u8,
        hand_camera: Option<(
            bmz_camera::RecordingFile,
            crate::config::hand_camera::HandCameraConfig,
        )>,
        judge_plugin: Option<cli::ExportJudgePlugin>,
        result_values: cli::ExportResultValues,
    ) -> Result<()> {
        ensure!((1..=4).contains(&replay_slot), "replay slot must be 1..4");
        self.sync(paths, profile);
        self.check_options(profile)?;
        let output = output_path(paths, &self.output);
        let mut args = self.args(&profile.id, &output, false);
        // リプレイの出力はBATTLEと併用できない。
        args.retain(|arg| arg != cli::VIEWER_BATTLE_ARG);
        args.retain(|arg| !arg.starts_with("--replay-slot"));
        args.push(format!("--replay-slot={replay_slot}"));
        let profile = self.export_profile(paths, profile)?;
        let hand_camera = hand_camera.map(|(file, config)| HandCameraJob {
            spec: crate::hand_camera_recording::HandCameraExport {
                path: file.path().to_owned(),
                config,
            },
            _file: file,
        });
        self.enqueue(ExportRequest {
            chart: ActiveExport { sha256, title, inspect: false },
            paths: paths.clone(),
            table,
            output,
            use_default_directory: !Path::new(self.output.trim()).is_absolute(),
            args,
            profile,
            hand_camera,
            judge_plugin,
            result_values: Some(result_values),
        });
        Ok(())
    }

    fn export_profile(
        &self,
        paths: &AppPaths,
        current: &ProfileConfig,
    ) -> Result<QueuedExportProfile> {
        let mut profile = if let Some(id) = self.profile.as_deref().filter(|id| *id != current.id) {
            let root = crate::paths::resolve_profile_paths(paths, id)?;
            crate::config::load::load_profile_config(&root.profile_toml)
                .with_context(|| format!("cannot read profile {id}"))?
        } else {
            current.clone()
        };
        // The editable mirror is deserialized as K7. Keep the mode map and mirror in sync.
        profile.activate_play_mode(bmz_core::lane::KeyMode::K7);
        let ir_table_source_prefix = RianTableIdentity::from_ir_config(&profile.ir)
            .map(|identity| identity.source_prefix().to_owned());
        profile.ir = Default::default();
        Ok(QueuedExportProfile { profile_toml: toml::to_string(&profile)?, ir_table_source_prefix })
    }

    fn enqueue(&mut self, request: ExportRequest) {
        if self.is_running() {
            self.pending.push_back(request);
        } else {
            self.launch(request);
        }
    }

    fn launch(&mut self, mut request: ExportRequest) {
        let ActiveExport { sha256, .. } = request.chart;
        self.active = Some(request.chart.clone());
        let control = Arc::new(Mutex::new(ExportControl::default()));
        self.owner = Some(ExportOwner(control.clone()));
        let status = Arc::clone(&self.status);
        let on_finished = self.on_finished.clone();
        #[cfg(all(test, windows))]
        let test_worker = self.test_worker.clone();
        *status.lock().unwrap() = ExportStatus::Running { percent: 0, detail: String::new() };
        let result = std::thread::Builder::new().name("video-export".into()).spawn(move || {
            let result = (|| {
                let db = LibraryDatabase::open_read_only(&request.paths.library_db)?;
                let chart_id =
                    db.chart_id_by_sha256(sha256)?.context("chart is no longer in the library")?;
                let source = db.verified_chart_source(chart_id)?;
                ensure!(source.chart.sha256 == sha256, "chart changed in the library");
                let path = crate::chart_asset::canonical_chart_path(&source.path)?;
                let output = cli::resolve_video_output(
                    &request.output,
                    &request.table,
                    &source.chart.title,
                    &source.chart.subtitle,
                )?;
                let args = &mut request.args;
                // Validate the literal destination and the same option combinations as the CLI.
                let output_arg = args
                    .iter_mut()
                    .find(|arg| arg.starts_with("--output="))
                    .expect("output argument");
                *output_arg = format!(
                    "--output={}",
                    output.to_str().context("output path is not valid Unicode")?
                );
                args.push(path.to_str().context("chart path is not valid Unicode")?.to_owned());
                let command = cli::parse_command(args.iter())?;
                let Command::Export(options) = command else { unreachable!("export args") };
                let worker = Process::new(std::env::current_exe()?);
                #[cfg(all(test, windows))]
                let worker = test_worker.as_ref().map(|command| command()).unwrap_or(worker);
                run_export(worker, request, &options, &status, &control)
            })();
            let cancelled = {
                let mut control = control.lock().unwrap();
                control.process = None;
                control.cancelled
            };
            *status.lock().unwrap() = match result {
                Ok(status) => status,
                Err(_) if cancelled => ExportStatus::Cancelled,
                Err(error) => ExportStatus::Error(format!("{error:#}")),
            };
            if let Some(on_finished) = on_finished {
                on_finished();
            }
        });
        if let Err(error) = result {
            *self.status.lock().unwrap() = ExportStatus::Error(error.to_string());
            if let Some(on_finished) = &self.on_finished {
                on_finished();
            }
        }
    }
}

fn output_path(paths: &AppPaths, output: &str) -> PathBuf {
    let output = output.trim();
    let output = if output.is_empty() { cli::DEFAULT_VIDEO_OUTPUT } else { output };
    paths.data_dir.join("videos").join(output)
}

fn run_export(
    mut child: Process,
    request: ExportRequest,
    options: &cli::VideoExportOptions,
    status: &Mutex<ExportStatus>,
    control: &Mutex<ExportControl>,
) -> Result<ExportStatus> {
    // 手元の録画ファイルは、この関数を抜けるまで（出力が終わるまで）`request` が持つ。
    let hand_camera = request.hand_camera.as_ref().map(|job| job.spec.clone());
    let judge_plugin = request.judge_plugin.clone();
    let result_values = request.result_values.clone();
    let ExportRequest { chart, paths, args, profile, use_default_directory, .. } = request;
    let inspect = chart.inspect;
    let output_path = &options.output;
    ensure!(!control.lock().unwrap().cancelled, "video export cancelled");
    let workspace = if inspect {
        None
    } else {
        ensure_output_available(output_path, options.metadata, options.overwrite)?;
        let parent = output_path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        if use_default_directory {
            std::fs::create_dir_all(parent).context("could not create video output folder")?;
        }
        crate::disk_space::ensure_room_for_video(parent)?;
        Some(tempfile::Builder::new().prefix(".bmz-export-").tempdir_in(parent)?)
    };
    let mut payload = serde_json::to_vec(&QueuedExport {
        profile,
        workspace: workspace.as_ref().map(|dir| dir.path().to_owned()),
        hand_camera,
        judge_plugin,
        result_values,
    })?;
    payload.push(b'\n');
    child
        .arg(WORKER_ARG)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(if inspect { Stdio::piped() } else { Stdio::null() })
        .stderr(Stdio::piped());
    child
        .env("BMZ_RESOURCE_DIR", &paths.resource_dir)
        .env("BMZ_DATA_DIR", &paths.data_dir)
        .env("BMZ_CACHE_DIR", &paths.cache_dir)
        .env("BMZ_LOGS_DIR", &paths.logs_dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        child.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        child.process_group(0);
    }
    #[cfg(windows)]
    let job = crate::video_export::job::ExportJob::new()?;
    let mut child = child.spawn().context("could not launch BMZ Player")?;
    #[cfg(windows)]
    if let Err(error) = job.assign(&child) {
        drop(child.stdin.take());
        child.wait()?;
        return Err(error).context("could not attach video export to its job");
    }
    let mut input = child.stdin.take().expect("stdin is piped");
    let sent = input.write_all(&payload);
    let process = ExportProcess {
        #[cfg(windows)]
        _job: job,
        _input: input,
    };
    {
        let mut control = control.lock().unwrap();
        if !control.cancelled && sent.is_ok() {
            control.process = Some(process);
        }
    }
    if inspect {
        let output = child.wait_with_output().context("could not wait for BMZ Player")?;
        check_exit(output.status, &String::from_utf8_lossy(&output.stderr))?;
        sent.context("could not send video export request")?;
        return Ok(ExportStatus::Inspected(String::from_utf8_lossy(&output.stdout).into_owned()));
    }

    let mut diagnostic = String::new();
    let mut encoder_name = None;
    let mut video_size = None;
    let mut stderr = BufReader::new(child.stderr.take().expect("stderr is piped"));
    let mut line = Vec::new();
    let read_result = loop {
        line.clear();
        match stderr.read_until(b'\n', &mut line) {
            Ok(0) => break Ok(()),
            Ok(_) => {
                let line = String::from_utf8_lossy(&line);
                let line = line.trim();
                if line.starts_with("Error:") {
                    diagnostic = line.to_owned();
                } else if let Some(name) = line.strip_prefix("Video encoder: ") {
                    encoder_name = Some(name.to_owned());
                    if let ExportStatus::Running { percent, detail } = &mut *status.lock().unwrap()
                    {
                        *percent = 0;
                        detail.clear();
                        detail.push_str(name);
                    }
                } else if let Some(size) = line.strip_prefix(VIDEO_SIZE_LINE) {
                    video_size = Some(size.to_owned());
                } else if line.starts_with(FITTING_LINE) {
                    if let ExportStatus::Running { percent, detail } = &mut *status.lock().unwrap()
                    {
                        *percent = 99;
                        line.clone_into(detail);
                    }
                } else if let Some((detail, percent)) = export_progress(line)
                    && let ExportStatus::Running { percent: last, detail: message } =
                        &mut *status.lock().unwrap()
                {
                    *last = (*last).max(percent);
                    *message = encoder_name
                        .as_ref()
                        .map_or_else(|| detail.to_owned(), |name| format!("{name} | {detail}"));
                } else if !diagnostic.is_empty() && diagnostic.len() < 3_500 {
                    diagnostic.push('\n');
                    diagnostic.push_str(line);
                }
            }
            Err(error) => break Err(error),
        }
    };
    drop(stderr);
    if read_result.is_err() {
        control.lock().unwrap().process = None;
    }
    let exit_status = child.wait();
    control.lock().unwrap().process = None;
    check_exit(exit_status?, &diagnostic)?;
    sent.context("could not send video export request")?;
    read_result.context("could not read BMZ Player output")?;
    let staged = workspace.as_ref().expect("export staging folder").path().join(STAGED_OUTPUT);
    Ok(match publish_queued_export(&staged, options, control)? {
        ExportStatus::Exported(path, _) => ExportStatus::Exported(path, video_size),
        status => status,
    })
}

/// Lines the export process writes for `--max-size`.
const VIDEO_SIZE_LINE: &str = "Video size: ";
const FITTING_LINE: &str = "Fitting file size: ";

fn progress_detail(detail: &str, text: Localizer) -> String {
    match detail.strip_prefix(FITTING_LINE) {
        Some(step) => format!("{} · {step}", text.text("chart-tools-fitting-size")),
        None => detail.to_owned(),
    }
}

fn publish_queued_export(
    staged: &Path,
    options: &cli::VideoExportOptions,
    control: &Mutex<ExportControl>,
) -> Result<ExportStatus> {
    let output_path = &options.output;
    let publication = ExportPublication::acquire(
        output_path,
        Some(&|| {
            ensure!(!control.lock().unwrap().cancelled, "video export cancelled");
            Ok(())
        }),
    )?;
    {
        let mut control = control.lock().unwrap();
        ensure!(!control.cancelled, "video export cancelled");
        control.publishing = true;
    }
    ensure_output_available(output_path, options.metadata, options.overwrite)?;
    let staged_metadata = options.metadata.then(|| staged.with_extension("export.json"));
    publication.publish(staged, staged_metadata.as_deref(), options.overwrite)?;
    Ok(ExportStatus::Exported(output_path.display().to_string(), None))
}

fn export_progress(line: &str) -> Option<(&str, u8)> {
    if !line.contains(" frames | ") {
        return None;
    }
    let (detail, percent) = line.rsplit_once(" | ")?;
    let percent = percent.strip_suffix('%')?.parse::<u8>().ok()?.min(99);
    Some((detail, percent))
}

fn check_exit(status: ExitStatus, diagnostic: &str) -> Result<()> {
    ensure!(status.success(), "BMZ Player ({status})\n{}", diagnostic.trim());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelling_a_publication_lock_wait_leaves_files_untouched_and_allows_the_next_export() {
        let root = tempfile::tempdir().unwrap();
        let staged = root.path().join("ready.mp4");
        std::fs::write(&staged, "video").unwrap();
        std::fs::write(staged.with_extension("export.json"), "metadata").unwrap();
        let Command::Export(mut options) =
            cli::parse_command(["export", "video", "chart.bms"]).unwrap()
        else {
            panic!("expected export");
        };
        options.output = root.path().join("locked.mp4");
        options.metadata = true;
        let held = ExportPublication::acquire(&options.output, None).unwrap();
        let control = Arc::new(Mutex::new(ExportControl::default()));
        let owner = ExportOwner(Arc::clone(&control));
        let (started, start) = std::sync::mpsc::channel();
        let (done, finished) = std::sync::mpsc::channel();
        let worker = std::thread::spawn({
            let options = options.clone();
            let staged = staged.clone();
            let control = Arc::clone(&control);
            move || {
                started.send(()).unwrap();
                done.send(publish_queued_export(&staged, &options, &control)).unwrap();
            }
        });
        start.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(
            finished.recv_timeout(Duration::from_millis(100)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        ));
        assert!(!control.lock().unwrap().publishing);
        owner.cancel();
        let error = finished.recv_timeout(Duration::from_secs(2)).unwrap().err().unwrap();
        assert_eq!(error.to_string(), "video export cancelled");
        worker.join().unwrap();
        assert!(!options.output.exists());
        assert!(!options.output.with_extension("export.json").exists());

        let next_options =
            cli::VideoExportOptions { output: root.path().join("next.mp4"), ..options.clone() };
        let result =
            publish_queued_export(&staged, &next_options, &Mutex::new(ExportControl::default()));
        assert!(matches!(result, Ok(ExportStatus::Exported(..))));
        assert_eq!(std::fs::read_to_string(&next_options.output).unwrap(), "video");
        assert_eq!(
            std::fs::read_to_string(next_options.output.with_extension("export.json")).unwrap(),
            "metadata"
        );
        drop(held);
    }

    #[test]
    fn export_form_preserves_values_and_uses_cli_validation() {
        let mut form = VideoExportPanel {
            profile: Some("other".into()),
            metadata: true,
            ..Default::default()
        };
        form.values.insert("--fps", "60000/1001".into());
        form.values.insert("--replay-slot", "4".into());
        form.values.insert("--ffmpeg-mux-args", r#"-metadata title="queued take""#.into());
        let parse = |form: &VideoExportPanel| {
            let mut args = form.args("current", Path::new("out file.mp4"), false);
            args.push("sample chart.bms".into());
            cli::parse_cli_command(args)
        };
        let invocation = parse(&form).unwrap();
        let Command::Export(options) = invocation.command else { panic!("expected export") };
        assert_eq!(invocation.profile_id.as_deref(), Some("other"));
        assert_eq!(options.output, Path::new("out file.mp4"));
        assert_eq!(options.replay_slot, Some(4));
        assert_eq!(options.fps, cli::FrameRate { numerator: 60_000, denominator: 1_001 });
        assert_eq!(options.encoder, cli::VideoEncoder::Auto);
        assert_eq!(options.ffmpeg_mux_args, ["-metadata", "title=queued take"]);
        assert!(options.metadata);
        assert!(!options.overwrite);
        form.values.insert("--seed", "42".into());
        assert!(parse(&form).is_err());
    }

    #[test]
    fn video_export_queue_preserves_the_selected_profiles_ir_table_memberships() {
        use crate::config::{profile_config::IrProviderConfig, save::save_profile_config};
        use crate::difficulty_table::{FetchedDifficultyTable, FetchedTableEntry};
        use crate::screens::select_model::{SelectItem, load_select_items_in_table_level};
        use crate::storage::{common::hash_to_hex, import::import_chart_file};

        let data = crate::bootstrap::profile_tests::ProfileTestDir::new();
        let mut boot = data.boot();
        let chart_path = data.paths.data_dir.join("chart.bms");
        std::fs::write(&chart_path, "#TITLE Queued export\n#BPM 120\n#00111:01\n").unwrap();
        let imported = import_chart_file(&mut boot.library_db, &chart_path, None, None, 0).unwrap();
        let sha256 = imported.chart.identity.file_sha256;
        let mut current = boot.profile_config.clone();
        // BMS-IR fork: BMS-IR is the only provider that survives profile normalization.
        let mut provider = IrProviderConfig::bms_ir();
        provider.enabled = true;
        provider.provider_key = provider.provider.clone();
        provider.account_id = "current".into();
        current.ir.primary_provider = provider.provider_key.clone();
        current.ir.providers = vec![provider];
        let mut other = current.clone();
        other.id = "other".into();
        other.ir.providers[0].account_id = "other".into();
        let other_paths = crate::paths::resolve_profile_paths(&data.paths, &other.id).unwrap();
        save_profile_config(&other_paths.profile_toml, &other).unwrap();

        let store_table = |db: &mut LibraryDatabase, profile: &ProfileConfig, level: &str| {
            let account = RianTableIdentity::from_ir_config(&profile.ir).unwrap();
            let source_url = format!("{}table", account.source_prefix());
            db.upsert_difficulty_table(&FetchedDifficultyTable {
                source_url: source_url.clone(),
                head_url: source_url.clone(),
                name: "IR table".into(),
                symbol: "sl".into(),
                level_order: Vec::new(),
                entries: vec![FetchedTableEntry {
                    level: level.into(),
                    sha256: hash_to_hex(&sha256),
                    ..Default::default()
                }],
                courses: Vec::new(),
                fetched_at: 1,
            })
            .unwrap();
            source_url
        };
        let source = store_table(&mut boot.library_db, &current, "07");
        let other_source = store_table(&mut boot.library_db, &other, "08");
        let rows = load_select_items_in_table_level(
            &boot.library_db,
            &boot.score_db,
            &source,
            "07",
            crate::ln_policy::LnPolicySetting::AutoLn,
        )
        .unwrap();
        let [SelectItem::Chart(row)] = rows.as_slice() else { panic!("expected chart row") };
        assert!(row.in_library());

        let mut panel = VideoExportPanel {
            active: Some(ActiveExport { sha256, title: "Busy".into(), inspect: false }),
            ..Default::default()
        };
        panel.start(row, &data.paths, &current, false).unwrap();
        panel.profile = Some(other.id.clone());
        panel.start(row, &data.paths, &current, false).unwrap();
        // The worker uses the queued profile rather than rereading a changed account.
        other.ir.providers.clear();
        save_profile_config(&other_paths.profile_toml, &other).unwrap();

        for (source_url, label) in [(&source, "sl07"), (&other_source, "sl08")] {
            let mut request = panel.pending.pop_front().unwrap();
            request.args.push(chart_path.to_str().unwrap().into());
            let invocation = cli::parse_cli_command(request.args).unwrap();
            let Command::Export(mut options) = invocation.command else {
                panic!("expected export")
            };
            let payload = serde_json::to_vec(&QueuedExport {
                profile: request.profile,
                workspace: None,
                hand_camera: None,
                judge_plugin: None,
                result_values: None,
            })
            .unwrap();
            let queued: QueuedExport = serde_json::from_slice(&payload).unwrap();
            let profile: ProfileConfig = toml::from_str(&queued.profile.profile_toml).unwrap();
            assert!(RianTableIdentity::from_ir_config(&profile.ir).is_none());
            let memberships = crate::video_export::queued_difficulty_tables_for_test(
                &mut options,
                &data.paths,
                invocation.profile_id.as_deref(),
                queued.profile,
            )
            .unwrap();
            assert_eq!(memberships.joined(), label);
            assert_eq!(&memberships.entries()[0].source_url, source_url);
        }
    }

    #[test]
    fn video_export_runs_in_queue_order_after_success_and_failure() {
        let data = crate::bootstrap::profile_tests::ProfileTestDir::new();
        let (tx, rx) = std::sync::mpsc::channel();
        let mut form = VideoExportPanel::new(move || tx.send(()).unwrap());
        form.active = Some(ActiveExport { sha256: [1; 32], title: "First".into(), inspect: false });
        *form.status.lock().unwrap() = ExportStatus::Running { percent: 42, detail: String::new() };
        let text = Localizer::new(crate::i18n::AppLocale::En);
        for (index, profile, output) in [(2, "second", "two.mp4"), (3, "third", "three.mp4")] {
            let output = PathBuf::from(output);
            form.values.insert("--ffmpeg-mux-args", format!(r#"-metadata title="{profile} take""#));
            form.enqueue(ExportRequest {
                chart: ActiveExport { sha256: [index; 32], title: profile.into(), inspect: false },
                paths: data.paths.clone(),
                table: String::new(),
                args: form.args(profile, &output, false),
                output,
                use_default_directory: true,
                profile: QueuedExportProfile {
                    profile_toml: String::new(),
                    ir_table_source_prefix: None,
                },
                hand_camera: None,
                judge_plugin: None,
                result_values: None,
            });
        }
        assert_eq!(
            form.chart_progress(),
            Some(([1; 32], SelectRowTaskProgress { fraction: 0.42, lamp: 4 }))
        );
        assert!(form.poll(text).is_none());
        assert_eq!(form.pending.len(), 2);
        assert!(rx.try_recv().is_err());
        let third_args = form.args("third", Path::new("three.mp4"), false);
        form.values.insert("--ffmpeg-mux-args", "-metadata title=edited".into());

        *form.status.lock().unwrap() = ExportStatus::Exported("one.mp4".into(), None);
        assert!(form.poll(text).unwrap().contains("one.mp4"));
        assert_eq!(form.active.as_ref().unwrap().sha256, [2; 32]);
        assert_eq!(form.pending[0].args, third_args);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(form.poll(text).unwrap().contains("second"));
        assert_eq!(form.active.as_ref().unwrap().sha256, [3; 32]);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(form.poll(text).unwrap().contains("third"));
        assert!(!form.is_running());
        assert!(form.pending.is_empty());
        assert!(form.chart_progress().is_none());
    }

    #[test]
    fn queued_result_video_keeps_the_hand_camera_file_until_it_is_dropped() {
        let data = crate::bootstrap::profile_tests::ProfileTestDir::new();
        let temp = tempfile::tempdir().unwrap();
        let recorder =
            bmz_camera::HandcamRecorder::start(temp.path(), bmz_camera::RecorderConfig::default())
                .unwrap();
        let file = recorder.finish().unwrap();
        let path = file.path().to_owned();
        let mut form = VideoExportPanel::new(|| {});
        // 先の出力が動いている間は、待機に入る。
        form.active = Some(ActiveExport { sha256: [1; 32], title: "First".into(), inspect: false });
        *form.status.lock().unwrap() = ExportStatus::Running { percent: 1, detail: String::new() };
        form.start_result_video(
            [2; 32],
            "Second".into(),
            String::new(),
            &data.paths,
            &ProfileConfig::new_default("default", "Result video test", 0),
            3,
            Some((file, Default::default())),
            None,
            Default::default(),
        )
        .unwrap();
        assert_eq!(form.pending.len(), 1);
        let request = &form.pending[0];
        assert!(request.args.iter().any(|arg| arg == "--replay-slot=3"));
        assert_eq!(request.hand_camera.as_ref().unwrap().spec.path, path);
        // 待機中も、出力が終わるまで一時ファイルは残る。
        assert!(path.exists());
        // 取り消し・アプリ終了でキューを捨てると、一時ファイルも消える。
        form.shutdown();
        assert!(!path.exists());
    }

    #[test]
    fn result_video_without_a_recording_queues_a_plain_replay_export() {
        let data = crate::bootstrap::profile_tests::ProfileTestDir::new();
        let mut form = VideoExportPanel::new(|| {});
        form.active = Some(ActiveExport { sha256: [1; 32], title: "First".into(), inspect: false });
        *form.status.lock().unwrap() = ExportStatus::Running { percent: 1, detail: String::new() };
        form.battle = true;
        form.start_result_video(
            [2; 32],
            "Second".into(),
            String::new(),
            &data.paths,
            &ProfileConfig::new_default("default", "Result video test", 0),
            1,
            None,
            None,
            Default::default(),
        )
        .unwrap();
        let request = &form.pending[0];
        assert!(request.hand_camera.is_none());
        assert!(request.judge_plugin.is_none());
        // リプレイの出力はBATTLEと併用できないため、外す。
        assert!(!request.args.iter().any(|arg| arg == cli::VIEWER_BATTLE_ARG));
        assert!(
            form.start_result_video(
                [2; 32],
                "Second".into(),
                String::new(),
                &data.paths,
                &ProfileConfig::new_default("default", "Result video test", 0),
                5,
                None,
                None,
                Default::default(),
            )
            .is_err()
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires NVIDIA DX12, FFmpeg and BMZ_TEST_NVENC_WORKER built with BMZ_NVENC_FAULT_TEST"]
    fn nvenc_cleanup_faults_fall_back_and_advance_the_export_queue() {
        run_nvenc_queue_faults(
            &[
                ("eos", "EOS rejected"),
                ("fence", "EOS accepted without advancing output fence"),
                ("lock", "lock rejected"),
                ("device", "D3D12 device removed"),
            ],
            false,
            None,
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires BMZ_TEST_NVENC_WORKER and BMZ_TEST_NVENC_OCCUPIED_SESSIONS set to the session limit minus one"]
    fn nvenc_last_session_can_be_reused_by_readback_and_the_next_job() {
        let occupied: u32 =
            std::env::var("BMZ_TEST_NVENC_OCCUPIED_SESSIONS").unwrap().parse().unwrap();
        let assert_occupied = || {
            let sessions = Process::new("nvidia-smi")
                .args(["--query-gpu=encoder.stats.sessionCount", "--format=csv,noheader"])
                .output()
                .unwrap();
            assert!(sessions.status.success());
            assert_eq!(
                String::from_utf8(sessions.stdout).unwrap().trim().parse::<u32>().unwrap(),
                occupied
            );
        };
        assert!(occupied > 0);
        assert_occupied();
        run_nvenc_queue_faults(&[("eos", "EOS rejected")], true, None);
        assert_occupied();
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires NVIDIA DX12, FFmpeg and BMZ_TEST_NVENC_WORKER built with BMZ_NVENC_FAULT_TEST"]
    fn cancelling_video_export_stops_its_processes_and_runs_the_next_job() {
        run_nvenc_queue_faults(
            &[("eos", "awaiting input replacement")],
            false,
            Some(QueueStop::CancelActive),
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires NVIDIA DX12, FFmpeg and BMZ_TEST_NVENC_WORKER built with BMZ_NVENC_FAULT_TEST"]
    fn stopping_the_game_cancels_the_active_and_waiting_export_jobs() {
        run_nvenc_queue_faults(
            &[("eos", "awaiting input replacement")],
            false,
            Some(QueueStop::Shutdown),
        );
    }

    #[cfg(windows)]
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum QueueStop {
        CancelActive,
        Shutdown,
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a GPU, external FFmpeg with libx264 and BMZ_TEST_NVENC_WORKER"]
    fn ffmpeg_option_failure_preserves_previous_output_and_advances_queue() {
        use std::fs;

        let temp = tempfile::tempdir().unwrap();
        let (paths, profile, sha256) = export_queue_fixture(temp.path());
        let executable = PathBuf::from(std::env::var_os("BMZ_TEST_NVENC_WORKER").unwrap());
        let ffmpeg = std::env::var("BMZ_TEST_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
        let (tx, rx) = std::sync::mpsc::channel();
        let mut panel = VideoExportPanel::new(move || tx.send(()).unwrap());
        panel.test_worker = Some(Arc::new(move || Process::new(&executable)));
        panel.overwrite = true;
        panel.metadata = true;
        panel.values.extend([
            ("--resolution", "320x180".into()),
            ("--fps", "12".into()),
            ("--encoder", "software".into()),
            ("--ffmpeg", ffmpeg),
        ]);
        let first = temp.path().join("existing.mp4");
        let sidecar = first.with_extension("export.json");
        let second = temp.path().join("next.mp4");
        fs::write(&first, "before").unwrap();
        fs::write(&sidecar, "before JSON").unwrap();
        for (title, output, video_args) in
            [("bad", &first, "-preset bmz-invalid-preset"), ("good", &second, "-preset ultrafast")]
        {
            panel.values.insert("--ffmpeg-video-args", video_args.into());
            panel.values.insert("--ffmpeg-mux-args", format!("-metadata title={title}"));
            panel.enqueue(ExportRequest {
                chart: ActiveExport { sha256, title: title.into(), inspect: false },
                paths: paths.clone(),
                table: String::new(),
                output: output.clone(),
                use_default_directory: false,
                args: panel.args("default", output, false),
                profile: panel.export_profile(&paths, &profile).unwrap(),
            });
        }
        assert_eq!(panel.pending.len(), 1);
        panel.values.insert("--ffmpeg-mux-args", "-metadata title=edited".into());
        let text = Localizer::new(crate::i18n::AppLocale::En);
        rx.recv_timeout(Duration::from_secs(35)).unwrap();
        let error = panel.poll(text).unwrap();
        assert!(error.contains("bmz-invalid-preset"), "{error}");
        assert_eq!(fs::read_to_string(first).unwrap(), "before");
        assert_eq!(fs::read_to_string(sidecar).unwrap(), "before JSON");
        rx.recv_timeout(Duration::from_secs(35)).unwrap();
        let message = panel.poll(text).unwrap();
        assert!(second.is_file(), "{message}");
        let metadata: serde_json::Value =
            serde_json::from_slice(&fs::read(second.with_extension("export.json")).unwrap())
                .unwrap();
        assert_eq!(
            metadata["options"]["ffmpeg_mux_args"],
            serde_json::json!(["-metadata", "title=good"])
        );
        assert!(!panel.is_running());
    }

    #[cfg(windows)]
    fn export_queue_fixture(root: &Path) -> (AppPaths, ProfileConfig, [u8; 32]) {
        use crate::{
            config::{profile_config::ProfileConfig, save::save_profile_config},
            storage::{
                import::import_chart_file,
                migration::{LIBRARY_MIGRATIONS, run_migrations},
            },
        };
        use std::fs;

        let resources =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data").canonicalize().unwrap();
        let paths = AppPaths::from_dirs(
            resources,
            root.join("data"),
            root.join("cache"),
            root.join("logs"),
        );
        let profile_path = paths.data_dir.join("profiles/default/profile.toml");
        fs::create_dir_all(profile_path.parent().unwrap()).unwrap();
        let mut profile = ProfileConfig::new_default("default", "Export queue test", 0);
        profile.skin = Default::default();
        save_profile_config(&profile_path, &profile).unwrap();
        let chart = root.join("chart.bms");
        fs::write(&chart, "#TITLE Queue fault test\n#BPM 240\n#00111:0100\n").unwrap();
        let mut db = LibraryDatabase::open(&paths.library_db).unwrap();
        run_migrations(db.conn_mut(), LIBRARY_MIGRATIONS).unwrap();
        let imported = import_chart_file(&mut db, &chart, None, Some(42), 0).unwrap();
        (paths, profile, imported.chart.identity.file_sha256)
    }

    #[cfg(windows)]
    fn run_nvenc_queue_faults(
        cases: &[(&'static str, &str)],
        require_nvenc: bool,
        stop: Option<QueueStop>,
    ) {
        use crate::config::save::save_profile_config;
        use std::fs;

        let executable = PathBuf::from(std::env::var_os("BMZ_TEST_NVENC_WORKER").unwrap());
        let ffmpeg = std::env::var("BMZ_TEST_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let (paths, profile, sha256) = export_queue_fixture(root);
        let profile_path = paths.data_dir.join("profiles/default/profile.toml");
        for &(fault, expected_trace) in cases {
            let trace = root.join(format!("{fault}.log"));
            let (tx, rx) = std::sync::mpsc::channel();
            let mut panel = VideoExportPanel::new(move || {
                let _ = tx.send(());
            });
            let executable = executable.clone();
            let trace_path = trace.clone();
            let resume = root.join("never-resume");
            panel.test_worker = Some(Arc::new(move || {
                let mut worker = Process::new(&executable);
                worker
                    .env_remove("BMZ_VIDEO_EXPORT_DISABLE_DX12_NVENC")
                    .env("BMZ_TEST_NVENC_FAULT", fault)
                    .env("BMZ_TEST_NVENC_TRACE", &trace_path);
                if stop.is_some() {
                    worker.env("BMZ_TEST_NVENC_RESUME", &resume);
                }
                worker
            }));
            panel.metadata = true;
            panel.values.insert("--resolution", "320x180".into());
            panel.values.insert("--fps", "12".into());
            panel.values.insert("--seed", "42".into());
            panel.values.insert("--ffmpeg", ffmpeg.clone());
            let first = paths.data_dir.join("videos/nested").join(format!("{fault}-first.mp4"));
            let second = root.join(format!("{fault}-second.mp4"));
            let old_video = b"previous video";
            let old_metadata = b"previous metadata";
            if stop == Some(QueueStop::CancelActive) {
                panel.overwrite = true;
                fs::create_dir_all(first.parent().unwrap()).unwrap();
                fs::write(&first, old_video).unwrap();
                fs::write(first.with_extension("export.json"), old_metadata).unwrap();
            }
            let (first_encoder, second_encoder) =
                if require_nvenc { ("nvenc", "nvenc") } else { ("auto", "software") };
            for (title, output, encoder, use_default_directory) in
                [("first", &first, first_encoder, true), ("second", &second, second_encoder, false)]
            {
                panel.values.insert("--encoder", encoder.into());
                let mut snapshot = profile.clone();
                snapshot.play.random = crate::config::profile_config::RandomOptionConfig::Mirror;
                snapshot.play.gauge = crate::config::profile_config::GaugeTypeConfig::Hard;
                snapshot.play.assist.long_note_rate = 0.9602786670950857;
                snapshot.lane.hispeed = 2.5;
                panel.enqueue(ExportRequest {
                    chart: ActiveExport { sha256, title: title.into(), inspect: false },
                    paths: paths.clone(),
                    table: String::new(),
                    output: output.clone(),
                    use_default_directory,
                    args: panel.args("default", output, false),
                    profile: panel.export_profile(&paths, &snapshot).unwrap(),
                });
            }
            assert_eq!(panel.pending.len(), 1);
            let mut changed = profile.clone();
            changed.play.random = crate::config::profile_config::RandomOptionConfig::Random;
            save_profile_config(&profile_path, &changed).unwrap();
            let text = Localizer::new(crate::i18n::AppLocale::En);
            if let Some(stop) = stop {
                let shutdown = stop == QueueStop::Shutdown;
                let deadline = std::time::Instant::now() + Duration::from_secs(15);
                while !fs::read_to_string(&trace).is_ok_and(|trace| trace.contains(expected_trace))
                {
                    assert!(std::time::Instant::now() < deadline, "export did not reach the pause");
                    std::thread::sleep(Duration::from_millis(20));
                }
                if shutdown {
                    panel.shutdown();
                } else {
                    panel.owner.as_ref().unwrap().cancel();
                }
                rx.recv_timeout(Duration::from_secs(5)).expect("cancelled export did not exit");
                assert!(matches!(*panel.status.lock().unwrap(), ExportStatus::Cancelled));
                panel.poll(text);
                if shutdown {
                    assert!(!first.exists());
                    assert!(!first.with_extension("export.json").exists());
                } else {
                    assert_eq!(fs::read(&first).unwrap(), old_video);
                    assert_eq!(
                        fs::read(first.with_extension("export.json")).unwrap(),
                        old_metadata
                    );
                }
                assert!(fs::read_dir(first.parent().unwrap()).unwrap().all(|entry| {
                    !entry.unwrap().file_name().to_string_lossy().starts_with(".bmz-export-")
                }));
                if shutdown {
                    assert!(!panel.is_running());
                    assert!(panel.pending.is_empty());
                    assert!(!second.exists());
                    continue;
                }
            }
            for output in [&first, &second] {
                if stop.is_some() && output == &first {
                    continue;
                }
                rx.recv_timeout(Duration::from_secs(35))
                    .unwrap_or_else(|_| panic!("{fault} queue timed out"));
                let message = panel.poll(text).unwrap();
                assert!(output.is_file(), "{fault}: {message}");
                let metadata_json =
                    fs::read_to_string(output.with_extension("export.json")).unwrap();
                assert!(metadata_json.contains(r#""long_note_rate": 0.9602786670950857"#));
                let metadata: serde_json::Value = serde_json::from_str(&metadata_json).unwrap();
                assert_eq!(metadata["video_transport"], "readback", "{fault}");
                assert_eq!(
                    metadata["applied_arrange"]["p1"],
                    crate::select_options::ArrangeOption::Mirror.as_str()
                );
                assert_eq!(metadata["play_settings"]["gauge"], "Hard");
                assert_eq!(metadata["lane_settings"]["classic_hispeed"], 2.5);
                assert_eq!(metadata["options"]["output"], output.to_str().unwrap(), "{fault}");
                if require_nvenc {
                    assert_eq!(metadata["video_encoder"], "h264_nvenc", "{fault}");
                }
                let frames = metadata["frames"].as_u64().unwrap();
                assert!(frames > 2);
                eprintln!("{fault}: {} exported via readback ({frames} frames)", output.display());
            }
            assert!(!panel.is_running());
            assert!(panel.pending.is_empty());

            let trace = fs::read_to_string(trace).unwrap();
            assert!(trace.contains(expected_trace), "{fault}: {trace}");
            if fault != "device" && stop.is_none() {
                let expected_locks = if fault == "lock" { 2 } else { 0 };
                assert_eq!(trace.matches("lock rejected").count(), expected_locks);
            }
            assert!(!trace.contains("unmap after failed lock"), "{fault}: {trace}");
            eprintln!("{fault} injection trace:\n{trace}");
        }
    }

    #[test]
    fn file_size_settings_are_checked_before_queueing() {
        let mut form = VideoExportPanel::default();
        form.values.insert("--bitrate", "8000".into());
        assert!(form.check_size_options().is_ok());
        form.values.insert("--max-size", "20".into());
        assert!(form.check_size_options().is_err());
        form.values.remove("--bitrate");
        assert!(form.check_size_options().is_ok());
        assert!(form.args("default", Path::new("a.mp4"), false).contains(&"--max-size=20".into()));
        form.values.insert("--codec", "av1".into());
        assert!(form.check_size_options().is_err());
        form.values.remove("--codec");
        form.custom_size = true;
        form.values.insert("--max-size", " ".into());
        assert!(form.check_size_options().is_err());
    }

    fn test_paths(root: &Path) -> AppPaths {
        AppPaths::from_dirs(
            root.join("res"),
            root.join("data"),
            root.join("cache"),
            root.join("logs"),
        )
    }

    fn test_profile(id: &str) -> ProfileConfig {
        ProfileConfig::new_default(id, "Video export", 0)
    }

    /// 画面を1フレーム描いて、プロファイルが書き換わったかを返す。
    fn show_page(
        panel: &mut VideoExportPanel,
        paths: &AppPaths,
        profile: &mut ProfileConfig,
    ) -> bool {
        let mut changed = false;
        let _ = egui::Context::default().run_ui(Default::default(), |ui| {
            changed |= panel.show(
                ui,
                None,
                paths,
                profile,
                &Clone::clone,
                &mut crate::ui::ProfileSummariesCache::default(),
                Localizer::new(crate::i18n::AppLocale::En),
            );
        });
        changed
    }

    #[test]
    fn untouched_page_limits_the_size_and_fetches_the_ir_ranking_without_writing() {
        let root = tempfile::tempdir().unwrap();
        let mut profile = test_profile("default");
        let mut panel = VideoExportPanel::default();
        assert!(!show_page(&mut panel, &test_paths(root.path()), &mut profile));
        assert!(profile.video_export.is_default());
        let args = panel.args("default", Path::new("a.mp4"), false);
        assert!(args.contains(&"--max-size=20".into()), "{args:?}");
        assert!(args.contains(&"--ir-ranking".into()), "{args:?}");
        // 既定のままの設定は profile.toml に書かない。
        assert!(!toml::to_string(&profile).unwrap().contains("video_export"));
        // 画面の既定だけで、CLI の既定は変えない。
        let Command::Export(cli) = cli::parse_command(["export", "video", "chart.bms"]).unwrap()
        else {
            panic!("expected export");
        };
        assert_eq!((cli.max_size_mb, cli.ir_ranking), (None, false));
    }

    #[test]
    fn saved_settings_return_after_reloading_the_profile_without_chart_values() {
        let root = tempfile::tempdir().unwrap();
        let paths = test_paths(root.path());
        let path = root.path().join("profile.toml");
        let mut profile = test_profile("default");
        let mut panel = VideoExportPanel::default();
        show_page(&mut panel, &paths, &mut profile);
        for (flag, value) in [
            ("--resolution", "1280x720"),
            ("--fps", "30"),
            ("--codec", "h264"),
            ("--encoder", "software"),
            ("--max-size", "33"),
            ("--result", "off"),
            ("--result-seconds", "8"),
            ("--arrange", "mirror"),
            ("--hispeed", "2.5"),
            ("--ffmpeg-mux-args", "-metadata title=x"),
            ("--replay-slot", "2"),
            ("--seed", "42"),
        ] {
            panel.values.insert(flag, value.into());
        }
        panel.custom_size = true;
        panel.output = "song.mp4".into();
        panel.overwrite = true;
        panel.metadata = true;
        panel.battle = true;
        panel.ir_ranking = false;
        assert!(show_page(&mut panel, &paths, &mut profile));
        // 同じ内容のフレームは、書き換えない。
        assert!(!show_page(&mut panel, &paths, &mut profile));
        crate::config::save::save_profile_config(&path, &profile).unwrap();

        let mut loaded = crate::config::load::load_profile_config(&path).unwrap();
        assert_eq!(loaded.video_export, profile.video_export);
        let mut restarted = VideoExportPanel::default();
        assert!(!show_page(&mut restarted, &paths, &mut loaded));
        assert_eq!(restarted.settings(), panel.settings());
        assert_eq!(restarted.value("--hispeed"), "2.5");
        assert!(restarted.custom_size && restarted.metadata && restarted.battle);
        assert!(!restarted.ir_ranking);
        for flag in ["--replay-slot", "--seed"] {
            assert_eq!(restarted.value(flag), "", "{flag}");
        }
        assert_eq!(restarted.output, "");
        assert!(!restarted.overwrite);

        // 「指定なし」も、既定の 20MB に戻らず残る。
        restarted.values.insert("--max-size", String::new());
        restarted.custom_size = false;
        assert!(show_page(&mut restarted, &paths, &mut loaded));
        crate::config::save::save_profile_config(&path, &loaded).unwrap();
        let mut again = crate::config::load::load_profile_config(&path).unwrap();
        let mut panel = VideoExportPanel::default();
        show_page(&mut panel, &paths, &mut again);
        assert_eq!(panel.value("--max-size"), "");
    }

    #[test]
    fn broken_saved_values_fall_back_to_the_defaults() {
        let root = tempfile::tempdir().unwrap();
        let paths = test_paths(root.path());
        let path = root.path().join("profile.toml");
        let mut text = toml::to_string(&test_profile("default")).unwrap();
        text.push_str(
            r#"
[video_export]
max_size_mb = "huge"
custom_size = true
ir_ranking = "yes"
metadata = 3
profile = "deleted"

[video_export.options]
encoder = "gone-encoder"
codec = "vp9"
fps = "0"
resolution = 1080
bitrate = "fast"
result = "maybe"
ffmpeg-mux-args = "-y"
unknown-option = "1"
seed = "7"
arrange = "mirror"
"#,
        );
        std::fs::write(&path, &text).unwrap();
        let mut profile = crate::config::load::load_profile_config(&path).unwrap();
        let mut panel = VideoExportPanel::default();
        show_page(&mut panel, &paths, &mut profile);
        let expected = VideoExportSettings {
            options: [("arrange".to_owned(), "mirror".to_owned())].into(),
            ..Default::default()
        };
        assert_eq!(panel.settings(), expected);
        assert_eq!(profile.video_export, expected);
        assert_eq!(panel.value("--seed"), "");

        // 項目がテーブルでなくても、プロファイルは読める。
        let mut text = toml::to_string(&test_profile("default")).unwrap();
        text.insert_str(0, "video_export = 5\n");
        std::fs::write(&path, text).unwrap();
        let profile = crate::config::load::load_profile_config(&path).unwrap();
        assert!(profile.video_export.is_default());
    }

    #[test]
    fn switching_profiles_replaces_the_saved_inputs() {
        let root = tempfile::tempdir().unwrap();
        let paths = test_paths(root.path());
        let mut first = test_profile("first");
        let mut second = test_profile("second");
        second.video_export.options.insert("fps".into(), "120".into());
        let mut panel = VideoExportPanel::default();
        show_page(&mut panel, &paths, &mut first);
        panel.values.insert("--fps", "30".into());
        panel.output = "kept.mp4".into();
        show_page(&mut panel, &paths, &mut first);
        assert!(!show_page(&mut panel, &paths, &mut second));
        assert_eq!(panel.value("--fps"), "120");
        assert_eq!(panel.output, "kept.mp4");
        assert!(!show_page(&mut panel, &paths, &mut first));
        assert_eq!(panel.value("--fps"), "30");
    }

    #[test]
    fn shortcut_and_result_video_use_the_saved_settings_before_the_page_is_opened() {
        let data = crate::bootstrap::profile_tests::ProfileTestDir::new();
        let mut profile = test_profile("default");
        profile.video_export.options.insert("fps".into(), "30".into());
        let mut panel = VideoExportPanel::new(|| {});
        panel.active = Some(ActiveExport { sha256: [1; 32], title: "Busy".into(), inspect: false });
        let start = |panel: &mut VideoExportPanel, profile: &ProfileConfig| {
            panel.start_result_video(
                [2; 32],
                "Second".into(),
                String::new(),
                &data.paths,
                profile,
                1,
                None,
                None,
                Default::default(),
            )
        };
        start(&mut panel, &profile).unwrap();
        for expected in ["--fps=30", "--max-size=20", "--ir-ranking"] {
            assert!(panel.pending[0].args.iter().any(|arg| arg == expected), "{expected}");
        }

        // 衝突する指定は、キューへ入れずに画面の言語で理由を返す。
        profile.video_export.options.insert("bitrate".into(), "8000".into());
        profile.ui.set_locale(crate::i18n::AppLocale::Ja);
        let error = start(&mut panel, &profile).unwrap_err().to_string();
        assert!(error.contains("ビットレートを空欄"), "{error}");
        assert_eq!(panel.pending.len(), 1);
    }

    #[test]
    fn conflicting_size_settings_name_what_to_remove() {
        let mut panel = VideoExportPanel::default();
        panel.values.insert("--bitrate", "8000".into());
        panel.values.insert("--codec", "h265".into());
        assert_eq!(panel.size_conflicts().count(), 0);
        panel.values.insert("--max-size", "20".into());
        assert_eq!(
            panel.size_conflicts().collect::<Vec<_>>(),
            ["chart-tools-max-size-conflict-bitrate", "chart-tools-max-size-conflict-codec"]
        );
        for locale in crate::i18n::AppLocale::SUPPORTED {
            for key in panel.size_conflicts() {
                assert_ne!(Localizer::new(locale).text(key), key, "{}", locale.code());
            }
        }
    }

    #[test]
    fn percent_is_taken_from_export_progress_lines() {
        assert_eq!(
            export_progress("23 frames | 1s | ETA 2s | 33%"),
            Some(("23 frames | 1s | ETA 2s", 33))
        );
        assert_eq!(export_progress("log message | 40%"), None);
    }
}
