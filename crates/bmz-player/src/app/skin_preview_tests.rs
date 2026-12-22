use bmz_render::plan::DrawCommand;
use bmz_render::renderer::{SKIN_PREVIEW_FONT_PREFIX, is_skin_preview_texture};

use super::*;
use crate::paths::AppPaths;
use crate::test_dir::TestDir;

/// 同梱の決定スキンと、ここで書くタイトル・モード選択のスキンを持つ環境。
struct Fixture {
    root: TestDir,
    paths: AppPaths,
    skin: SkinConfig,
}

impl Fixture {
    fn new() -> Self {
        let root = TestDir::new("skin-preview");
        let data = root.as_ref().join("data");
        let skins = data.join("skins/Test");
        std::fs::create_dir_all(&skins).unwrap();
        // 読み込み時にファイルを書き、音と音量変更も頼む。
        std::fs::write(
            skins.join("mode_select.lua"),
            r#"
                local s = require('main_state')
                local file = io.open('preview-history.txt', 'w')
                if file then file:write('written') file:close() end
                local items = {}
                local destinations = {}
                local text = {{id='heading',size=60,value=function() return s.text('bmz_front_heading') end}}
                table.insert(destinations, {id='heading',dst={{x=80,y=600,w=800,h=60}}})
                for i = 1, 8 do
                    table.insert(text, {id='item'..i,size=40,ref=21009 + i})
                    table.insert(destinations,
                        {id='item'..i,dst={{x=80,y=560 - i * 60,w=800,h=40}}})
                end
                return {type=31,w=1280,h=720,text=text,destination=destinations}
            "#,
        )
        .unwrap();
        let paths = AppPaths::from_dirs(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data"),
            data,
            root.as_ref().join("cache"),
            root.as_ref().join("logs"),
        );
        let skin = SkinConfig {
            mode_select: "data:skins/Test/mode_select.lua".to_string(),
            ..SkinConfig::default()
        };
        Self { root, paths, skin }
    }

    fn decode(
        &self,
        target: SkinPreviewTarget,
        runtime: &SkinPreviewRuntime,
        scope: SkinDecodeScope,
    ) -> crate::skin_loader::DecodedSkin {
        let load = preview_skin_load(&self.paths, &self.skin, target, Default::default()).unwrap();
        let context = self.paths.skin_path_context(&self.skin, &load.path).unwrap();
        let library_roots = context.policy().root_paths();
        let mut runtime_state = load.runtime_state.clone();
        runtime_state.file_store = Some(runtime.file_store.clone());
        decode_skin_request_scoped(
            BeatorajaSkinDecodeRequest {
                pinned_sources: None,
                skin_path: context.entry_file(),
                kind: skin_kind(target),
                options: &load.options,
                files: &load.files,
                runtime_state: &runtime_state,
                library_roots: &library_roots,
                document_cache: Some(runtime.document_cache.clone()),
                source_cache: Some(runtime.source_cache.clone()),
                texture_cache: None,
                font_cache: None,
                installed_fonts: None,
            },
            scope,
            &|| false,
        )
        .unwrap()
    }
}

#[test]
fn preview_decode_is_separated_from_the_real_scene() {
    let mut fixture = Fixture::new();
    // フォントを持つ決定スキン。
    let skins = fixture.root.as_ref().join("data/skins/Test");
    std::fs::copy(
        fixture.paths.bundled_noto_cjk_font_root().join("NotoSansCJK-Regular.ttc"),
        skins.join("font.ttc"),
    )
    .unwrap();
    std::fs::write(
        skins.join("decide.json"),
        r#"{ "type": 6, "w": 1280, "h": 720,
            "font": [{ "id": "0", "path": "font.ttc" }],
            "text": [{ "id": "title", "font": "0", "size": 30, "ref": 12 }],
            "destination": [{ "id": "title", "dst": [{ "x": 0, "y": 0, "w": 400, "h": 30 }] }] }"#,
    )
    .unwrap();
    fixture.skin.decide = "data:skins/Test/decide.json".to_string();
    let real = SkinPreviewRuntime::default();
    let preview = SkinPreviewRuntime::default();

    let scene = fixture.decode(SkinPreviewTarget::Decide, &real, SkinDecodeScope::Scene);
    let sample = fixture.decode(SkinPreviewTarget::Decide, &preview, SkinDecodeScope::Preview);

    let preview_font = format!("{SKIN_PREVIEW_FONT_PREFIX}decide:0");
    assert_eq!(sample.fonts.len(), 1);
    assert_eq!(sample.fonts[0].stored_id, preview_font);
    assert_eq!(sample.document.text[0].font, preview_font);
    assert_eq!(scene.fonts[0].stored_id, "decide:0");
    assert!(sample.audio_assets.is_empty());
    // 見本の描画で付いた印は、本物のスキン文書へ移らない。
    sample.document.chart_radar_use.mark();
    assert!(!scene.document.chart_radar_use.is_marked());
}

