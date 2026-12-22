use std::sync::Arc;

use crate::plan::{ImageSampling, MeshBlend, MeshBlendMode, MeshVertex, MeshVertices, TextureWrap};
use crate::skin::*;

/// renderer が持つ 1x1 の白い texture。頂点の色がそのまま出る。
const WHITE_TEXTURE: SkinTextureId = SkinTextureId(0);
/// 塗りの不透明度（destination の alpha にさらに掛ける）。
const FILL_ALPHA: f32 = 0.5;

/// `radargraph` の六角形。上から時計回りに 6 軸で、中心からの長さは値 / 200。
/// 値が無い間は何も描かない。
pub(in crate::skin::document_render) fn radar_graph_items(
    document: &SkinDocument,
    graph: &SkinRadarGraphDef,
    destination: &SkinDestinationDef,
    frame: ResolvedSkinFrame,
    state: &SkinDrawState,
) -> Vec<SkinRenderItem> {
    let Some(values) = state.read_chart_radar() else {
        return Vec::new();
    };
    let rect = normalize_skin_frame_rect(frame, document.w, document.h);
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return Vec::new();
    }
    let color = skin_hex_color(&graph.color).unwrap_or(Color::rgb(1.0, 0.0, 0.0));
    let tint = |base: f32, scale: i32| base * scale.clamp(0, 255) as f32 / 255.0;
    let mul = [
        tint(color.r, frame.r),
        tint(color.g, frame.g),
        tint(color.b, frame.b),
        tint(color.a, frame.a) * FILL_ALPHA,
    ];
    let vertex = |x: f32, y: f32| MeshVertex {
        position: [x, y, 0.0, 1.0],
        uv: [0.5, 0.5],
        mul,
        add: [0.0; 4],
        hsl: [0.0; 3],
    };
    let center = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    // 描画の座標は上が y = 0。
    let point = |axis: usize| {
        let angle = (axis % values.len()) as f32 * std::f32::consts::FRAC_PI_3;
        let length = f32::from(values[axis % values.len()].min(200)) / 200.0;
        vertex(
            center.0 + angle.sin() * length * rect.width / 2.0,
            center.1 - angle.cos() * length * rect.height / 2.0,
        )
    };
    let vertices: Vec<_> = (0..values.len())
        .flat_map(|axis| [vertex(center.0, center.1), point(axis), point(axis + 1)])
        .collect();
    let mode = if skin_blend_mode(destination.blend) == BlendMode::Add {
        MeshBlendMode::Add
    } else {
        MeshBlendMode::Normal
    };
    let range = 0..vertices.len();
    vec![SkinRenderItem::Mesh {
        texture: WHITE_TEXTURE,
        sampling: ImageSampling::Linear,
        wrap: TextureWrap::default(),
        blend: MeshBlend { mode, premultiplied: false },
        vertices: Arc::new(MeshVertices(vertices)),
        range,
    }]
}
