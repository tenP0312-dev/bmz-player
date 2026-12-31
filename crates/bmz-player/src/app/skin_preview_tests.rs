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
        assert!(
            rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[..3] != rgba[..3]),
            "{name} is blank"
        );
        assert!(rgba.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255));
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

/// 数字を7セグメント風に描いた 10 コマの画像。
fn write_digits(path: &Path) {
    const SEGMENTS: [u8; 10] = [0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f];
    let mut image = image::RgbaImage::new(200, 32);
    for (digit, segments) in SEGMENTS.iter().enumerate() {
        let left = digit as u32 * 20;
        let rects = [
            (4, 2, 12, 4),
            (14, 4, 4, 12),
            (14, 16, 4, 12),
            (4, 26, 12, 4),
            (2, 16, 4, 12),
            (2, 4, 4, 12),
            (4, 14, 12, 4),
        ];
        for (bit, (x, y, w, h)) in rects.into_iter().enumerate() {
            if segments & (1 << bit) != 0 {
                for dx in 0..w {
                    for dy in 0..h {
                        image.put_pixel(left + x + dx, y + dy, image::Rgba([255, 255, 255, 255]));
                    }
                }
            }
        }
    }
    image.save(path).unwrap();
}

/// リザルトの値・文字・グラフを出す、確認用の小さいスキンを JSON / Lua / LR2 で書く。
fn write_result_skins(directory: &Path) {
    write_digits(&directory.join("digits.png"));
    let refs = [71, 74, 110, 111, 112, 113, 114, 75, 76, 107];
    let mut values = Vec::new();
    let mut destinations = vec![
        r#"{"id":"title","dst":[{"x":40,"y":650,"w":900,"h":44}]}"#.to_string(),
        r#"{"id":"gauge","dst":[{"x":440,"y":330,"w":800,"h":280}]}"#.to_string(),
        r#"{"id":"judge","dst":[{"x":440,"y":170,"w":800,"h":130}]}"#.to_string(),
        r#"{"id":"timing","dst":[{"x":440,"y":30,"w":390,"h":110}]}"#.to_string(),
        r#"{"id":"bpm","dst":[{"x":850,"y":30,"w":390,"h":110}]}"#.to_string(),
    ];
    for (row, number) in refs.into_iter().enumerate() {
        values.push(format!(
            r#"{{"id":"n{row}","src":"digits","x":0,"y":0,"w":200,"h":32,"divx":10,"digit":5,"ref":{number}}}"#
        ));
        destinations.push(format!(
            r#"{{"id":"n{row}","dst":[{{"x":200,"y":{},"w":24,"h":38}}]}}"#,
            590 - row * 55
        ));
    }
    let json = format!(
        r#"{{"type":7,"w":1280,"h":720,
            "source":[{{"id":"digits","path":"digits.png"}}],
            "text":[{{"id":"title","size":40,"ref":12}}],
            "value":[{}],
            "gaugegraph":[{{"id":"gauge"}}],
            "judgegraph":[{{"id":"judge","type":1,"delay":500}}],
            "timingdistributiongraph":[{{"id":"timing"}}],
            "bpmgraph":[{{"id":"bpm"}}],
            "destination":[{}]}}"#,
        values.join(","),
        destinations.join(",")
    );
    std::fs::write(directory.join("result.json"), json).unwrap();

    std::fs::write(
        directory.join("result.lua"),
        r#"
            local s = require('main_state')
            local text, destination = {}, {}
            local rows = {
                function() return 'Lua: ' .. s.text(12) .. ' / ' .. s.text(2) end,
                function() return 'EX ' .. s.number(71) .. '  NOTES ' .. s.number(74) end,
                function() return 'MAXCOMBO ' .. s.number(75) .. '  BP ' .. s.number(76) end,
                function() return 'BEST ' .. s.number(150) .. '  TARGET ' .. s.number(151) end,
                function() return 'COURSE ' .. s.text(150) .. ' / ' .. s.text(153) end,
                function() return 'CLEAR ' .. tostring(s.option(90)) end,
            }
            for i, value in ipairs(rows) do
                text[i] = {id='t'..i, size=36, value=value}
                destination[i] = {id='t'..i, dst={{x=60, y=640 - i * 80, w=1100, h=40}}}
            end
            return {type=7, w=1280, h=720, text=text, destination=destination}
        "#,
    )
    .unwrap();

    let mut lr2 = String::from("#INFORMATION,7,preview,test\n#IMAGE,digits.png\n");
    for (row, number) in refs.into_iter().enumerate() {
        lr2.push_str(&format!(
            "#SRC_NUMBER,0,0,0,0,200,32,10,1,0,0,{number},0,5\n\
             #DST_NUMBER,0,0,{},{},14,22,0,255,255,255,255,0,0,0,0,0,0,0,0,0\n",
            60 + (row % 2) * 240,
            60 + (row / 2) * 60
        ));
    }
    std::fs::write(directory.join("result.lr2skin"), lr2).unwrap();
}

