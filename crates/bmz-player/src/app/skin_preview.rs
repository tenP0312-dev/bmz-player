//! 設定画面のスキンの見本（選曲・タイトル・モード選択・決定・プレイ・リザルト・
//! コースリザルト）。
//!
//! 本物の画面の読み込み（`SkinPipelineRuntime`）とは別に、見本だけの読み込みの世代・
//! キャッシュ・Lua のファイル置き場を持つ。値はすべてここで作る固定の仮データで、
//! 曲 DB・スコア DB・IR・プロフィール名は読まない。見本の Lua が出した音・音量変更・
//! イベントの要求は描画側で捨てる。
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use bmz_core::key_mode::{InputKeyMode, PlayKeyModes};
use bmz_render::scene::{AppSceneSnapshot, FrontItemSnapshot, FrontScreenState, FrontSnapshot};

mod play_sample;
mod result_sample;
mod select_sample;

use play_sample::{
    PlayEnding, PlayRun, PlaySample, play_preview_profile, play_preview_session_mode,
};
use result_sample::{ResultSample, sample_course_result, sample_profile, sample_result};
use select_sample::{SelectSample, sample_select};

use super::*;
use crate::config::profile_config::SkinAccessGrant;
use crate::skin_loader::{
    SharedSkinDocumentCache, SharedSkinSourceAssetCache, SkinDecodeScope, SkinDocumentCache,
    SkinSourceAssetCache, UploadedSkin, decode_skin_request_scoped, skin_context_from_decoded,
    upload_decoded_skin_with_texture_cache,
};
use crate::ui::{SkinPreviewStatus, SkinPreviewTarget, SkinPreviewView};

/// 見本の描画先の上限。
const PREVIEW_MAX_SIZE: [u32; 2] = [960, 540];
/// 見本を描き直す間隔（毎秒30回まで）。
const PREVIEW_FRAME_INTERVAL: Duration = Duration::from_millis(33);
/// 決定画面の見本を最初から流し直す間隔。
const DECIDE_LOOP: Duration = Duration::from_millis(5_000);
/// リザルトの見本を最初から流し直す間隔。入場の後、落ち着いた画面がしばらく見える長さ。
const RESULT_LOOP: Duration = Duration::from_millis(10_000);
/// 選曲とモード選択の見本のカーソルを動かす間隔。
const CURSOR_STEP: Duration = Duration::from_millis(1_500);
pub(super) const PREVIEW_PLAYER_NAME: &str = "PLAYER";

/// 見本を読み直すかを決める入力。
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PreviewKey {
    pub(super) target: SkinPreviewTarget,
    profile_id: String,
    path: String,
    options: BTreeMap<String, String>,
    files: BTreeMap<String, String>,
    offsets: Vec<crate::config::profile_config::SkinOffsetConfig>,
    external_access: BTreeMap<String, SkinAccessGrant>,
    screen_size: [u32; 2],
    /// 「再読み込み」などで、同じ設定のまま読み直すと増える。
    revision: u64,
}

impl PreviewKey {
    pub(super) fn new(
        target: SkinPreviewTarget,
        profile: &ProfileConfig,
        screen_size: [u32; 2],
        revision: u64,
    ) -> Self {
        let skin = &profile.skin;
        let (path, options, files, offsets): (&str, _, _, &[_]) = match target {
            SkinPreviewTarget::Select => {
                (&skin.select, &skin.select_options, &skin.select_files, &skin.select_offsets)
            }
            SkinPreviewTarget::Title => {
                (&skin.title, &skin.title_options, &skin.title_files, &skin.title_offsets)
            }
            SkinPreviewTarget::ModeSelect => (
                &skin.mode_select,
                &skin.mode_select_options,
                &skin.mode_select_files,
                &skin.mode_select_offsets,
            ),
            SkinPreviewTarget::Decide => {
                (&skin.decide, &skin.decide_options, &skin.decide_files, &skin.decide_offsets)
            }
            SkinPreviewTarget::Result => {
                (&skin.result, &skin.result_options, &skin.result_files, &skin.result_offsets)
            }
            SkinPreviewTarget::CourseResult => (
                &skin.course_result,
                &skin.course_result_options,
                &skin.course_result_files,
                &skin.course_result_offsets,
            ),
            SkinPreviewTarget::Play { key_mode, battle } => {
                let selection = crate::skin_loader::play_skin_selection_for_session(
                    skin,
                    preview_input_mode(key_mode),
                    play_preview_session_mode(battle),
                );
                (selection.path, selection.options, selection.files, selection.offsets)
            }
        };
        Self {
            target,
            profile_id: profile.id.clone(),
            path: path.to_string(),
            options: options.clone(),
            files: files.clone(),
            offsets: offsets.to_vec(),
            external_access: skin.external_access.clone(),
            screen_size,
            revision,
        }
    }
}

