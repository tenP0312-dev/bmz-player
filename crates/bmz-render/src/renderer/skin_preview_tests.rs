use super::*;
use crate::scene::{FrontScreenState, FrontSnapshot};

fn document(json: &str) -> SkinDocument {
    serde_json::from_str(json).unwrap()
}

fn context(json: &str, source: Option<TextureId>) -> SkinContext {
    let sources = source.map(|texture| crate::skin::SkinDocumentTexture {
        source_id: "1".into(),
        texture: crate::skin::SkinTextureId(texture.0),
        source_size: SkinImageSize { width: 1.0, height: 1.0 },
    });
    SkinContext::from_manifest_and_document(
        crate::skin::default_skin_manifest(),
        document(json),
        sources,
    )
}

const TITLE: &str = r#"{"type":30,"w":64,"h":36,
    "image":[{"id":"a","src":1,"x":0,"y":0,"w":1,"h":1}],
    "destination":[{"id":"a","dst":[{"x":0,"y":0,"w":64,"h":36}]}]}"#;

#[test]
fn releasing_the_preview_keeps_the_real_fonts_and_skins() {
    let mut renderer = Renderer::default();
    renderer.set_title_skin_context(context(TITLE, Some(TextureId(45_000))));
    renderer.set_font_fallbacks("title:0", vec!["title:1".into()]);
    renderer.set_font_fallbacks("preview:title:0", vec!["preview:title:1".into()]);
    renderer.set_skin_preview_context(context(TITLE, Some(TextureId(SKIN_PREVIEW_TEXTURE_BASE))));
    assert!(renderer.has_skin_preview());
    let in_use = renderer.active_skin_texture_ids();
    assert!(in_use.contains(&crate::skin::SkinTextureId(45_000)));
    assert!(in_use.contains(&crate::skin::SkinTextureId(SKIN_PREVIEW_TEXTURE_BASE)));

    renderer.release_skin_preview();

    assert!(!renderer.has_skin_preview());
    assert!(renderer.has_title_skin());
    assert_eq!(renderer.font_fallbacks.keys().collect::<Vec<_>>(), ["title:0"]);
    let in_use = renderer.active_skin_texture_ids();
    assert!(in_use.contains(&crate::skin::SkinTextureId(45_000)));
    assert!(!in_use.contains(&crate::skin::SkinTextureId(SKIN_PREVIEW_TEXTURE_BASE)));
}