fn read_real_frame(renderer: &mut Renderer) -> Vec<u8> {
    renderer.render_last_plan().unwrap();
    renderer.read_offscreen_rgba().unwrap()
}

/// リザルトとコースリザルトの見本を、同梱のスキンと確認用の JSON / Lua / LR2 スキンで
/// 実際に描く。本物のリザルトの描画・テクスチャは変わらない。
#[test]
#[ignore = "requires a GPU"]
fn result_previews_render_and_leave_the_real_result_untouched() {
    let fixture = Fixture::new();
    write_result_skins(&fixture.root.as_ref().join("data/skins/Test"));
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 1280, height: 720 }).unwrap();
    renderer.set_default_font_search_paths(vec![fixture.paths.bundled_noto_cjk_font_root()]);
    let manifest = crate::skin_loader::load_default_skin_into_renderer_from_paths(
        &mut renderer,
        &fixture.paths,
    )
    .unwrap();
    // 本物のリザルト。
    crate::skin_loader::install_decoded_skin(
        &mut renderer,
        crate::skin_loader::decode_beatoraja_skin(
            &fixture.paths.default_skin_root().join("result.json"),
            SkinKind::Result,
        )
        .unwrap(),
        manifest.clone(),
    )
    .unwrap();
    let real_textures = renderer.active_skin_texture_ids();
    let real = result_sample(SkinPreviewTarget::Result).unwrap();
    let profile = sample_profile(&fixture.skin, false);
    renderer.prepare_scene(AppSceneSnapshot::Result(real.snapshot(
        &profile,
        renderer.result_skin_document(),
        Duration::from_millis(100),
    )));
    let real_frame = read_real_frame(&mut renderer);

    for skin_name in ["", "result.json", "result.lua", "result.lr2skin"] {
        for target in [SkinPreviewTarget::Result, SkinPreviewTarget::CourseResult] {
            let mut skin = fixture.skin.clone();
            let path = if skin_name.is_empty() {
                String::new()
            } else {
                format!("data:skins/Test/{skin_name}")
            };
            skin.result.clone_from(&path);
            skin.course_result = path;
            let runtime = SkinPreviewRuntime::default();
            let mut profile = ProfileConfig::new_default("p", "Name", 0);
            profile.skin = skin.clone();
            let key = PreviewKey::new(target, &profile, [1280, 720], 0);
            let load =
                preview_skin_load(&fixture.paths, &skin, target, Default::default()).unwrap();
            let started = Instant::now();
            let worker = spawn_preview_worker(
                &runtime,
                key,
                load,
                &fixture.paths,
                &skin,
                renderer.gpu_uploader().unwrap(),
            )
            .unwrap();
            let uploaded = worker.results.recv().unwrap().result.unwrap();
            let loaded = started.elapsed();
            install_preview_skin(&mut renderer, manifest.clone(), uploaded);
            let size = preview_size(1280, 720);
            let sample = result_sample(target).unwrap();
            let sample_skin = sample_profile(&skin, target == SkinPreviewTarget::CourseResult);
            let mut frames = Vec::new();
            let name = format!(
                "{}-{}",
                if skin_name.is_empty() { "default" } else { skin_name },
                if target == SkinPreviewTarget::Result { "result" } else { "course" }
            );
            for frame in 0..=150_u32 {
                let elapsed = PREVIEW_FRAME_INTERVAL * frame;
                let scene = AppSceneSnapshot::Result(sample.snapshot(
                    &sample_skin,
                    renderer.skin_preview_document(),
                    elapsed,
                ));
                let drawing = Instant::now();
                assert!(renderer.render_skin_preview(scene, size).unwrap().is_some());
                frames.push(drawing.elapsed());
                // 入場の途中と、落ち着いた後を残す。
                if matches!(frame, 9 | 150)
                    && let Ok(dir) = std::env::var("BMZ_PREVIEW_DUMP")
                {
                    let (_, rgba) = renderer.read_skin_preview_rgba().unwrap().unwrap();
                    image::save_buffer(
                        Path::new(&dir).join(format!("preview-{name}-{frame}.png")),
                        &rgba,
                        size.width,
                        size.height,
                        image::ColorType::Rgba8,
                    )
                    .unwrap();
                }
            }
            frames.sort();
            let (_, rgba) = renderer.read_skin_preview_rgba().unwrap().unwrap();
            assert!(
                rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[..3] != rgba[..3]),
                "{name} is blank"
            );
            eprintln!(
                "{name}: load {loaded:?}, draw median {:?} max {:?}, GPU {} bytes",
                frames[frames.len() / 2],
                frames[frames.len() - 1],
                renderer.skin_preview_gpu_bytes(),
            );
            assert_eq!(read_real_frame(&mut renderer), real_frame, "{name}");
        }
    }

    renderer.release_skin_preview();
    assert_eq!(renderer.skin_preview_gpu_bytes(), 0);
    assert_eq!(renderer.active_skin_texture_ids(), real_textures);
    assert_eq!(read_real_frame(&mut renderer), real_frame);
}