/// 見本で使う鍵盤モードの入力。変換は使わない。
fn preview_input_mode(key_mode: KeyMode) -> InputKeyMode {
    PlayKeyModes::from_import(key_mode).input()
}

fn skin_kind(target: SkinPreviewTarget) -> SkinKind {
    match target {
        SkinPreviewTarget::Select => SkinKind::Select,
        SkinPreviewTarget::Title => SkinKind::Title,
        SkinPreviewTarget::ModeSelect => SkinKind::ModeSelect,
        SkinPreviewTarget::Decide => SkinKind::Decide,
        // コースリザルトは本体でもリザルトの画面で描く。
        SkinPreviewTarget::Result | SkinPreviewTarget::CourseResult => SkinKind::Result,
        SkinPreviewTarget::Play { .. } => SkinKind::Play,
    }
}

/// リザルトの見本の仮データ。固定なので一度だけ作る。
fn result_sample(target: SkinPreviewTarget) -> Option<&'static ResultSample> {
    static RESULT: LazyLock<ResultSample> = LazyLock::new(sample_result);
    static COURSE: LazyLock<ResultSample> = LazyLock::new(sample_course_result);
    match target {
        SkinPreviewTarget::Result => Some(&RESULT),
        SkinPreviewTarget::CourseResult => Some(&COURSE),
        _ => None,
    }
}

/// 選曲の見本の仮データ。固定なので一度だけ作る。
fn select_sample() -> &'static SelectSample {
    static SELECT: LazyLock<SelectSample> = LazyLock::new(sample_select);
    &SELECT
}

struct PreviewLoadResult {
    key: PreviewKey,
    generation: u64,
    result: Result<UploadedSkin, String>,
}

struct PreviewWorker {
    key: PreviewKey,
    results: mpsc::Receiver<PreviewLoadResult>,
    thread: std::thread::JoinHandle<()>,
}

/// 見本の読み込みと表示の状態。
#[derive(Default)]
pub(super) struct SkinPreviewRuntime {
    /// 見本を出していて、解放するものがある。
    active: bool,
    /// 見本の読み込みの世代。増えると読み込み中のものは捨てる。
    generation: Arc<AtomicU64>,
    /// 同時に動く読み込みは1つだけ。続けて選んだら、終わりを待って最後の1つを読む。
    worker: Option<PreviewWorker>,
    /// 読み込んで表示しているもの。
    installed: Option<PreviewKey>,
    /// 見本を出せなかった設定。`None` はスキンが無く BMZ の画面を使う。同じ設定では
    /// 読み直さない。
    unavailable: Option<(PreviewKey, Option<String>)>,
    revision: u64,
    document_cache: SharedSkinDocumentCache,
    source_cache: SharedSkinSourceAssetCache,
    /// 見本の Lua が書くファイル。本物の置き場とは別。
    file_store: bmz_skin::LuaSkinFileStore,
    /// 直近に使った鍵盤数の譜面・解析。同じ鍵盤数のスキンを選び直しても作り直さない。
    play_sample: Option<Arc<PlaySample>>,
    play_run: Option<PlayRun>,
    started_at: Option<Instant>,
    rendered_at: Option<Instant>,
    image: Option<(egui::TextureId, [u32; 2])>,
}

