use super::*;
use crate::plan::{MeshBlend, MeshBlendMode, MeshVertex};

fn vertex(x: f32, y: f32, uv: [f32; 2], mul: [f32; 4], add: [f32; 4]) -> MeshVertex {
    MeshVertex { position: [x, y, 0.0, 1.0], uv, mul, add, hsl: [0.0; 3] }
}

/// 正規化 canvas の矩形を 2 つの三角形にしたリスト。
fn quad(rect: Rect, mul: [f32; 4], add: [f32; 4]) -> Vec<MeshVertex> {
    let (x0, y0, x1, y1) = (rect.x, rect.y, rect.x + rect.width, rect.y + rect.height);
    let v = |x, y, u, w| vertex(x, y, [u, w], mul, add);
    vec![
        v(x0, y0, 0.0, 0.0),
        v(x1, y0, 1.0, 0.0),
        v(x1, y1, 1.0, 1.0),
        v(x0, y0, 0.0, 0.0),
        v(x1, y1, 1.0, 1.0),
        v(x0, y1, 0.0, 1.0),
    ]
}

fn mesh_command(
    texture: u32,
    mode: MeshBlendMode,
    premultiplied: bool,
    vertices: Vec<MeshVertex>,
) -> DrawCommand {
    DrawCommand::Mesh {
        texture: TextureId(texture),
        sampling: crate::plan::ImageSampling::Nearest,
        blend: MeshBlend { mode, premultiplied },
        range: 0..vertices.len(),
        vertices: Arc::new(vertices.into()),
    }
}

const HALF: Rect = Rect { x: 0.25, y: 0.25, width: 0.5, height: 0.5 };

#[test]
fn mesh_vertices_are_mapped_through_the_canvas_and_incomplete_triangles_are_dropped() {
    let viewport = CanvasViewport::from_policy(
        SurfaceSize { width: 200, height: 100 },
        CanvasRenderPolicy::default(),
    );
    let mut bytes = Vec::new();
    let mut vertices = quad(HALF, [1.0; 4], [0.0; 4]);
    // 2 つ目の三角形に NaN を混ぜる。三角形ごと落とす。
    vertices[4].uv[0] = f32::NAN;
    encode_mesh_vertices(&mut bytes, &vertices, viewport);
    assert_eq!(bytes.len(), 3 * MESH_VERTEX_BYTES);
    // 3 頂点で割り切れない端数も描かない。
    bytes.clear();
    encode_mesh_vertices(&mut bytes, &quad(HALF, [1.0; 4], [0.0; 4])[..5], viewport);
    assert_eq!(bytes.len(), 3 * MESH_VERTEX_BYTES);
    // w が 0 以下の頂点（カメラの後ろ）を含む三角形も描かない。
    bytes.clear();
    let mut vertices = quad(HALF, [1.0; 4], [0.0; 4]);
    vertices[0].position[3] = 0.0;
    encode_mesh_vertices(&mut bytes, &vertices, viewport);
    assert_eq!(bytes.len(), 3 * MESH_VERTEX_BYTES);
}

#[test]
fn consecutive_meshes_with_the_same_state_share_one_step() {
    let plan = DrawPlan {
        clear: Color::rgb(0.0, 0.0, 0.0),
        commands: vec![
            mesh_command(900, MeshBlendMode::Normal, false, quad(HALF, [1.0; 4], [0.0; 4])),
            mesh_command(900, MeshBlendMode::Normal, false, quad(HALF, [1.0; 4], [0.0; 4])),
            mesh_command(900, MeshBlendMode::Add, false, quad(HALF, [1.0; 4], [0.0; 4])),
            mesh_command(901, MeshBlendMode::Add, false, quad(HALF, [1.0; 4], [0.0; 4])),
        ],
    };
    let geometry =
        encode_plan_geometry(&plan, &TextFrame::default(), SurfaceSize { width: 100, height: 100 });
    let ranges: Vec<_> = geometry
        .steps
        .iter()
        .map(|step| match step {
            DrawStep::Mesh { texture, blend, range, .. } => (texture.0, blend.mode, range.len()),
            other => panic!("unexpected step {other:?}"),
        })
        .collect();
    assert_eq!(
        ranges,
        [
            (900, MeshBlendMode::Normal, 12 * MESH_VERTEX_BYTES),
            (900, MeshBlendMode::Add, 6 * MESH_VERTEX_BYTES),
            (901, MeshBlendMode::Add, 6 * MESH_VERTEX_BYTES),
        ]
    );
    assert_eq!(geometry.stats().mesh_steps, 3);
}

fn render(renderer: &mut Renderer, clear: Color, commands: Vec<DrawCommand>) -> Vec<u8> {
    renderer.last_plan = Some(DrawPlan { clear, commands });
    renderer.render_last_plan().unwrap();
    renderer.read_offscreen_rgba().unwrap()
}

