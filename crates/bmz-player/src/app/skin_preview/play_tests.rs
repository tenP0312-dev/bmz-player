//! プレイの見本のテスト。

use super::*;

const TARGETS: [(KeyMode, bool); 13] = [
    (KeyMode::K4, false),
    (KeyMode::K5, false),
    (KeyMode::K6, false),
    (KeyMode::K7, false),
    (KeyMode::K8, false),
    (KeyMode::K9, false),
    (KeyMode::K10, false),
    (KeyMode::K14, false),
    (KeyMode::K24, false),
    (KeyMode::K48, false),
    (KeyMode::K5, true),
    (KeyMode::K7, true),
    (KeyMode::K24, true),
];

fn label(key_mode: KeyMode, battle: bool) -> String {
    format!("{}{}", if battle { "battle" } else { "play" }, key_mode.as_str())
}

fn dump(name: &str, size: SurfaceSize, rgba: &[u8]) {
    if let Ok(dir) = std::env::var("BMZ_PREVIEW_DUMP") {
        image::save_buffer(
            Path::new(&dir).join(format!("preview-{name}.png")),
            rgba,
            size.width,
            size.height,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
}

fn load_preview(
    renderer: &mut Renderer,
    manifest: &SkinManifest,
    fixture: &Fixture,
    skin: &SkinConfig,
    target: SkinPreviewTarget,
) -> (Duration, Duration) {
    let runtime = SkinPreviewRuntime::default();
    let mut profile = ProfileConfig::new_default("p", "Name", 0);
    profile.skin = skin.clone();
    let key = PreviewKey::new(target, &profile, [1280, 720], 0);
    let load = preview_skin_load(&fixture.paths, skin, target, Default::default()).unwrap();
    let started = Instant::now();
    let worker = spawn_preview_worker(
        &runtime,
        key,
        load,
        &fixture.paths,
        skin,
        renderer.gpu_uploader().unwrap(),
    )
    .unwrap();
    let uploaded = worker.results.recv().unwrap().result.unwrap();
    let loaded = started.elapsed();
    let installing = Instant::now();
    install_preview_skin(renderer, manifest.clone(), uploaded);
    (loaded, installing.elapsed())
}

/// プレイの見本を、同梱のスキンですべての鍵盤数と BATTLE について実際に描く。
#[test]
#[ignore = "requires a GPU"]
fn play_previews_render_every_bundled_slot() {
    let fixture = Fixture::new();
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 1280, height: 720 }).unwrap();
    renderer.set_default_font_search_paths(vec![fixture.paths.bundled_noto_cjk_font_root()]);
    let manifest = crate::skin_loader::load_default_skin_into_renderer_from_paths(
        &mut renderer,
        &fixture.paths,
    )
    .unwrap();
    for (key_mode, battle) in TARGETS {
        let name = label(key_mode, battle);
        let target = SkinPreviewTarget::Play { key_mode, battle };
        let (loaded, installed) =
            load_preview(&mut renderer, &manifest, &fixture, &fixture.skin, target);
        let [width, height] = renderer.skin_preview_document_size().unwrap();
        let size = preview_size(width, height);
        let sample = Arc::new(PlaySample::new(key_mode, battle));
        let profile = play_preview_profile(&ProfileConfig::new_default("p", "Name", 0));
        let mut run = PlayRun::new(sample, profile, renderer.skin_preview_document().unwrap());
        let scene_us = run.scene_time_of_chart(5_300_000);
        run.advance_to(scene_us);
        let snapshot = run.snapshot(scene_us);
        assert!(snapshot.combo > 0, "{name}");
        assert!(!snapshot.visible_notes.is_empty(), "{name}");
        assert!(
            renderer.render_skin_preview(AppSceneSnapshot::Play(snapshot), size).unwrap().is_some()
        );
        let (_, rgba) = renderer.read_skin_preview_rgba().unwrap().unwrap();
        assert!(rgba.chunks_exact(4).any(|pixel| pixel[..3] != rgba[..3]), "{name} is blank");
        eprintln!(
            "{name}: load {loaded:?}, install {installed:?}, GPU {} bytes",
            renderer.skin_preview_gpu_bytes()
        );
        dump(&name, size, &rgba);
    }
}