impl SkinPreviewRuntime {
    /// 同じ設定でも次の機会に読み直す。
    pub(super) fn invalidate(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// 読み込み中のものを取り消し、キャッシュと Lua のファイルを捨てる。
    fn forget(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.active = false;
        self.installed = None;
        self.unavailable = None;
        self.image = None;
        self.started_at = None;
        self.rendered_at = None;
        self.play_sample = None;
        self.play_run = None;
        self.document_cache = Arc::new(Mutex::new(SkinDocumentCache::default()));
        self.source_cache = Arc::new(Mutex::new(SkinSourceAssetCache::default()));
        self.file_store = Default::default();
    }

    /// GPU を持つ worker を終了まで待つ。アプリの終了時に呼ぶ。
    pub(super) fn shutdown(&mut self) {
        self.forget();
        if let Some(worker) = self.worker.take()
            && worker.thread.join().is_err()
        {
            tracing::warn!("skin preview worker panicked");
        }
    }

    fn play_sample(&mut self, key_mode: KeyMode, battle: bool) -> Arc<PlaySample> {
        match &self.play_sample {
            Some(sample) if sample.key_mode == key_mode && sample.battle == battle => {
                sample.clone()
            }
            _ => {
                let sample = Arc::new(PlaySample::new(key_mode, battle));
                self.play_sample = Some(sample.clone());
                sample
            }
        }
    }

    /// 終わった読み込みを受け取る。取り消されたものは `None`。
    fn take_finished(&mut self) -> Option<(PreviewKey, Result<UploadedSkin, String>)> {
        let worker = self.worker.as_ref()?;
        let result = match worker.results.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => None,
        };
        let worker = self.worker.take().expect("checked above");
        let panicked = worker.thread.join().is_err();
        let current = self.generation.load(Ordering::Relaxed);
        match result {
            Some(result) if result.generation == current => Some((result.key, result.result)),
            None if panicked => Some((worker.key, Err("skin preview worker panicked".into()))),
            _ => None,
        }
    }
}

/// 決定画面の見本に使う、実在しない譜面。
pub(super) fn preview_decide_snapshot(elapsed: Duration) -> RenderSnapshot {
    let elapsed_us = i64::try_from(elapsed.as_micros()).unwrap_or(i64::MAX);
    RenderSnapshot {
        player_name: PREVIEW_PLAYER_NAME.to_string(),
        title: "SAMPLE SONG".to_string(),
        subtitle: "[PREVIEW]".to_string(),
        artist: "SAMPLE ARTIST".to_string(),
        genre: "SAMPLE GENRE".to_string(),
        difficulty_name: "ANOTHER".to_string(),
        play_level: "12".to_string(),
        judge_rank: Some(2),
        total_notes: 1500,
        duration: TimeUs(120_000_000),
        min_bpm: 150.0,
        max_bpm: 150.0,
        now_bpm: 150.0,
        main_bpm: 150.0,
        has_long_notes: Some(false),
        table_text_primary: "SAMPLE TABLE".to_string(),
        table_text_secondary: "★12".to_string(),
        table_text_fallback: "★12".to_string(),
        play_elapsed_time: TimeUs(elapsed_us),
        ..RenderSnapshot::default()
    }
}

/// タイトル・モード選択の見本に渡す値。文言は本物と同じ翻訳で、項目の状態は固定。
pub(super) fn preview_front_screen(
    text: Localizer,
    mode_select: bool,
    elapsed: Duration,
) -> FrontScreenState {
    let items: Vec<FrontItemSnapshot> = super::front_menu::preview_front_items(&text);
    let count = items.len().max(1);
    let elapsed_ms = i32::try_from(elapsed.as_millis()).unwrap_or(i32::MAX);
    let step_ms = CURSOR_STEP.as_millis() as i32;
    let steps = if mode_select { (elapsed_ms / step_ms) as usize } else { 0 };
    let mut args = FluentArgs::new();
    args.set("version", env!("CARGO_PKG_VERSION"));
    FrontScreenState {
        skinned: true,
        mode_select,
        version: text.format("front-title-version", &args),
        heading: text.text("front-mode-title"),
        press_any: text.text("front-title-press-any"),
        hint: text.text("front-mode-hint"),
        notice: None,
        items,
        cursor: steps % count,
        enter_ms: elapsed_ms,
        cursor_moved_ms: (steps > 0).then_some(elapsed_ms % step_ms),
        decided_ms: None,
    }
}

