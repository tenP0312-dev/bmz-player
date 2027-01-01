//! 変わらない mesh の encode と転送を省いても、buffer の内容と描画結果が変わらないこと。

use super::*;
use crate::plan::{MeshBlend, MeshBlendMode, MeshVertex, MeshVertices};

const SIZE: SurfaceSize = SurfaceSize { width: 96, height: 54 };

/// 左上が (x, y)、一辺 0.25 の三角形 `triangles` 個分の頂点。
fn vertices(x: f32, y: f32, triangles: usize) -> Arc<MeshVertices> {
    let corner = |dx: f32, dy: f32| MeshVertex {
        position: [x + dx, y + dy, 0.0, 1.0],
        uv: [0.0, 0.0],
        mul: [1.0; 4],
        add: [0.0; 4],
        hsl: [0.0; 3],
    };
    let triangle = [corner(0.0, 0.0), corner(0.25, 0.0), corner(0.0, 0.25)];
    Arc::new(triangle.repeat(triangles).into())
}

/// texture 0（組み込みの白）を使う mesh。blend を変えると step が分かれる。
fn mesh(vertices: &Arc<MeshVertices>, mode: MeshBlendMode) -> DrawCommand {
    DrawCommand::Mesh {
        texture: TextureId(0),
        sampling: crate::plan::ImageSampling::Nearest,
        wrap: Default::default(),
        blend: MeshBlend { mode, premultiplied: false },
        range: 0..vertices.len(),
        vertices: Arc::clone(vertices),
    }
}

/// 続けて描く frame の列。各要素は、直前の frame からの変化を1つ含む。
fn frames() -> Vec<(&'static str, Vec<DrawCommand>, CanvasViewport)> {
    let full = CanvasViewport::from_policy(SIZE, CanvasRenderPolicy::default());
    let narrow = CanvasViewport {
        rect: Rect { x: 0.125, y: 0.0, width: 0.75, height: 1.0 },
        content_size: SIZE,
    };
    let (a, b, c) = (vertices(0.0, 0.0, 2), vertices(0.4, 0.1, 3), vertices(0.7, 0.6, 1));
    let normal = MeshBlendMode::Normal;
    let add = MeshBlendMode::Add;
    let moved = vertices(0.1, 0.5, 3);
    let longer = vertices(0.3, 0.3, 5);
    let base = vec![mesh(&a, normal), mesh(&b, add), mesh(&c, normal)];
    let changed = vec![mesh(&a, normal), mesh(&moved, add), mesh(&c, normal)];
    let shifted = vec![mesh(&a, normal), mesh(&longer, add), mesh(&c, normal)];
    let shorter = vec![mesh(&c, normal), mesh(&a, add)];
    vec![
        ("first", base.clone(), full),
        ("unchanged", base.clone(), full),
        ("one mesh replaced", changed, full),
        ("later meshes shift", shifted, full),
        ("viewport", base.clone(), narrow),
        ("viewport restored", base.clone(), full),
        ("fewer and reordered", shorter, full),
        ("empty", Vec::new(), full),
        ("back", base.clone(), full),
        ("buffer grows", vec![mesh(&vertices(0.0, 0.0, 400), normal), mesh(&c, add)], full),
        ("after growth", base, full),
    ]
}

fn encode(commands: &[DrawCommand], viewport: CanvasViewport, geometry: &mut PlanGeometry) {
    encode_plan_geometry_into(
        commands,
        &TextFrame::default(),
        SIZE,
        viewport,
        &mut |_, _| None,
        geometry,
    );
}

#[test]
fn reused_mesh_bytes_and_dirty_ranges_match_a_fresh_encode() {
    let mut geometry = PlanGeometry::default();
    // GPU buffer の代わり。書き換わった範囲だけを写す。
    let mut uploaded: Vec<u8> = Vec::new();
    for (name, commands, viewport) in frames() {
        encode(&commands, viewport, &mut geometry);
        let mut fresh = PlanGeometry::default();
        encode(&commands, viewport, &mut fresh);
        assert_eq!(geometry.meshes, fresh.meshes, "{name}");
        assert_eq!(format!("{:?}", geometry.steps), format!("{:?}", fresh.steps), "{name}");

        uploaded.resize(uploaded.len().max(geometry.meshes.len()), 0);
        for range in geometry.mesh_reuse.dirty() {
            uploaded[range.clone()].copy_from_slice(&geometry.meshes[range.clone()]);
        }
        assert_eq!(uploaded[..geometry.meshes.len()], geometry.meshes[..], "{name}");

        let written: usize = geometry.mesh_reuse.dirty().iter().map(|range| range.len()).sum();
        match name {
            "unchanged" => assert_eq!(written, 0),
            "one mesh replaced" => assert_eq!(written, 9 * MESH_VERTEX_BYTES),
            "later meshes shift" => assert_eq!(written, (15 + 3) * MESH_VERTEX_BYTES),
            "viewport" => assert_eq!(written, geometry.meshes.len()),
            _ => {}
        }
    }
}

/// 保持している頂点バッファは、評価側の使い回し（`Arc::get_mut`）で書き換わらない。
/// 使われなくなったら手放す。
#[test]
fn mesh_reuse_holds_vertices_only_while_they_are_drawn() {
    let full = CanvasViewport::from_policy(SIZE, CanvasRenderPolicy::default());
    let mut geometry = PlanGeometry::default();
    let mut a = vertices(0.0, 0.0, 1);
    encode(&[mesh(&a, MeshBlendMode::Normal)], full, &mut geometry);
    assert!(Arc::get_mut(&mut a).is_none());
    encode(&[], full, &mut geometry);
    assert!(Arc::get_mut(&mut a).is_some());
}

fn render(renderer: &mut Renderer, commands: &[DrawCommand]) -> Vec<u8> {
    renderer.last_plan =
        Some(DrawPlan { clear: Color::rgb(0.0, 0.0, 0.2), commands: commands.to_vec() });
    renderer.render_last_plan().unwrap();
    renderer.read_offscreen_rgba().unwrap()
}

#[test]
#[ignore = "requires an offscreen GPU adapter"]
fn mesh_gpu_reused_vertices_render_like_a_fresh_renderer() {
    let mut reused = Renderer::default();
    reused.attach_offscreen(SIZE).unwrap();
    for (name, commands, viewport) in frames() {
        // canvas の指定で viewport を変える（frame 列の narrow は縦横比 4:3 の canvas）。
        let policy = if viewport.is_identity() {
            CanvasRenderPolicy::default()
        } else {
            CanvasRenderPolicy {
                fit_mode: CanvasFitMode::Contain,
                canvas_size: Some(CanvasSize { width: 4, height: 3 }),
            }
        };
        let mut fresh = Renderer::default();
        fresh.attach_offscreen(SIZE).unwrap();
        reused.last_plan_canvas_policy = policy;
        fresh.last_plan_canvas_policy = policy;
        assert_eq!(render(&mut reused, &commands), render(&mut fresh, &commands), "{name}");
    }
}