#[test]
#[ignore = "requires a GPU"]
fn preview_draws_only_its_own_textures_and_leaves_the_screen_alone() {
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 64, height: 36 }).unwrap();
    // 本物のタイトルのスキンは赤、見本は緑。
    renderer.upsert_rgba_texture_ref(TextureId(45_000), 1, 1, &[255, 0, 0, 255]).unwrap();
    renderer.set_title_skin_context(context(TITLE, Some(TextureId(45_000))));
    let scene = || {
        AppSceneSnapshot::Front(FrontSnapshot {
            screen: FrontScreenState { skinned: true, ..Default::default() },
            ..Default::default()
        })
    };
    renderer.render_scene(scene()).unwrap();
    let real_plan = renderer.last_plan().unwrap().clone();

    let prepared = renderer.gpu_uploader().unwrap().upload(1, 1, &[0, 255, 0, 255]).unwrap();
    let id = renderer.insert_skin_preview_texture(prepared).unwrap();
    assert!(is_skin_preview_texture(id));
    renderer.set_skin_preview_context(context(TITLE, Some(id)));
    let size = SurfaceSize { width: 32, height: 18 };
    assert!(renderer.render_skin_preview(scene(), size).unwrap().is_some());
    let (read_size, pixels) = renderer.read_skin_preview_rgba().unwrap().unwrap();
    assert_eq!(read_size, size);
    assert_eq!(&pixels[..4], &[0, 255, 0, 255]);
    assert_eq!(renderer.last_plan().unwrap(), &real_plan);
    renderer.render_last_plan().unwrap();
    assert_eq!(&renderer.read_offscreen_rgba().unwrap()[..4], &[255, 0, 0, 255]);

    // 見本が本物のテクスチャを指していても描かない。
    renderer.set_skin_preview_context(context(TITLE, Some(TextureId(45_000))));
    renderer.render_skin_preview(scene(), size).unwrap();
    let (_, pixels) = renderer.read_skin_preview_rgba().unwrap().unwrap();
    assert_eq!(&pixels[..4], &[0, 0, 0, 255]);

    // 透明な画面でも egui には不透明で渡す。
    renderer.set_skin_preview_context(context(r#"{"type":5,"w":64,"h":36}"#, None));
    renderer.render_skin_preview(scene(), size).unwrap();
    let (_, pixels) = renderer.read_skin_preview_rgba().unwrap().unwrap();
    assert_eq!(pixels[3], 255);

    renderer.release_skin_preview();
    assert_eq!(renderer.skin_preview_gpu_bytes(), 0);
    let gpu = renderer.gpu.as_ref().unwrap();
    assert!(!gpu.image_textures.contains_key(&id));
    assert!(gpu.image_textures.contains_key(&TextureId(45_000)));
    renderer.render_last_plan().unwrap();
    assert_eq!(&renderer.read_offscreen_rgba().unwrap()[..4], &[255, 0, 0, 255]);
}

/// `deferredSources` の画像は見本でも描き、描いている間だけ GPU に置く。本物の画面が
/// 持つ分とは互いに追い出さない。
#[test]
#[ignore = "requires a GPU"]
fn preview_draws_deferred_images_apart_from_the_real_ones() {
    use crate::assets::deferred::DeferredImage;
    let deferred = |pixels: [u8; 4]| {
        let image = RgbaImageAsset { width: 1, height: 1, pixels: pixels.to_vec() };
        Arc::new(DeferredImage::encode(&image).unwrap())
    };
    let scene = || {
        AppSceneSnapshot::Front(FrontSnapshot {
            screen: FrontScreenState { skinned: true, ..Default::default() },
            ..Default::default()
        })
    };
    let resident = |renderer: &Renderer, id: TextureId| {
        renderer.gpu.as_ref().unwrap().image_textures.contains_key(&id)
    };
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 64, height: 36 }).unwrap();
    let real = TextureId(45_000);
    renderer.upsert_deferred_image(real, deferred([255, 0, 0, 255]));
    renderer.set_title_skin_context(context(TITLE, Some(real)));
    renderer.render_scene(scene()).unwrap();
    assert!(resident(&renderer, real));

    let size = SurfaceSize { width: 32, height: 18 };
    let id = renderer.insert_skin_preview_deferred_image(deferred([0, 255, 0, 255]));
    assert!(is_skin_preview_texture(id));
    assert!(!resident(&renderer, id));
    renderer.set_skin_preview_context(context(TITLE, Some(id)));
    renderer.render_skin_preview(scene(), size).unwrap();
    let (_, pixels) = renderer.read_skin_preview_rgba().unwrap().unwrap();
    assert_eq!(&pixels[..4], &[0, 255, 0, 255]);
    assert!(resident(&renderer, id) && resident(&renderer, real));

    // 本物の画面を描いても、見本の画像は残る。
    renderer.render_scene(scene()).unwrap();
    assert_eq!(&renderer.read_offscreen_rgba().unwrap()[..4], &[255, 0, 0, 255]);
    assert!(resident(&renderer, id));

    // 描かなくなった見本の画像だけを GPU から外す。
    renderer.set_skin_preview_context(context(r#"{"type":30,"w":64,"h":36}"#, Some(id)));
    renderer.render_skin_preview(scene(), size).unwrap();
    assert!(!resident(&renderer, id) && resident(&renderer, real));

    renderer.set_skin_preview_context(context(TITLE, Some(id)));
    renderer.render_skin_preview(scene(), size).unwrap();
    assert!(resident(&renderer, id));
    renderer.release_skin_preview();
    assert!(!resident(&renderer, id) && resident(&renderer, real));
    assert_eq!(renderer.skin_preview_gpu_bytes(), 0);
}

/// Workers copy through their own staging buffer, whose rows are padded.
#[test]
#[ignore = "requires a GPU"]
fn textures_uploaded_by_a_worker_keep_every_pixel_when_rows_are_padded() {
    const SIDE: u32 = 37;
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: SIDE, height: SIDE }).unwrap();
    let pixels: Vec<u8> = (0..SIDE * SIDE)
        .flat_map(|i| [(i % SIDE) as u8 * 6, (i / SIDE) as u8 * 6, (i % 251) as u8, 255])
        .collect();
    let uploader = renderer.gpu_uploader().unwrap();
    let source = pixels.clone();
    let prepared =
        thread::spawn(move || uploader.upload(SIDE, SIDE, &source).unwrap()).join().unwrap();
    assert!(renderer.insert_prepared_texture(TextureId(900), prepared));
    renderer.last_plan = Some(DrawPlan {
        clear: Color::rgb(0.0, 0.0, 0.0),
        commands: vec![DrawCommand::Image {
            rect: Rect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 },
            uv: crate::plan::UvRect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 },
            texture: TextureId(900),
            tint: Color::rgb(1.0, 1.0, 1.0),
            blend: BlendMode::Normal,
            source_size: None,
            sampling: crate::plan::ImageSampling::Nearest,
        }],
    });
    renderer.render_last_plan().unwrap();
    assert_eq!(renderer.read_offscreen_rgba().unwrap(), pixels);
}