/// 見本の読み込み時に Lua へ渡す値。プロフィール・成績・IR は読まない。
pub(super) fn preview_skin_load(
    paths: &crate::paths::AppPaths,
    skin: &SkinConfig,
    target: SkinPreviewTarget,
    lua_runtime_mode: bmz_skin::LuaSkinRuntimeMode,
) -> Option<FrontendSkinLoad> {
    if let SkinPreviewTarget::Play { key_mode, battle } = target {
        return preview_play_skin_load(paths, skin, key_mode, battle, lua_runtime_mode);
    }
    if let Some(sample) = result_sample(target) {
        return preview_result_skin_load(paths, skin, target, sample, lua_runtime_mode);
    }
    // 選曲は見本の曲一覧の成績を、ほかは空の成績を渡す。
    let empty_stats = PlayerStatsSnapshot::default();
    let (stats, chart) = match target {
        SkinPreviewTarget::Select => (&select_sample().player_stats, RenderSnapshot::default()),
        _ => (&empty_stats, preview_decide_snapshot(Duration::ZERO)),
    };
    frontend_skin_load(
        paths,
        skin_kind(target),
        FrontendLuaLoadInputs {
            rule_mode: Default::default(),
            player_name: PREVIEW_PLAYER_NAME,
            ir_name: None,
            select_rival_name: None,
            player_stats: stats,
            display: Default::default(),
            conversion_buttons: Default::default(),
        },
        skin,
        lua_runtime_mode,
        false,
        None,
        Some(&chart),
    )
}

/// プレイの見本の読み込み。スキンの枠の選び方は本体と同じで、指定が無ければ同梱の
/// プレイスキンを使う。Lua には架空の譜面の値を渡す。
fn preview_play_skin_load(
    paths: &crate::paths::AppPaths,
    skin: &SkinConfig,
    key_mode: KeyMode,
    battle: bool,
    lua_runtime_mode: bmz_skin::LuaSkinRuntimeMode,
) -> Option<FrontendSkinLoad> {
    let session_mode = play_preview_session_mode(battle);
    let input_mode = preview_input_mode(key_mode);
    let selection =
        crate::skin_loader::play_skin_selection_for_session(skin, input_mode, session_mode);
    let trimmed = selection.path.trim();
    let path = if trimmed.is_empty() {
        crate::skin_loader::default_session_skin_path(paths, input_mode, session_mode)
    } else {
        paths.resolve_path_ref(trimmed).ok()?
    };
    if !is_decodable_skin_path(&path) {
        return None;
    }
    let (options, files) = if trimmed.is_empty() {
        Default::default()
    } else {
        (selection.options.clone(), selection.files.clone())
    };
    let sample = PlaySample::new(key_mode, battle);
    let mut profile = ProfileConfig::new_default("preview", PREVIEW_PLAYER_NAME, 0);
    profile.skin = skin.clone();
    let session = sample.session(&profile);
    let total_notes = session.scored_total_notes;
    let start = PlayStartOptions {
        session_mode,
        target: TargetOption::RankAaa,
        resolved_target: sample.target(total_notes),
        ..Default::default()
    };
    let runtime_state = play_skin_load_state(
        &start,
        &session.chart,
        sample.skin_chart_facts(),
        Some(sample.best_ex_score()),
        PREVIEW_PLAYER_NAME,
        sample.skin_attempt(&session),
        selection.offsets,
        selection.numeric,
    );
    Some(FrontendSkinLoad {
        path,
        options,
        files,
        runtime_state: lua_runtime_state_with_mode(runtime_state, lua_runtime_mode),
    })
}