fn pixel(rgba: &[u8], x: usize, y: usize) -> [u8; 4] {
    let i = (y * 100 + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn close(actual: [u8; 4], expected: [u8; 4]) -> bool {
    actual.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 2)
}

#[test]
#[ignore = "requires an offscreen GPU adapter"]
fn mesh_gpu_normal_and_add_follow_the_scene_blend_rules() {
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 100, height: 100 }).unwrap();
    // 1x2: 上が不透明な赤、下が半透明の緑。
    renderer
        .upsert_rgba_texture_ref(TextureId(900), 1, 2, &[255, 0, 0, 255, 0, 255, 0, 128])
        .unwrap();
    let clear = Color::rgb(0.0, 0.0, 1.0);

    // 色は clamp(texel * mul + add)。mul の alpha 0.5 で normal は背景（青）と半分ずつ。
    let rgba = render(
        &mut renderer,
        clear,
        vec![mesh_command(
            900,
            MeshBlendMode::Normal,
            false,
            quad(HALF, [1.0, 1.0, 1.0, 0.5], [0.0; 4]),
        )],
    );
    assert!(close(pixel(&rgba, 5, 5), [0, 0, 255, 255]), "outside: {:?}", pixel(&rgba, 5, 5));
    assert!(close(pixel(&rgba, 50, 30), [128, 0, 128, 255]), "{:?}", pixel(&rgba, 50, 30));

    // add: 背景へ source * alpha を足す。
    let rgba = render(
        &mut renderer,
        clear,
        vec![mesh_command(900, MeshBlendMode::Add, false, quad(HALF, [1.0; 4], [0.0; 4]))],
    );
    assert!(close(pixel(&rgba, 50, 30), [255, 0, 255, 255]), "{:?}", pixel(&rgba, 50, 30));

    // color add は texel * mul の後に足して clamp する。
    let rgba = render(
        &mut renderer,
        clear,
        vec![mesh_command(
            900,
            MeshBlendMode::Normal,
            false,
            quad(HALF, [1.0; 4], [0.0, 0.5, 0.0, 0.0]),
        )],
    );
    assert!(close(pixel(&rgba, 50, 30), [255, 128, 0, 255]), "{:?}", pixel(&rgba, 50, 30));

    // 3 つの三角形リストが描画順どおりに重なる。
    let rgba = render(
        &mut renderer,
        clear,
        vec![
            mesh_command(900, MeshBlendMode::Normal, false, quad(HALF, [1.0; 4], [0.0; 4])),
            mesh_command(
                900,
                MeshBlendMode::Normal,
                false,
                quad(HALF, [0.0, 1.0, 1.0, 1.0], [0.0; 4]),
            ),
        ],
    );
    assert!(close(pixel(&rgba, 50, 30), [0, 0, 0, 255]), "{:?}", pixel(&rgba, 50, 30));
}

#[test]
#[ignore = "requires an offscreen GPU adapter"]
fn mesh_gpu_unpremultiplies_premultiplied_textures_before_the_color_math() {
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 100, height: 100 }).unwrap();
    // premultiplied: 半透明の赤 = (128, 0, 0, 128)。
    renderer.upsert_rgba_texture_ref(TextureId(901), 1, 1, &[128, 0, 0, 128]).unwrap();
    let clear = Color::rgb(0.0, 0.0, 1.0);
    let rgba = render(
        &mut renderer,
        clear,
        vec![mesh_command(901, MeshBlendMode::Normal, true, quad(HALF, [1.0; 4], [0.0; 4]))],
    );
    // 赤 255 を alpha 0.5 で青へ重ねる（premultiplied のまま足すので、二重に暗くならない）。
    assert!(close(pixel(&rgba, 50, 30), [128, 0, 128, 255]), "{:?}", pixel(&rgba, 50, 30));
}