#[test]
fn preview_lua_files_stay_in_the_preview_store() {
    let fixture = Fixture::new();
    let real_store = bmz_skin::LuaSkinFileStore::default();
    let preview = SkinPreviewRuntime::default();

    fixture.decode(SkinPreviewTarget::ModeSelect, &preview, SkinDecodeScope::Preview);

    assert_ne!(preview.file_store.revision(), 0);
    assert_eq!(real_store.revision(), 0);
    assert!(!fixture.root.as_ref().join("data/skins/Test/preview-history.txt").exists());
}

#[test]
fn preview_values_do_not_come_from_the_profile() {
    let fixture = Fixture::new();
    let load = preview_skin_load(
        &fixture.paths,
        &fixture.skin,
        SkinPreviewTarget::Decide,
        Default::default(),
    )
    .unwrap();
    assert_eq!(load.runtime_state.text_values[&2], PREVIEW_PLAYER_NAME);
    assert_eq!(load.runtime_state.text_values[&1], "");
    let snapshot = preview_decide_snapshot(Duration::ZERO);
    assert_eq!(snapshot.player_name, PREVIEW_PLAYER_NAME);
    assert_eq!((snapshot.chart_md5, snapshot.chart_sha256), (None, None));
    assert!(!snapshot.stagefile_background);
}

#[test]
fn a_title_without_a_skin_uses_the_built_in_screen() {
    let fixture = Fixture::new();
    assert!(
        preview_skin_load(
            &fixture.paths,
            &fixture.skin,
            SkinPreviewTarget::Title,
            Default::default()
        )
        .is_none()
    );
}

#[test]
fn preview_key_follows_the_selected_slot_settings() {
    let mut profile = ProfileConfig::new_default("default", "Name", 0);
    let key = |profile: &ProfileConfig, revision| {
        PreviewKey::new(SkinPreviewTarget::Decide, profile, [1280, 720], revision)
    };
    let before = key(&profile, 0);
    // ほかの枠の変更では読み直さない。
    profile.skin.select = "other.json".into();
    profile.display_name = "someone".into();
    assert_eq!(key(&profile, 0), before);
    assert_ne!(key(&profile, 1), before);
    profile.skin.decide_options.insert("A".into(), "B".into());
    assert_ne!(key(&profile, 0), before);
}

#[test]
fn a_cancelled_load_is_dropped() {
    let mut runtime = SkinPreviewRuntime::default();
    let key = PreviewKey::new(
        SkinPreviewTarget::Decide,
        &ProfileConfig::new_default("default", "Name", 0),
        [1280, 720],
        0,
    );
    let (tx, results) = mpsc::channel();
    let generation = runtime.generation.load(Ordering::Relaxed);
    tx.send(PreviewLoadResult { key: key.clone(), generation, result: Err("old".into()) }).unwrap();
    runtime.worker = Some(PreviewWorker { key, results, thread: std::thread::spawn(|| {}) });
    runtime.forget();
    assert!(runtime.take_finished().is_none());
    assert!(runtime.worker.is_none());
}