/// 選曲の見本で使う、利用者のものではないプロフィール。表示の言語と位置調整だけを
/// 受け取る。
fn select_preview_profile(profile: &ProfileConfig) -> ProfileConfig {
    let mut preview = ProfileConfig::new_default("preview", PREVIEW_PLAYER_NAME, 0);
    preview.ui = profile.ui.clone();
    preview.skin.select_offsets = profile.skin.select_offsets.clone();
    preview
}

/// リザルトの見本の読み込み。パスの扱いは本体のリザルトと同じで、指定が無ければ
/// 同梱のリザルトスキンを使う。
fn preview_result_skin_load(
    paths: &crate::paths::AppPaths,
    skin: &SkinConfig,
    target: SkinPreviewTarget,
    sample: &ResultSample,
    lua_runtime_mode: bmz_skin::LuaSkinRuntimeMode,
) -> Option<FrontendSkinLoad> {
    let (path_text, options, files) = match target {
        SkinPreviewTarget::CourseResult => {
            (&skin.course_result, &skin.course_result_options, &skin.course_result_files)
        }
        _ => (&skin.result, &skin.result_options, &skin.result_files),
    };
    let trimmed = path_text.trim();
    let path = if trimmed.is_empty() {
        default_skin_document_path_from_paths(paths, SkinKind::Result)
    } else {
        paths.resolve_path_ref(trimmed).ok()?
    };
    if !is_decodable_skin_path(&path) {
        return None;
    }
    let (options, files) =
        if trimmed.is_empty() { Default::default() } else { (options.clone(), files.clone()) };
    Some(FrontendSkinLoad {
        path,
        options,
        files,
        runtime_state: lua_runtime_state_with_mode(sample.lua_load_state(skin), lua_runtime_mode),
    })
}

/// 見本の描画先。スキンの縦横比のまま、上限の大きさに収める。
fn preview_size(document_width: u32, document_height: u32) -> SurfaceSize {
    let [max_width, max_height] = PREVIEW_MAX_SIZE;
    if document_width == 0 || document_height == 0 {
        return SurfaceSize { width: max_width, height: max_height };
    }
    let scale = (max_width as f64 / f64::from(document_width))
        .min(max_height as f64 / f64::from(document_height));
    SurfaceSize {
        width: (f64::from(document_width) * scale).round().max(1.0) as u32,
        height: (f64::from(document_height) * scale).round().max(1.0) as u32,
    }
}

fn spawn_preview_worker(
    runtime: &SkinPreviewRuntime,
    key: PreviewKey,
    load: FrontendSkinLoad,
    paths: &crate::paths::AppPaths,
    skin: &SkinConfig,
    uploader: bmz_render::renderer::GpuUploader,
) -> Result<PreviewWorker, String> {
    let context =
        paths.skin_path_context(skin, &load.path).map_err(|error| format!("{error:#}"))?;
    let skin_path = context.entry_file().to_path_buf();
    let library_roots = context.policy().root_paths();
    let kind = skin_kind(key.target);
    let generation = runtime.generation.load(Ordering::Relaxed);
    let current = runtime.generation.clone();
    let document_cache = runtime.document_cache.clone();
    let source_cache = runtime.source_cache.clone();
    let mut runtime_state = load.runtime_state;
    runtime_state.screen_size = key.screen_size;
    runtime_state.file_store = Some(runtime.file_store.clone());
    let (tx, results) = mpsc::channel();
    let worker_key = key.clone();
    let thread = std::thread::Builder::new()
        .name("skin-preview".to_string())
        .spawn(move || {
            let cancelled = || current.load(Ordering::Relaxed) != generation;
            let result = decode_skin_request_scoped(
                BeatorajaSkinDecodeRequest {
                    pinned_sources: None,
                    skin_path: &skin_path,
                    kind,
                    options: &load.options,
                    files: &load.files,
                    runtime_state: &runtime_state,
                    library_roots: &library_roots,
                    document_cache: Some(document_cache),
                    source_cache: Some(source_cache),
                    texture_cache: None,
                    font_cache: None,
                    installed_fonts: None,
                },
                SkinDecodeScope::Preview,
                &cancelled,
            )
            .map(|decoded| upload_decoded_skin_with_texture_cache(&uploader, decoded, None))
            .map_err(|error| format!("{error:#}"));
            let _ = tx.send(PreviewLoadResult { key: worker_key, generation, result });
        })
        .map_err(|error| error.to_string())?;
    Ok(PreviewWorker { key, results, thread })
}