#[test]
#[ignore = "requires an offscreen GPU adapter"]
fn mesh_gpu_every_blend_mode_matches_the_arena_blend_functions() {
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 100, height: 100 }).unwrap();
    // 1x1 のオレンジ (255, 128, 0)。mul の alpha 0.5 で、背景（青）へ重ねる。
    renderer.upsert_rgba_texture_ref(TextureId(902), 1, 1, &[255, 128, 0, 255]).unwrap();
    let clear = Color::rgb(0.0, 0.0, 1.0);
    let half = [1.0, 1.0, 1.0, 0.5];
    // src = (1, 0.5, 0)、a = 0.5、dst = (0, 0, 1)。
    for (mode, expected) in [
        // src * a + dst * (1 - a)
        (MeshBlendMode::Normal, [128, 64, 128]),
        // src * a + dst
        (MeshBlendMode::Add, [128, 64, 255]),
        // dst - src * a
        (MeshBlendMode::Subtract, [0, 0, 255]),
        // (src * a) * dst + dst * (1 - a)
        (MeshBlendMode::Multiply, [0, 0, 128]),
        // (src * a) + dst * (1 - src)
        (MeshBlendMode::Screen, [128, 64, 255]),
        // dst * (1 - a)
        (MeshBlendMode::Erase, [0, 0, 128]),
        // alpha を色にして、src * (1 - dst) + dst * (1 - src)
        (MeshBlendMode::Invert, [128, 128, 128]),
    ] {
        let rgba = render(
            &mut renderer,
            clear,
            vec![mesh_command(902, mode, false, quad(HALF, half, [0.0; 4]))],
        );
        let actual = pixel(&rgba, 50, 50);
        assert!(
            close([actual[0], actual[1], actual[2], 0], [expected[0], expected[1], expected[2], 0]),
            "{mode:?}: {actual:?} != {expected:?}"
        );
        assert_eq!(pixel(&rgba, 5, 5)[..3], [0, 0, 255], "{mode:?} outside");
    }
}

#[test]
#[ignore = "requires an offscreen GPU adapter"]
fn mesh_gpu_applies_the_hsl_shift_before_mul_and_add() {
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 100, height: 100 }).unwrap();
    renderer.upsert_rgba_texture_ref(TextureId(903), 1, 1, &[255, 0, 0, 255]).unwrap();
    let clear = Color::rgb(0.0, 0.0, 0.0);
    let with_hsl = |hsl: [f32; 3]| {
        let mut vertices = quad(HALF, [1.0; 4], [0.0; 4]);
        vertices.iter_mut().for_each(|vertex| vertex.hsl = hsl);
        vec![mesh_command(903, MeshBlendMode::Normal, false, vertices)]
    };
    // 色相を 1/3 回すと、赤は緑になる。
    let rgba = render(&mut renderer, clear, with_hsl([1.0 / 3.0, 0.0, 0.0]));
    assert!(close(pixel(&rgba, 50, 50), [0, 255, 0, 255]), "{:?}", pixel(&rgba, 50, 50));
    // 明るさを +0.25 すると、赤 (l = 0.5) は (255, 128, 128) になる。
    let rgba = render(&mut renderer, clear, with_hsl([0.0, 0.0, 0.25]));
    assert!(close(pixel(&rgba, 50, 50), [255, 128, 128, 255]), "{:?}", pixel(&rgba, 50, 50));
    // 彩度を 0 まで下げると灰色になる。
    let rgba = render(&mut renderer, clear, with_hsl([0.0, -1.0, 0.0]));
    assert!(close(pixel(&rgba, 50, 50), [128, 128, 128, 255]), "{:?}", pixel(&rgba, 50, 50));
    // 0 のときは元の色のまま。
    let rgba = render(&mut renderer, clear, with_hsl([0.0; 3]));
    assert!(close(pixel(&rgba, 50, 50), [255, 0, 0, 255]), "{:?}", pixel(&rgba, 50, 50));
}

#[test]
#[ignore = "requires an offscreen GPU adapter"]
fn mesh_gpu_interpolates_uv_perspective_correctly_from_w() {
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 100, height: 100 }).unwrap();
    // 4x1: 赤 / 緑 / 青 / 黄。
    let texels: Vec<u8> =
        [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 0, 255]].concat();
    renderer.upsert_rgba_texture_ref(TextureId(904), 4, 1, &texels).unwrap();
    // 左の辺は w = 1、右の辺は w = 2。画面の中央では u = 1/3 付近（緑）で、線形補間なら 1/2 付近（青）。
    let v = |x: f32, y: f32, u: f32, w: f32| MeshVertex {
        position: [x, y, 0.0, w],
        uv: [u, 0.5],
        mul: [1.0; 4],
        add: [0.0; 4],
        hsl: [0.0; 3],
    };
    let vertices = vec![
        v(0.25, 0.25, 0.0, 1.0),
        v(0.75, 0.25, 1.0, 2.0),
        v(0.75, 0.75, 1.0, 2.0),
        v(0.25, 0.25, 0.0, 1.0),
        v(0.75, 0.75, 1.0, 2.0),
        v(0.25, 0.75, 0.0, 1.0),
    ];
    let rgba = render(
        &mut renderer,
        Color::rgb(0.0, 0.0, 0.0),
        vec![mesh_command(904, MeshBlendMode::Normal, false, vertices)],
    );
    assert!(close(pixel(&rgba, 50, 50), [0, 255, 0, 255]), "{:?}", pixel(&rgba, 50, 50));
}