/// `deferredSources` に入れた画像も、読み込みから見本の描画まで通る。
#[test]
#[ignore = "requires a GPU"]
fn a_result_preview_draws_deferred_sources() {
    let mut fixture = Fixture::new();
    let directory = fixture.root.as_ref().join("data/skins/Test");
    image::save_buffer(
        directory.join("green.png"),
        &[0, 255, 0, 255],
        1,
        1,
        image::ColorType::Rgba8,
    )
    .unwrap();
    std::fs::write(
        directory.join("result.json"),
        r#"{"type":7,"w":1280,"h":720,"deferredSources":["green"],
            "source":[{"id":"green","path":"green.png"}],
            "image":[{"id":"a","src":"green","x":0,"y":0,"w":1,"h":1}],
            "destination":[{"id":"a","dst":[{"x":0,"y":0,"w":1280,"h":720}]}]}"#,
    )
    .unwrap();
    fixture.skin.result = "data:skins/Test/result.json".to_string();
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 1280, height: 720 }).unwrap();
    let target = SkinPreviewTarget::Result;
    let runtime = SkinPreviewRuntime::default();
    let mut profile = ProfileConfig::new_default("p", "Name", 0);
    profile.skin = fixture.skin.clone();
    let worker = spawn_preview_worker(
        &runtime,
        PreviewKey::new(target, &profile, [1280, 720], 0),
        preview_skin_load(&fixture.paths, &fixture.skin, target, Default::default()).unwrap(),
        &fixture.paths,
        &fixture.skin,
        renderer.gpu_uploader().unwrap(),
    )
    .unwrap();
    let uploaded = worker.results.recv().unwrap().result.unwrap();
    assert!(uploaded.prepared.iter().any(|source| source.deferred.is_some()));
    install_preview_skin(&mut renderer, bmz_render::skin::default_skin_manifest(), uploaded);
    let scene = AppSceneSnapshot::Result(result_sample(target).unwrap().snapshot(
        &sample_profile(&fixture.skin, false),
        renderer.skin_preview_document(),
        Duration::from_secs(1),
    ));
    assert!(renderer.render_skin_preview(scene, preview_size(1280, 720)).unwrap().is_some());
    let (_, rgba) = renderer.read_skin_preview_rgba().unwrap().unwrap();
    assert!(rgba.as_chunks::<4>().0.iter().all(|pixel| *pixel == [0, 255, 0, 255]));
}