/// 読み込んだ見本を renderer の見本の枠へ入れる。本物の枠・キャッシュには触れない。
pub(super) fn install_preview_skin(
    renderer: &mut Renderer,
    manifest: SkinManifest,
    uploaded: UploadedSkin,
) {
    let UploadedSkin { document, lua_runtime, fonts, prepared, .. } = uploaded;
    renderer.clear_skin_preview_assets();
    for font in fonts {
        debug_assert!(font.stored_id.starts_with(bmz_render::renderer::SKIN_PREVIEW_FONT_PREFIX));
        install_decoded_font(renderer, font);
    }
    // 動画は最初の絵だけ（decoder は作らない）。読み込めなかった画像は描かない。
    let textures: Vec<_> = prepared
        .into_iter()
        .filter_map(|source| {
            let id = match (source.prepared, source.deferred) {
                (Some(prepared), _) => renderer.insert_skin_preview_texture(prepared)?,
                (None, Some(image)) => renderer.insert_skin_preview_deferred_image(image),
                (None, None) => return None,
            };
            Some(SkinDocumentTexture {
                source_id: source.source_id,
                texture: bmz_render::skin::SkinTextureId(id.0),
                source_size: source.size,
            })
        })
        .collect();
    renderer.set_skin_preview_context(skin_context_from_decoded(
        manifest,
        document,
        lua_runtime,
        textures,
    ));
}

impl WinitApp {
    /// 毎フレーム、egui を組み立てる前に呼ぶ。見本が要らなければ解放する。
    pub(super) fn update_skin_preview(&mut self) {
        let skin = &self.boot.profile_config.skin;
        let target = self.ui.egui.as_ref().and_then(|egui| egui.skin_preview_target(skin));
        let playing = self.current_scene_kind() == AppSceneKind::Play
            || self.play.active_play.is_some()
            || self.play.pending_play_start.is_some()
            || self.play.pending_decide.is_some();
        let wanted = target.filter(|_| {
            self.boot.profile_config.skin.show_preview
                && !playing
                && !self.renderer_recovery.pending()
        });
        // 取り消した読み込みの結果も、ここで受け取って捨てる。
        let finished = self.skin.skin_preview.take_finished();
        let view = match wanted {
            Some(target) => Some(self.drive_skin_preview(target, finished)),
            None => {
                self.release_skin_preview();
                target.filter(|_| playing).map(|target| SkinPreviewView {
                    target,
                    status: SkinPreviewStatus::Playing,
                    image: None,
                })
            }
        };
        if let Some(egui) = self.ui.egui.as_ref() {
            egui.set_skin_preview_view(view);
        }
    }

    /// 見本の描画先・テクスチャ・フォント・Lua の状態を解放する。
    fn release_skin_preview(&mut self) {
        if self.skin.skin_preview.active {
            self.skin.skin_preview.forget();
            self.renderer.release_skin_preview();
        }
    }

