use super::*;

fn egui_frame(textures_delta: egui::TexturesDelta) -> EguiFrame {
    EguiFrame { primitives: Vec::new(), textures_delta, pixels_per_point: 1.0 }
}

fn render(renderer: &mut Renderer, egui: Option<EguiFrame>) -> Vec<u8> {
    renderer.last_plan =
        Some(DrawPlan { clear: Color::rgb(0.0, 0.0, 1.0), commands: vec![sample_rect()] });
    renderer.pending_egui = egui;
    renderer.render_last_plan().unwrap();
    renderer.read_offscreen_rgba().unwrap()
}

/// primitive が無い frame は pass を省くが、描画結果と texture の更新・解放は変わらない。
#[test]
#[ignore = "requires an offscreen GPU adapter"]
fn egui_frame_without_primitives_keeps_the_image_and_applies_texture_deltas() {
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 64, height: 36 }).unwrap();
    let id = egui::TextureId::Managed(7);
    let image = egui::ColorImage::filled([2, 2], egui::Color32::RED);
    let delta = egui::epaint::ImageDelta::full(image, egui::TextureOptions::LINEAR);
    let without_egui = render(&mut renderer, None);

    let set = egui::TexturesDelta { set: vec![(id, delta)], free: Vec::new() };
    assert_eq!(render(&mut renderer, Some(egui_frame(set))), without_egui);
    assert!(renderer.gpu.as_ref().unwrap().egui.texture_for_test(id).is_some());

    let free = egui::TexturesDelta { set: Vec::new(), free: vec![id] };
    assert_eq!(render(&mut renderer, Some(egui_frame(free))), without_egui);
    assert!(renderer.gpu.as_ref().unwrap().egui.texture_for_test(id).is_none());
}