#[test]
fn an_unreadable_result_skin_is_reported() {
    let mut fixture = Fixture::new();
    let load = |fixture: &Fixture, target| {
        preview_skin_load(&fixture.paths, &fixture.skin, target, Default::default())
    };
    // 指定が無ければ同梱のリザルトスキンを使う。
    for target in [SkinPreviewTarget::Result, SkinPreviewTarget::CourseResult] {
        let default = load(&fixture, target).unwrap();
        assert!(default.path.ends_with("result.json"));
    }
    fixture.skin.result = "data:skins/Test/not-a-skin.txt".to_string();
    assert!(load(&fixture, SkinPreviewTarget::Result).is_none());

    let skins = fixture.root.as_ref().join("data/skins/Test");
    std::fs::write(skins.join("broken.json"), "{").unwrap();
    fixture.skin.course_result = "data:skins/Test/broken.json".to_string();
    let load = load(&fixture, SkinPreviewTarget::CourseResult).unwrap();
    let context = fixture.paths.skin_path_context(&fixture.skin, &load.path).unwrap();
    let roots = context.policy().root_paths();
    let result = decode_skin_request_scoped(
        BeatorajaSkinDecodeRequest {
            pinned_sources: None,
            skin_path: context.entry_file(),
            kind: SkinKind::Result,
            options: &load.options,
            files: &load.files,
            runtime_state: &load.runtime_state,
            library_roots: &roots,
            document_cache: None,
            source_cache: None,
            texture_cache: None,
            font_cache: None,
            installed_fonts: None,
        },
        SkinDecodeScope::Preview,
        &|| false,
    );
    assert!(result.is_err());
}

#[test]
fn result_preview_keys_follow_their_own_slot() {
    let mut profile = ProfileConfig::new_default("default", "Name", 0);
    let key = |profile: &ProfileConfig, target| PreviewKey::new(target, profile, [1280, 720], 0);
    let result = key(&profile, SkinPreviewTarget::Result);
    let course = key(&profile, SkinPreviewTarget::CourseResult);
    assert_ne!(result, course);
    profile.skin.course_result = "course.json".into();
    profile.skin.course_result_options.insert("A".into(), "B".into());
    assert_eq!(key(&profile, SkinPreviewTarget::Result), result);
    assert_ne!(key(&profile, SkinPreviewTarget::CourseResult), course);
    profile.skin.result_offsets.push(crate::config::profile_config::SkinOffsetConfig {
        name: Some("offset".into()),
        x: 1,
        ..Default::default()
    });
    assert_ne!(key(&profile, SkinPreviewTarget::Result), result);
}