    fn drive_skin_preview(
        &mut self,
        target: SkinPreviewTarget,
        finished: Option<(PreviewKey, Result<UploadedSkin, String>)>,
    ) -> SkinPreviewView {
        let key = PreviewKey::new(
            target,
            &self.boot.profile_config,
            self.renderer.render_target_size(),
            self.skin.skin_preview.revision,
        );
        let view = |status, image| SkinPreviewView { target, status, image };
        let preview = &mut self.skin.skin_preview;
        preview.active = true;
        // プロフィールや外部読み取りの許可が変わったら、前のキャッシュと Lua の状態を捨てる。
        if preview.installed.as_ref().is_some_and(|installed| {
            installed.profile_id != key.profile_id
                || installed.external_access != key.external_access
        }) {
            preview.forget();
            preview.active = true;
            self.renderer.clear_skin_preview_assets();
        }
        // ほかの画面の見本は、読み込みを待たずに外す。
        if preview.installed.as_ref().is_some_and(|installed| installed.target != target) {
            preview.installed = None;
            preview.image = None;
            self.renderer.clear_skin_preview_assets();
        }
        // GPU を作り直すと renderer の見本は消える。
        if preview.installed.is_some() && !self.renderer.has_skin_preview() {
            preview.installed = None;
            preview.image = None;
        }
        if let Some((loaded, result)) = finished
            && loaded == key
        {
            match (result, self.skin.default_skin_manifest.clone()) {
                (Ok(mut uploaded), Some(manifest)) => {
                    // 本体の取り付けと同じく、プレイは Qwilight の位置調整を定義へ反映する。
                    if matches!(target, SkinPreviewTarget::Play { .. }) {
                        let values =
                            qwilight_offset_values_from_config(&loaded.offsets, &uploaded.document);
                        uploaded.document.apply_qwilight_offsets(&values);
                    }
                    install_preview_skin(&mut self.renderer, manifest, uploaded);
                    preview.installed = Some(loaded);
                    preview.unavailable = None;
                    preview.image = None;
                    preview.started_at = Some(Instant::now());
                    preview.rendered_at = None;
                    preview.play_run = None;
                    tracing::debug!(
                        ?target,
                        gpu_bytes = self.renderer.skin_preview_gpu_bytes(),
                        "skin preview installed"
                    );
                }
                (result, _) => {
                    let error = result
                        .err()
                        .unwrap_or_else(|| "default skin manifest is unavailable".to_string());
                    tracing::warn!(?target, %error, "failed to load the skin preview");
                    preview.unavailable = Some((loaded, Some(error)));
                }
            }
        }
        if let Some((unavailable, error)) = &preview.unavailable
            && *unavailable == key
        {
            let status =
                error.clone().map_or(SkinPreviewStatus::Builtin, SkinPreviewStatus::Failed);
            preview.installed = None;
            preview.image = None;
            self.renderer.clear_skin_preview_assets();
            return view(status, None);
        }
        let loading = preview.installed.as_ref() != Some(&key);
        if loading {
            match &preview.worker {
                // 古い読み込みは取り消して、終わってから最新のものを読む。
                Some(worker) if worker.key != key => {
                    preview.generation.fetch_add(1, Ordering::Relaxed);
                }
                Some(_) => {}
                None => {
                    let Some(load) = preview_skin_load(
                        &self.boot.app_paths,
                        &self.boot.profile_config.skin,
                        target,
                        self.skin.lua_runtime_mode,
                    ) else {
                        // 指定があるのに読めないときは失敗として出す。
                        let path = key.path.trim();
                        let error =
                            (!path.is_empty()).then(|| format!("cannot use the skin path: {path}"));
                        preview.unavailable = Some((key, error));
                        return view(SkinPreviewStatus::Loading, None);
                    };
                    let Some(uploader) = self.renderer.gpu_uploader() else {
                        return view(SkinPreviewStatus::Loading, None);
                    };
                    match spawn_preview_worker(
                        preview,
                        key.clone(),
                        load,
                        &self.boot.app_paths,
                        &self.boot.profile_config.skin,
                        uploader,
                    ) {
                        Ok(worker) => preview.worker = Some(worker),
                        Err(error) => preview.unavailable = Some((key.clone(), Some(error))),
                    }
                }
            }
        }
        self.render_skin_preview_frame(target);
        let status = if loading { SkinPreviewStatus::Loading } else { SkinPreviewStatus::Ready };
        view(status, self.skin.skin_preview.image)
    }