/// 実際の読み込み・GPU への取り付け・描画を通す。`BMZ_PREVIEW_DUMP` にフォルダを
/// 指定すると、描いた見本を PNG で保存する。
#[test]
#[ignore = "requires a GPU"]
fn preview_renders_and_releases_without_touching_the_real_skin() {
    let fixture = Fixture::new();
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 1280, height: 720 }).unwrap();
    renderer.set_default_font_search_paths(vec![fixture.paths.bundled_noto_cjk_font_root()]);
    let manifest = crate::skin_loader::load_default_skin_into_renderer_from_paths(
        &mut renderer,
        &fixture.paths,
    )
    .unwrap();
    // 本物の決定画面。
    crate::skin_loader::install_decoded_skin(
        &mut renderer,
        crate::skin_loader::decode_beatoraja_skin(
            &fixture.paths.default_skin_root().join("decide.json"),
            SkinKind::Decide,
        )
        .unwrap(),
        manifest.clone(),
    )
    .unwrap();
    let real_textures = renderer.active_skin_texture_ids();
    renderer
        .render_scene(AppSceneSnapshot::Decide(preview_decide_snapshot(Duration::ZERO)))
        .unwrap();
    let real_frame = renderer.read_offscreen_rgba().unwrap();

    for (target, name) in
        [(SkinPreviewTarget::Decide, "decide"), (SkinPreviewTarget::ModeSelect, "mode_select")]
    {
        let runtime = SkinPreviewRuntime::default();
        let key =
            PreviewKey::new(target, &ProfileConfig::new_default("p", "Name", 0), [1280, 720], 0);
        let load =
            preview_skin_load(&fixture.paths, &fixture.skin, target, Default::default()).unwrap();
        let started = Instant::now();
        let worker = spawn_preview_worker(
            &runtime,
            key,
            load,
            &fixture.paths,
            &fixture.skin,
            renderer.gpu_uploader().unwrap(),
        )
        .unwrap();
        let uploaded = worker.results.recv().unwrap().result.unwrap();
        let loaded = started.elapsed();
        let installing = Instant::now();
        install_preview_skin(&mut renderer, manifest.clone(), uploaded);
        let installed = installing.elapsed();
        let size = preview_size(1280, 720);
        let mut frames = Vec::new();
        for frame in 0..60 {
            let elapsed = PREVIEW_FRAME_INTERVAL * (frame + 30);
            let scene = match target {
                SkinPreviewTarget::Decide => {
                    AppSceneSnapshot::Decide(preview_decide_snapshot(elapsed))
                }
                _ => AppSceneSnapshot::Front(FrontSnapshot {
                    screen_size: [0, 0],
                    overlay: Default::default(),
                    screen: preview_front_screen(
                        Localizer::new(ProfileConfig::new_default("p", "Name", 0).ui.locale()),
                        true,
                        elapsed,
                    ),
                }),
            };
            let drawing = Instant::now();
            assert!(renderer.render_skin_preview(scene, size).unwrap().is_some());
            frames.push(drawing.elapsed());
        }
        frames.sort();
        let (_, rgba) = renderer.read_skin_preview_rgba().unwrap().unwrap();
        assert!(rgba.chunks_exact(4).any(|pixel| pixel[..3] != rgba[..3]), "{name} is blank");
        assert!(rgba.chunks_exact(4).all(|pixel| pixel[3] == 255));
        eprintln!(
            "{name}: load {loaded:?}, install {installed:?}, draw median {:?} max {:?}, GPU {} bytes",
            frames[frames.len() / 2],
            frames[frames.len() - 1],
            renderer.skin_preview_gpu_bytes(),
        );
        if let Ok(dir) = std::env::var("BMZ_PREVIEW_DUMP") {
            image::save_buffer(
                Path::new(&dir).join(format!("preview-{name}.png")),
                &rgba,
                size.width,
                size.height,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        assert!(renderer.active_skin_texture_ids().iter().all(|id| real_textures.contains(id)
            || is_skin_preview_texture(bmz_render::plan::TextureId(id.0))));
    }

    renderer.release_skin_preview();
    assert_eq!(renderer.active_skin_texture_ids(), real_textures);
    renderer.render_last_plan().unwrap();
    assert_eq!(renderer.read_offscreen_rgba().unwrap(), real_frame);
    assert!(
        renderer
            .last_plan()
            .unwrap()
            .commands
            .iter()
            .any(|command| matches!(command, DrawCommand::Text { .. }))
    );
}