/// 曲バー・選んでいる曲の値・グラフを出す、確認用の小さい選曲スキンを
/// JSON / Lua / LR2 で書く。
fn write_select_skins(directory: &Path) {
    write_digits(&directory.join("digits.png"));
    let mut bar = image::RgbaImage::new(64, 16);
    bar.pixels_mut().for_each(|pixel| *pixel = image::Rgba([70, 110, 170, 255]));
    bar.save(directory.join("bar.png")).unwrap();

    let rows: Vec<String> = (0..11)
        .map(|row| {
            format!(r#"{{"id":"bar","dst":[{{"x":700,"y":{},"w":540,"h":44}}]}}"#, 610 - row * 52)
        })
        .collect();
    let rows = rows.join(",");
    let songlist = format!(
        r#"{{"id":"songlist","center":5,"listoff":[{rows}],"liston":[{rows}],
            "text":[{{"id":"bartext","dst":[{{"x":70,"y":8,"w":460,"h":28}}]}}]}}"#
    );
    let mut values = Vec::new();
    let mut destinations = vec![r#"{"id":"songlist"}"#.to_string()];
    for (row, id) in ["directory", "title", "artist", "genre"].into_iter().enumerate() {
        destinations.push(format!(
            r#"{{"id":"{id}","dst":[{{"x":40,"y":{},"w":620,"h":32}}]}}"#,
            660 - row * 42
        ));
    }
    // レベル・ノーツ数・EX・コンボ・BP・プレイ回数・最大/最小 BPM。
    for (row, number) in [96, 106, 71, 75, 76, 77, 90, 91].into_iter().enumerate() {
        values.push(format!(
            r#"{{"id":"n{row}","src":"digits","x":0,"y":0,"w":200,"h":32,"divx":10,"digit":5,"ref":{number}}}"#
        ));
        destinations.push(format!(
            r#"{{"id":"n{row}","dst":[{{"x":{},"y":{},"w":20,"h":30}}]}}"#,
            40 + (row % 2) * 260,
            460 - (row / 2) * 42
        ));
    }
    destinations.push(r#"{"id":"judge","dst":[{"x":40,"y":160,"w":620,"h":120}]}"#.to_string());
    destinations.push(r#"{"id":"bpm","dst":[{"x":40,"y":30,"w":620,"h":100}]}"#.to_string());
    let json = format!(
        r#"{{"type":5,"w":1280,"h":720,
            "source":[{{"id":"digits","path":"digits.png"}},{{"id":"barimage","path":"bar.png"}}],
            "image":[{{"id":"bar","src":"barimage","x":0,"y":0,"w":64,"h":16}}],
            "text":[{{"id":"bartext","size":28}},
                {{"id":"directory","size":30,"ref":1000}},{{"id":"title","size":32,"ref":12}},
                {{"id":"artist","size":28,"ref":14}},{{"id":"genre","size":28,"ref":13}}],
            "value":[{}],
            "judgegraph":[{{"id":"judge","type":0}}],
            "bpmgraph":[{{"id":"bpm"}}],
            "songlist":{songlist},
            "destination":[{}]}}"#,
        values.join(","),
        destinations.join(",")
    );
    std::fs::write(directory.join("select.json"), json).unwrap();

    std::fs::write(
        directory.join("select.lua"),
        r#"
            local s = require('main_state')
            local text, destination = {}, {{id='songlist'}}
            local lines = {
                function() return 'Lua: ' .. s.text(12) .. ' / ' .. s.text(2) end,
                function() return s.text(1000) .. s.text(14) end,
                function() return 'LEVEL ' .. s.number(96) .. '  NOTES ' .. s.number(106) end,
                function() return 'EX ' .. s.number(71) .. '  BP ' .. s.number(76) end,
                function() return 'PLAY ' .. s.number(77) .. '  TOTAL ' .. s.number(30) end,
            }
            for i, value in ipairs(lines) do
                text[i] = {id='t'..i, size=30, value=value}
                destination[#destination + 1] =
                    {id='t'..i, dst={{x=40, y=660 - i * 60, w=620, h=34}}}
            end
            text[#text + 1] = {id='bartext', size=28}
            local rows = {}
            for row = 0, 10 do
                rows[#rows + 1] = {id='bar', dst={{x=700, y=610 - row * 52, w=540, h=44}}}
            end
            return {
                type=5, w=1280, h=720,
                source={{id='barimage', path='bar.png'}},
                image={{id='bar', src='barimage', x=0, y=0, w=64, h=16}},
                text=text,
                songlist={id='songlist', center=5, listoff=rows, liston=rows,
                    text={{id='bartext', dst={{x=70, y=8, w=460, h=28}}}}},
                destination=destination,
            }
        "#,
    )
    .unwrap();

    let mut lr2 = String::from(
        "#INFORMATION,5,preview,test\n#IMAGE,bar.png\n#IMAGE,digits.png\n#FONT,24,0,0\n\
         #BAR_CENTER,4\n#BAR_AVAILABLE,0,9\n",
    );
    for kind in 0..6 {
        lr2.push_str(&format!("#SRC_BAR_BODY,{kind},0,0,0,64,16,1,1,0,0\n"));
    }
    for row in 0..10 {
        for (command, x) in [("OFF", 340), ("ON", 320)] {
            lr2.push_str(&format!(
                "#DST_BAR_BODY_{command},{row},0,{x},{},300,40,0,255,255,255,255,1,0,0,0\n",
                20 + row * 44
            ));
        }
    }
    lr2.push_str(
        "#SRC_BAR_TITLE,0,0,0\n#DST_BAR_TITLE,0,0,40,8,250,24,0,255,255,255,255,1,0,0,0\n",
    );
    for (row, text_ref) in [10, 14, 13].into_iter().enumerate() {
        lr2.push_str(&format!(
            "#SRC_TEXT,0,0,{text_ref},0,0,0\n\
             #DST_TEXT,0,0,20,{},300,24,0,255,255,255,255,0,0,0,0,0,0,0,0,0\n",
            30 + row * 34
        ));
    }
    for (row, number) in [96, 106, 71, 76, 90, 91].into_iter().enumerate() {
        lr2.push_str(&format!(
            "#SRC_NUMBER,0,1,0,0,200,32,10,1,0,0,{number},0,5\n\
             #DST_NUMBER,0,0,{},{},14,22,0,255,255,255,255,0,0,0,0,0,0,0,0,0\n",
            20 + (row % 2) * 140,
            160 + (row / 2) * 36
        ));
    }
    std::fs::write(directory.join("select.lr2skin"), lr2).unwrap();
}

/// 選曲の見本を、同梱のスキンと確認用の JSON / Lua / LR2 スキンで実際に描く。
/// 本物の選曲のスキン・タイマー・テクスチャは変わらない。
#[test]
#[ignore = "requires a GPU"]
fn select_previews_render_and_leave_the_real_select_untouched() {
    let fixture = Fixture::new();
    write_select_skins(&fixture.root.as_ref().join("data/skins/Test"));
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 1280, height: 720 }).unwrap();
    renderer.set_default_font_search_paths(vec![fixture.paths.bundled_noto_cjk_font_root()]);
    let manifest = crate::skin_loader::load_default_skin_into_renderer_from_paths(
        &mut renderer,
        &fixture.paths,
    )
    .unwrap();
    // 本物の選曲画面。
    crate::skin_loader::install_decoded_skin(
        &mut renderer,
        crate::skin_loader::decode_beatoraja_skin(
            &fixture.paths.default_skin_root().join("select.json"),
            SkinKind::Select,
        )
        .unwrap(),
        manifest.clone(),
    )
    .unwrap();
    let real_textures = renderer.active_skin_texture_ids();
    let profile = select_preview_profile(&ProfileConfig::new_default("p", "Name", 0));
    let real_scene =
        AppSceneSnapshot::Select(select_sample().snapshot(&profile, Duration::from_secs(5)));
    renderer.prepare_scene(real_scene);
    let real_frame = read_real_frame(&mut renderer);

    for skin_name in ["", "select.json", "select.lua", "select.lr2skin"] {
        let mut skin = fixture.skin.clone();
        if !skin_name.is_empty() {
            skin.select = format!("data:skins/Test/{skin_name}");
        }
        let runtime = SkinPreviewRuntime::default();
        let mut profile = ProfileConfig::new_default("p", "Name", 0);
        profile.skin = skin.clone();
        let target = SkinPreviewTarget::Select;
        let key = PreviewKey::new(target, &profile, [1280, 720], 0);
        let load = preview_skin_load(&fixture.paths, &skin, target, Default::default()).unwrap();
        let started = Instant::now();
        let worker = spawn_preview_worker(
            &runtime,
            key,
            load,
            &fixture.paths,
            &skin,
            renderer.gpu_uploader().unwrap(),
        )
        .unwrap();
        let uploaded = worker.results.recv().unwrap().result.unwrap();
        let loaded = started.elapsed();
        let installing = Instant::now();
        install_preview_skin(&mut renderer, manifest.clone(), uploaded);
        let installed = installing.elapsed();
        let [width, height] = renderer.skin_preview_document_size().unwrap();
        let size = preview_size(width, height);
        let name = if skin_name.is_empty() { "default-select" } else { skin_name };
        let sample_profile = select_preview_profile(&profile);
        let mut frames = Vec::new();
        // フォルダ、曲バーが動く途中、ロングノートのある曲。
        for (label, millis) in [("folder", 1_200), ("moving", 3_040), ("song", 6_900)] {
            for frame in (0..=millis).step_by(33) {
                let building = Instant::now();
                let scene = AppSceneSnapshot::Select(
                    select_sample().snapshot(&sample_profile, Duration::from_millis(frame)),
                );
                assert!(renderer.render_skin_preview(scene, size).unwrap().is_some());
                frames.push(building.elapsed());
            }
            let (_, rgba) = renderer.read_skin_preview_rgba().unwrap().unwrap();
            assert!(
                rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[..3] != rgba[..3]),
                "{name} is blank"
            );
            if let Ok(dir) = std::env::var("BMZ_PREVIEW_DUMP") {
                image::save_buffer(
                    Path::new(&dir).join(format!("preview-{name}-{label}.png")),
                    &rgba,
                    size.width,
                    size.height,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
        }
        frames.sort();
        eprintln!(
            "{name}: load {loaded:?}, install {installed:?}, frame median {:?} max {:?}, GPU {} bytes",
            frames[frames.len() / 2],
            frames[frames.len() - 1],
            renderer.skin_preview_gpu_bytes(),
        );
        assert!(renderer.active_skin_texture_ids().iter().all(|id| real_textures.contains(id)
            || is_skin_preview_texture(bmz_render::plan::TextureId(id.0))));
        assert_eq!(read_real_frame(&mut renderer), real_frame, "{name}");
    }

    renderer.release_skin_preview();
    assert_eq!(renderer.skin_preview_gpu_bytes(), 0);
    assert_eq!(renderer.active_skin_texture_ids(), real_textures);
    assert_eq!(read_real_frame(&mut renderer), real_frame);
}

#[test]
fn a_select_preview_reads_only_the_select_skin() {
    let mut fixture = Fixture::new();
    let load = |fixture: &Fixture| {
        preview_skin_load(
            &fixture.paths,
            &fixture.skin,
            SkinPreviewTarget::Select,
            Default::default(),
        )
    };
    // 指定が無ければ同梱の選曲スキンを使う。
    let default = load(&fixture).unwrap();
    assert!(default.path.ends_with("select.json"));
    assert_eq!(default.runtime_state.text_values[&2], PREVIEW_PLAYER_NAME);
    assert_eq!(default.runtime_state.text_values[&1], "");
    // 曲 DB もスコア DB も作らない。
    let data = fixture.root.as_ref().join("data");
    let names: Vec<_> = walk(&data).into_iter().filter(|name| name.ends_with(".db")).collect();
    assert!(names.is_empty(), "{names:?}");
    fixture.skin.select = "data:skins/Test/not-a-skin.txt".to_string();
    assert!(load(&fixture).is_none());

    let mut profile = ProfileConfig::new_default("default", "Name", 0);
    let key = |profile: &ProfileConfig| {
        PreviewKey::new(SkinPreviewTarget::Select, profile, [1280, 720], 0)
    };
    let before = key(&profile);
    profile.skin.decide = "other.json".into();
    assert_eq!(key(&profile), before);
    profile.skin.select_files.insert("A".into(), "B".into());
    assert_ne!(key(&profile), before);
}

fn walk(directory: &Path) -> Vec<String> {
    std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|entry| {
            if entry.path().is_dir() {
                walk(&entry.path())
            } else {
                vec![entry.path().to_string_lossy().into_owned()]
            }
        })
        .collect()
}

#[path = "skin_preview/play_tests.rs"]
mod play;