    fn render_skin_preview_frame(&mut self, target: SkinPreviewTarget) {
        let preview = &mut self.skin.skin_preview;
        if preview.installed.as_ref().is_none_or(|installed| installed.target != target)
            || preview.rendered_at.is_some_and(|at| at.elapsed() < PREVIEW_FRAME_INTERVAL)
        {
            return;
        }
        let now = Instant::now();
        let mut elapsed = preview.started_at.map_or(Duration::ZERO, |at| now - at);
        // プレイは、演奏が終わって画面を抜ける時刻から流し直す。譜面と解析は使い回す。
        let play_over = preview
            .play_run
            .as_ref()
            .and_then(PlayRun::exit_us)
            .is_some_and(|exit| elapsed.as_micros() >= u128::from(exit.max(0) as u64));
        if play_over {
            preview.play_run = None;
            preview.started_at = Some(now);
            elapsed = Duration::ZERO;
            self.renderer.restart_skin_preview_timers();
        }
        let loop_after = match target {
            SkinPreviewTarget::Decide => Some(DECIDE_LOOP),
            SkinPreviewTarget::Result | SkinPreviewTarget::CourseResult => Some(RESULT_LOOP),
            SkinPreviewTarget::Select => Some(select_sample().loop_duration()),
            SkinPreviewTarget::Title | SkinPreviewTarget::ModeSelect => None,
            SkinPreviewTarget::Play { .. } => None,
        };
        if loop_after.is_some_and(|after| elapsed >= after) {
            preview.started_at = Some(now);
            elapsed = Duration::ZERO;
            self.renderer.restart_skin_preview_timers();
        }
        let scene = match target {
            SkinPreviewTarget::Play { key_mode, battle } => {
                if preview.play_run.is_none() {
                    let sample = preview.play_sample(key_mode, battle);
                    let Some(document) = self.renderer.skin_preview_document() else {
                        return;
                    };
                    let profile = play_preview_profile(&self.boot.profile_config);
                    let ending = PlayEnding::from_skin(document, |timer| {
                        self.renderer.skin_preview_timer_animation_duration_ms(timer)
                    });
                    preview.play_run = Some(PlayRun::new(sample, profile, document, ending));
                }
                let run = preview.play_run.as_mut().expect("created above");
                let scene_us = i64::try_from(elapsed.as_micros()).unwrap_or(i64::MAX);
                run.advance_to(scene_us);
                AppSceneSnapshot::Play(run.snapshot(scene_us))
            }
            SkinPreviewTarget::Select => {
                let profile = select_preview_profile(&self.boot.profile_config);
                let snapshot = select_sample().snapshot(&profile, elapsed);
                AppSceneSnapshot::Select(snapshot)
            }
            SkinPreviewTarget::Decide => AppSceneSnapshot::Decide(preview_decide_snapshot(elapsed)),
            SkinPreviewTarget::Result | SkinPreviewTarget::CourseResult => {
                let course = target == SkinPreviewTarget::CourseResult;
                let profile = sample_profile(&self.boot.profile_config.skin, course);
                let sample = result_sample(target).expect("result targets have a sample");
                AppSceneSnapshot::Result(sample.snapshot(
                    &profile,
                    self.renderer.skin_preview_document(),
                    elapsed,
                ))
            }
            SkinPreviewTarget::Title | SkinPreviewTarget::ModeSelect => {
                AppSceneSnapshot::Front(FrontSnapshot {
                    screen_size: [0, 0],
                    overlay: Default::default(),
                    screen: preview_front_screen(
                        Localizer::new(self.boot.profile_config.ui.locale()),
                        target == SkinPreviewTarget::ModeSelect,
                        elapsed,
                    ),
                })
            }
        };
        let size = self
            .renderer
            .skin_preview_document_size()
            .map_or_else(|| preview_size(0, 0), |[width, height]| preview_size(width, height));
        match self.renderer.render_skin_preview(scene, size) {
            Ok(Some(id)) => preview.image = Some((id, [size.width, size.height])),
            Ok(None) => preview.image = None,
            Err(error) => {
                tracing::warn!(%error, "failed to draw the skin preview");
                if let Some(installed) = preview.installed.take() {
                    preview.unavailable = Some((installed, Some(format!("{error:#}"))));
                }
                preview.image = None;
            }
        }
        preview.rendered_at = Some(now);
    }
}

#[cfg(test)]
#[path = "skin_preview_tests.rs"]
mod tests;
