use super::*;
use crate::hand_camera::{HandCameraAspect, HandCameraPart, HandCameraView};

const CAMERA_TEXTURE: u32 = 24;

fn document(camera: serde_json::Value, destination_extra: serde_json::Value) -> SkinDocument {
    let mut destination = serde_json::json!({
        "id": "cam",
        "dst": [{ "x": 10, "y": 20, "w": 30, "h": 40 }]
    });
    destination.as_object_mut().unwrap().extend(destination_extra.as_object().unwrap().clone());
    serde_json::from_value(serde_json::json!({
        "type": 0, "w": 100, "h": 100,
        "camera": [camera],
        "destination": [destination]
    }))
    .unwrap()
}

fn state(view: HandCameraView) -> SkinDrawState {
    SkinDrawState {
        hand_camera: Some(HandCameraPart {
            texture_id: CAMERA_TEXTURE,
            frame_size: [640, 480],
            view,
        }),
        ..SkinDrawState::default()
    }
}

fn items(document: &SkinDocument, state: &SkinDrawState) -> Vec<SkinRenderItem> {
    document.static_render_items(&HashMap::new(), state, &SkinTextState::default())
}

fn image(items: &[SkinRenderItem]) -> (Rect, TextureRegion, SkinTextureId) {
    match items {
        [SkinRenderItem::Image { rect, uv, texture, .. }] => (*rect, *uv, *texture),
        other => panic!("expected one image, got {other:?}"),
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn camera_part_is_not_drawn_without_a_camera_picture_or_with_an_invalid_crop() {
    let ok = document(serde_json::json!({ "id": "cam" }), serde_json::json!({}));
    assert!(items(&ok, &SkinDrawState::default()).is_empty());
    assert_eq!(items(&ok, &state(HandCameraView::default())).len(), 1);

    for crop in [
        serde_json::json!({ "id": "cam", "cropX": 0.6, "cropWidth": 0.5 }),
        serde_json::json!({ "id": "cam", "cropHeight": 0.0 }),
        serde_json::json!({ "id": "cam", "cropY": -0.1 }),
    ] {
        let bad = document(crop, serde_json::json!({}));
        assert!(items(&bad, &state(HandCameraView::default())).is_empty());
    }
    // 宣言のない id は何も描かない。
    let undeclared = document(serde_json::json!({ "id": "other" }), serde_json::json!({}));
    assert!(items(&undeclared, &state(HandCameraView::default())).is_empty());
    // 透明なら描かない。
    let clear = document(
        serde_json::json!({ "id": "cam" }),
        serde_json::json!({ "dst": [{ "x": 10, "y": 20, "w": 30, "h": 40, "a": 0 }] }),
    );
    assert!(items(&clear, &state(HandCameraView::default())).is_empty());
}

#[test]
fn default_stretch_fits_the_whole_picture_inside_the_frame() {
    let doc = document(serde_json::json!({ "id": "cam" }), serde_json::json!({}));
    let (rect, uv, texture) = image(&items(&doc, &state(HandCameraView::default())));
    assert_eq!(texture, SkinTextureId(CAMERA_TEXTURE));
    // 640x480 を 30x40 の枠へ縦横比を保って収める（Arena oraja の既定 stretch 1）。
    assert!(near(rect.x, 0.1) && near(rect.width, 0.3));
    assert!(near(rect.height, 0.225) && near(rect.y, 0.4 + (0.4 - 0.225) / 2.0));
    assert!(near(uv.x, 0.0) && near(uv.y, 0.0) && near(uv.width, 1.0) && near(uv.height, 1.0));
}

#[test]
fn stretched_aspect_changes_the_fit_but_not_the_picture_window() {
    let doc = document(serde_json::json!({ "id": "cam" }), serde_json::json!({}));
    // 4:3 の映像を 16:9 へ伸ばすと、30x40 の枠へ 16:9 で収まる。映す範囲は全体のまま。
    let view = HandCameraView { aspect: HandCameraAspect::Fixed(16.0 / 9.0), ..Default::default() };
    let (rect, uv, _) = image(&items(&doc, &state(view)));
    assert!(near(rect.width, 0.3) && near(rect.height, 0.3 * 9.0 / 16.0), "{rect:?}");
    assert!(near(uv.x, 0.0) && near(uv.y, 0.0) && near(uv.width, 1.0) && near(uv.height, 1.0));
    // 反転・拡大と組み合わせても、範囲の計算は伸縮に影響されない。
    let zoomed = HandCameraView { zoom: 2.0, flip_horizontal: true, ..view };
    let (_, uv, _) = image(&items(&doc, &state(zoomed)));
    assert!(near(uv.x, 0.75) && near(uv.width, -0.5), "{uv:?}");
}

#[test]
fn skin_crop_picks_the_window_and_stretch_three_fills_the_frame() {
    let doc = document(
        serde_json::json!({ "id": "cam", "cropX": 0.25, "cropY": 0.25, "cropWidth": 0.5, "cropHeight": 0.5 }),
        serde_json::json!({ "stretch": 3 }),
    );
    let (rect, uv, _) = image(&items(&doc, &state(HandCameraView::default())));
    // 枠いっぱい。切り出しは 320x240（4:3）なので、30x40 の枠に合わせて左右が切り落とされる。
    assert!(
        near(rect.x, 0.1) && near(rect.width, 0.3) && near(rect.y, 0.4) && near(rect.height, 0.4)
    );
    assert!(near(uv.y, 0.25) && near(uv.height, 0.5));
    assert!(uv.width < 0.5 && near(uv.x + uv.width / 2.0, 0.5));
}

#[test]
fn view_zoom_crop_position_and_flips_apply_inside_the_skin_crop() {
    let doc = document(serde_json::json!({ "id": "cam" }), serde_json::json!({ "stretch": 0 }));
    // 200% で半分の範囲。切り抜き位置 X を右端にすると映像の右半分。
    let view = HandCameraView { zoom: 2.0, crop_x: 1.0, ..HandCameraView::default() };
    let (_, uv, _) = image(&items(&doc, &state(view)));
    assert!(near(uv.x, 0.5) && near(uv.width, 0.5) && near(uv.y, 0.25) && near(uv.height, 0.5));
    // 左右反転しても切り抜き位置は見た目の向き: 見た目の右端 = 元映像の左半分（uv は逆向き）。
    let view = HandCameraView { flip_horizontal: true, ..view };
    let (_, uv, _) = image(&items(&doc, &state(view)));
    assert!(near(uv.x, 0.5) && near(uv.width, -0.5), "{uv:?}");
    // 見た目の左端 = 元映像の右半分。
    let view = HandCameraView { crop_x: 0.0, ..view };
    let (_, uv, _) = image(&items(&doc, &state(view)));
    assert!(near(uv.x, 1.0) && near(uv.width, -0.5), "{uv:?}");
    // 上下反転。
    let view = HandCameraView { flip_vertical: true, ..HandCameraView::default() };
    let (_, uv, _) = image(&items(&doc, &state(view)));
    assert!(near(uv.y, 1.0) && near(uv.height, -1.0));
}

#[test]
fn display_offset_shifts_inside_the_frame_and_is_cut_at_its_edge() {
    let doc = document(serde_json::json!({ "id": "cam" }), serde_json::json!({ "stretch": 0 }));
    let view = HandCameraView { offset_x: 0.5, offset_y: -0.25, ..HandCameraView::default() };
    let (rect, uv, _) = image(&items(&doc, &state(view)));
    // 枠 (x 0.1..0.4, y 0.4..0.8) の中で右へ半分・上へ4分の1ずらし、はみ出した所を切り落とす。
    assert!(near(rect.x, 0.25) && near(rect.width, 0.15));
    assert!(near(rect.y, 0.4) && near(rect.height, 0.3));
    assert!(near(uv.x, 0.0) && near(uv.width, 0.5) && near(uv.y, 0.25) && near(uv.height, 0.75));
    // 全部枠の外へずらすと何も出ない。
    let gone = HandCameraView { offset_x: 1.0, ..HandCameraView::default() };
    let moved = HandCameraView { offset_x: 1.0, ..gone };
    assert!(items(&doc, &state(moved)).is_empty());
}

#[test]
fn camera_picture_changes_do_not_depend_on_other_destinations_or_bga() {
    let doc: SkinDocument = serde_json::from_value(serde_json::json!({
        "type": 0, "w": 100, "h": 100,
        "bga": { "id": "bga" },
        "camera": [{ "id": "cam" }],
        "destination": [
            { "id": "bga", "dst": [{ "x": 0, "y": 0, "w": 50, "h": 50 }] },
            { "id": "cam", "dst": [{ "x": 50, "y": 0, "w": 50, "h": 50 }] }
        ]
    }))
    .unwrap();
    let state = SkinDrawState {
        has_bga: true,
        bga_base: Some(SkinBgaFrame::opaque(
            SkinTextureId(20000),
            SkinImageSize { width: 8.0, height: 8.0 },
        )),
        ..state(HandCameraView::default())
    };
    let drawn = items(&doc, &state);
    // BGA はそのまま出て、カメラは別の部品として足される（二重に置き換えない）。
    let textures: Vec<_> = drawn
        .iter()
        .filter_map(|item| match item {
            SkinRenderItem::Image { texture, .. } => Some(texture.0),
            _ => None,
        })
        .collect();
    assert_eq!(textures, [20000, CAMERA_TEXTURE]);
}

/// 映像1画素が画面で横・縦に何倍になっているか（キャンバス 100x100 を前提）。比が 1 から離れるほど歪んでいる。
fn distortion(rect: Rect, uv: TextureRegion, frame_size: [u32; 2]) -> f32 {
    let sx = rect.width / (uv.width.abs() * frame_size[0] as f32);
    let sy = rect.height / (uv.height.abs() * frame_size[1] as f32);
    sx / sy
}

#[test]
fn aspect_stretches_the_picture_inside_the_frame_for_every_stretch_kind() {
    let free = |x: f32, y: f32| HandCameraView {
        aspect: HandCameraAspect::Free { x, y },
        ..Default::default()
    };
    for stretch in 0..=10 {
        let doc =
            document(serde_json::json!({ "id": "cam" }), serde_json::json!({ "stretch": stretch }));
        let (rect0, uv0, _) = image(&items(&doc, &state(HandCameraView::default())));
        let base = distortion(rect0, uv0, [640, 480]);
        for (x, y, ratio) in [(1.5, 1.0, 1.5), (1.0, 2.0, 0.5), (0.5, 1.0, 0.5)] {
            let (rect, uv, _) = image(&items(&doc, &state(free(x, y))));
            let got = distortion(rect, uv, [640, 480]) / base;
            assert!(
                (got - ratio).abs() < 1e-3,
                "stretch {stretch} free({x},{y}): distortion x{got}, want x{ratio}; {rect:?} {uv:?}"
            );
            // 枠の外へは出ない（枠は 0.1..0.4 × 0.4..0.8）。
            assert!(rect.x >= 0.1 - 1e-4 && rect.x + rect.width <= 0.4 + 1e-4, "{rect:?}");
            assert!(rect.y >= 0.4 - 1e-4 && rect.y + rect.height <= 0.8 + 1e-4, "{rect:?}");
        }
    }
}

#[test]
fn aspect_combines_with_zoom_crop_and_flip_in_the_skin_frame() {
    for stretch in [0, 1, 3, 9] {
        let doc =
            document(serde_json::json!({ "id": "cam" }), serde_json::json!({ "stretch": stretch }));
        let plain =
            HandCameraView { zoom: 2.0, crop_x: 1.0, flip_horizontal: true, ..Default::default() };
        let wide = HandCameraView { aspect: HandCameraAspect::Fixed(16.0 / 9.0), ..plain };
        let (r0, u0, _) = image(&items(&doc, &state(plain)));
        let (r1, u1, _) = image(&items(&doc, &state(wide)));
        let got = distortion(r1, u1, [640, 480]) / distortion(r0, u0, [640, 480]);
        assert!((got - 4.0 / 3.0).abs() < 1e-3, "stretch {stretch}: x{got}");
        // 反転の向きと、映す範囲の中心は伸縮で動かない。
        assert!(u1.width < 0.0, "stretch {stretch}: {u1:?}");
        assert!(near(u1.x + u1.width / 2.0, u0.x + u0.width / 2.0), "stretch {stretch}");
    }
}

/// BGA 枠表示: 焼いたテクスチャの大きさに 4:3 / 16:9 の伸縮を掛けた元の大きさと、伸縮をスキンへ渡す。
fn bga_state(aspect: HandCameraAspect) -> SkinDrawState {
    let stretch = aspect.stretch([640, 480]);
    SkinDrawState {
        has_bga: true,
        bga_enabled: true,
        bga_base: Some(SkinBgaFrame::opaque(
            SkinTextureId(CAMERA_TEXTURE),
            SkinImageSize { width: 640.0 * stretch.fit_ratio, height: 480.0 },
        )),
        hand_camera_bga_stretch: Some(stretch),
        ..SkinDrawState::default()
    }
}

fn bga_document(stretch: i32) -> SkinDocument {
    serde_json::from_value(serde_json::json!({
        "type": 0, "w": 100, "h": 100,
        "bga": { "id": "bga" },
        "destination": [
            { "id": "bga", "stretch": stretch,
              "dst": [{ "x": 10, "y": 20, "w": 30, "h": 40 }] }
        ]
    }))
    .unwrap()
}

#[test]
fn aspect_stretches_the_picture_inside_the_bga_frame_for_every_stretch_kind() {
    for stretch in 0..=10 {
        let doc = bga_document(stretch);
        let (rect0, uv0, _) = image(&items(&doc, &bga_state(HandCameraAspect::Original)));
        let base = distortion(rect0, uv0, [640, 480]);
        // 4:3 の映像なので、Fixed(2.0) は横 1.5 倍。
        for (aspect, ratio) in
            [(HandCameraAspect::Fixed(2.0), 1.5), (HandCameraAspect::Fixed(2.0 / 3.0), 0.5)]
        {
            let (rect, uv, _) = image(&items(&doc, &bga_state(aspect)));
            let got = distortion(rect, uv, [640, 480]) / base;
            assert!(
                (got - ratio).abs() < 1e-3,
                "bga stretch {stretch} x{ratio}: distortion x{got}; {rect:?} {uv:?}"
            );
            // 枠いっぱいの収め方は、広げても枠の外へは出さない（はみ出す収め方は従来どおりスキンの切り抜きに任せる）。
            if stretch == 0 {
                assert!(rect.x >= 0.1 - 1e-4 && rect.x + rect.width <= 0.4 + 1e-4, "{rect:?}");
            }
        }
    }
}

/// 映像1画素が画面で横・縦に何倍か（キャンバス 100x100 を前提）。
fn pixel_scale(rect: Rect, uv: TextureRegion) -> [f32; 2] {
    [rect.width / (uv.width.abs() * 640.0), rect.height / (uv.height.abs() * 480.0)]
}

#[test]
fn free_stretch_changes_width_and_height_separately_in_every_frame_and_stretch_kind() {
    for stretch in 0..=10 {
        let camera =
            document(serde_json::json!({ "id": "cam" }), serde_json::json!({ "stretch": stretch }));
        let bga = bga_document(stretch);
        let free = |x: f32, y: f32| HandCameraAspect::Free { x, y };
        let part = |aspect| {
            image(&items(&camera, &state(HandCameraView { aspect, ..Default::default() })))
        };
        let frame = |aspect| image(&items(&bga, &bga_state(aspect)));
        let draws: [&dyn Fn(HandCameraAspect) -> (Rect, TextureRegion, SkinTextureId); 2] =
            [&part, &frame];
        for (index, draw) in draws.into_iter().enumerate() {
            let (rect0, uv0, _) = draw(HandCameraAspect::Original);
            // 100% / 100% は「元のまま」と同じ。
            assert_eq!(draw(free(1.0, 1.0)), draw(HandCameraAspect::Original), "{stretch}");
            let base = pixel_scale(rect0, uv0);
            for (x, y) in [(1.0, 1.5), (1.5, 1.0), (1.5, 1.5), (1.0, 0.5), (0.5, 1.0)] {
                let (rect, uv, _) = draw(free(x, y));
                let got = pixel_scale(rect, uv);
                assert!(
                    (got[0] / base[0] - x).abs() < 1e-3 && (got[1] / base[1] - y).abs() < 1e-3,
                    "{index} stretch {stretch} free({x},{y}): {got:?} vs {base:?}"
                );
                // 掛けていない向きの大きさは変わらず、縮めた向きはそのまま小さくなる。
                // （2 などは元の映像が枠より大きく、縮めると切れていた所が見えてくるので除く。）
                let inside = [0, 1, 3].contains(&stretch);
                if x == 1.0 {
                    assert!(near(rect.width, rect0.width), "{index} {stretch} {rect:?}");
                }
                if y == 1.0 {
                    assert!(near(rect.height, rect0.height), "{index} {stretch} {rect:?}");
                }
                if inside && x < 1.0 {
                    assert!(near(rect.width, rect0.width * x), "{index} {stretch} {rect:?}");
                }
                if inside && y < 1.0 {
                    assert!(near(rect.height, rect0.height * y), "{index} {stretch} {rect:?}");
                }
            }
        }
        // 縦横比を保って枠の内側へ収める 1 は、空いている縦方向へは大きくなる。
        if stretch == 1 {
            let (rect0, ..) = part(HandCameraAspect::Original);
            let (tall, ..) = part(free(1.0, 1.5));
            assert!(near(tall.width, rect0.width) && near(tall.height, rect0.height * 1.5));
        }
    }
}
