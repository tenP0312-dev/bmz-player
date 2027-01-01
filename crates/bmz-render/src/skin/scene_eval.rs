//! Skin Scene v1 の評価（Arena oraja 互換）。
//!
//! 検証済みの [`LoadedScene`] を 1 tick で評価し、三角形リストの [`SkinRenderItem::Mesh`] を作る。
//! 時間・instance・変形・色は Arena oraja の `SceneClock` / `SceneEvaluator` と同じ式で、
//! 行列は列優先（`m[col * 4 + row]`）の 4x4 float です。
//!
//! メッシュ、`affine2` / `affine3` / `trs`、`colorTrack`（HSL を含む）、全 7 種の合成、`orthographic` /
//! `focal` のカメラ、`clipRectTrack`（入れ子を含む）、時間・instance・depth、root の写しに対応する。
//!
//! マスクは、投影した矩形が全て軸に平行なら scissor（`PushClip`）、そうでなければ三角形を CPU で
//! 凸四角形に切り取る。Arena oraja の stencil と同じ「hard mask」の結果になり、stencil 用の
//! render target を追加しなくてよい。

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

use super::*;
use crate::plan::{ImageSampling, MeshBlend, MeshBlendMode, MeshVertex, MeshVertices, TextureWrap};

#[path = "scene_eval/cache.rs"]
mod cache;
use cache::{LeafList, SceneInputs};

type Mat = [f32; 16];

const IDENTITY: Mat = [
    1.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, //
    0.0, 0.0, 0.0, 1.0,
];

/// 既定の quad（mesh を省略した texture leaf）。`0..1` の矩形。
const UNIT_POSITIONS: [f32; 12] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0];
const UNIT_INDICES: [usize; 6] = [0, 1, 2, 2, 3, 0];
/// 画像が top-left / bottom-left のどちらの origin でも正立する既定 UV。
const TOP_LEFT_UNIT_UV: [f32; 8] = [0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
const BOTTOM_LEFT_UNIT_UV: [f32; 8] = [0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0];

/// 1 つの scene object を描くための destination 側の値。
pub(in crate::skin) struct SceneObjectFrame {
    /// destination の矩形（skin の pixel、bottom-left origin）。
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// 度。beatoraja と同じく反時計回りが正。
    pub angle_deg: f32,
    /// destination の色（0..1）。
    pub color: [f32; 4],
}

/// スキンの `scenes[]` が決める時間の進め方。
#[derive(Debug, Clone, Copy)]
pub(in crate::skin) struct SceneClockParams {
    pub cycle_ms: i32,
    pub playback_rate: f32,
    pub looping: bool,
}

/// `tick = floor(elapsed_us * playbackRate * ticksPerSecond / 1e6)`。`loop` なら `cycle` で割った余り、
/// そうでなければ `0..=cycle` に収める。
pub(in crate::skin) fn scene_tick(
    scene: &SceneDocument,
    elapsed_us: i64,
    params: SceneClockParams,
) -> i64 {
    let ticks_per_second = scene.timebase.ticks_per_second;
    let cycle_ticks = if params.cycle_ms > 0 {
        ((f64::from(params.cycle_ms) * ticks_per_second as f64 / 1000.0).round() as i64).max(1)
    } else {
        scene.duration
    };
    let scaled = elapsed_us as f64 * f64::from(params.playback_rate);
    let tick = floor_to_i64(scaled * ticks_per_second as f64 / 1_000_000.0);
    if params.looping && cycle_ticks > 0 {
        tick.rem_euclid(cycle_ticks)
    } else if tick < 0 {
        0
    } else if cycle_ticks > 0 && tick > cycle_ticks {
        cycle_ticks
    } else {
        tick
    }
}

fn floor_to_i64(value: f64) -> i64 {
    if value.is_nan() {
        0
    } else if value >= i64::MAX as f64 {
        i64::MAX
    } else if value <= i64::MIN as f64 {
        i64::MIN
    } else {
        value.floor() as i64
    }
}

/// `focal` のカメラの後ろ（または焦点距離が 0 以下）にある図形を落とす閾値。
const CAMERA_EPSILON: f32 = 0.0001;
/// 投影したマスクの矩形が軸に平行と見なす誤差（skin の pixel）。
const AXIS_EPSILON: f32 = 0.01;
const DEFAULT_CAMERA: [f32; 4] = [0.0, 0.0, -1.0, 1.0];

#[derive(Clone, Copy, PartialEq)]
struct Level {
    world: Mat,
    mul: [f32; 4],
    add: [f32; 4],
    hsl: [f32; 3],
    focal: bool,
    /// 中心 xyz と焦点距離。
    camera: [f32; 4],
    /// `Batcher::masks` のうち、この level で有効な数。
    masks: usize,
}

/// `clipRectTrack` が作る hard mask。矩形は `world` の局所座標で、camera の投影を通す。
#[derive(Clone, Copy, PartialEq)]
struct Mask {
    world: Mat,
    rect: [f32; 4],
    focal: bool,
    camera: [f32; 4],
}

/// 画面（skin の pixel）上の頂点。`w` は clip-space W（遠近の UV 補間に使う）。
#[derive(Clone, Copy)]
struct ClipVertex {
    x: f32,
    y: f32,
    w: f32,
    u: f32,
    v: f32,
}

/// 投影した点。`focal` は `w = (z - cz) / f`、画面座標は `(cx*w + x - cx) / w`。
/// カメラの後ろ（`z - cz <= 0.0001`）や焦点距離が 0 以下では `None`。
fn project(point: [f32; 3], focal: bool, camera: [f32; 4]) -> Option<(f32, f32, f32)> {
    if !focal {
        return Some((point[0], point[1], 1.0));
    }
    let denominator = point[2] - camera[2];
    if denominator <= CAMERA_EPSILON || camera[3] <= 0.0 {
        return None;
    }
    let w = denominator / camera[3];
    let x = camera[0] * w + point[0] - camera[0];
    let y = camera[1] * w + point[1] - camera[1];
    Some((x / w, y / w, w))
}

fn transform_point(matrix: &Mat, x: f32, y: f32, z: f32) -> [f32; 3] {
    [
        matrix[0] * x + matrix[4] * y + matrix[8] * z + matrix[12],
        matrix[1] * x + matrix[5] * y + matrix[9] * z + matrix[13],
        matrix[2] * x + matrix[6] * y + matrix[10] * z + matrix[14],
    ]
}

/// 評価結果を、同じ texture / blend / マスクごとの連続した三角形リストにまとめる。
struct Batcher<'a> {
    scene: &'a SceneDocument,
    texture_ids: &'a [Option<SkinTextureId>],
    root: Mat,
    skin_width: f32,
    skin_height: f32,
    top_left: bool,
    /// 有効な `clipRectTrack`（入れ子の外側から順）。
    masks: Vec<Mask>,
    /// 評価した全頂点（1 つのバッファを、描画の単位（run）ごとの範囲で共有する）。
    pending: Vec<MeshVertex>,
    pending_key: Option<MeshKey>,
    /// 現在の run の先頭（`pending` の位置）。
    run_start: usize,
    runs: Vec<Run>,
    /// 軸に平行なマスクで開いている scissor（左・下・右・上、skin の pixel）。
    clip: Option<[f32; 4]>,
    scratch: Vec<ClipVertex>,
    polygon: Vec<ClipVertex>,
    cut: Vec<ClipVertex>,
    /// 前のフレームの頂点バッファ（plan が解放されたら使い回す）。
    pool: Vec<Arc<MeshVertices>>,
}

/// 同じ run にまとめられる描画状態。
type MeshKey = (SkinTextureId, ImageSampling, TextureWrap, MeshBlend);

/// 描画の順序どおりに並べた、三角形の run と scissor の出し入れ。
#[derive(Clone)]
enum Run {
    Mesh { key: MeshKey, range: std::ops::Range<usize> },
    PushClip(Rect),
    PopClip,
}

/// 評価で使う作業用の領域。スレッドごとに持ち、フレームをまたいで容量を使い回す。
#[derive(Default)]
struct SceneScratch {
    runs: Vec<Run>,
    texture_ids: Vec<Option<SkinTextureId>>,
    masks: Vec<Mask>,
    pending: Vec<MeshVertex>,
    scratch: Vec<ClipVertex>,
    polygon: Vec<ClipVertex>,
    cut: Vec<ClipVertex>,
    pool: Vec<Arc<MeshVertices>>,
    /// 走査中に有効な `clipRectTrack` の積み重ね。
    mask_stack: Vec<Mask>,
    list: LeafList,
}

/// 頂点バッファのプールの上限。1 フレームに出す Scene の item 数と、plan が保持する世代数の積を見込む。
const MAX_POOLED_BUFFERS: usize = 512;
/// これ以上の頂点は、バッファの中身を入れ替えて渡し、複製を避ける。小さいものは複製し、
/// 大きな容量がプール全体へ広がらないようにする。
const MIN_SWAPPED_VERTICES: usize = 1024;

/// `vertices` を、解放済みのバッファがあればそこへ、なければ新しいバッファへ入れる。
/// 大きいときは中身を入れ替えるので、呼び出し後の `vertices` は不定。使う前に空にする。
fn pooled_vertices(
    pool: &mut Vec<Arc<MeshVertices>>,
    vertices: &mut Vec<MeshVertex>,
) -> Arc<MeshVertices> {
    for entry in pool.iter_mut() {
        if let Some(buffer) = Arc::get_mut(entry) {
            if vertices.len() >= MIN_SWAPPED_VERTICES {
                std::mem::swap(&mut buffer.0, vertices);
            } else {
                buffer.0.clear();
                buffer.0.extend_from_slice(vertices);
            }
            return Arc::clone(entry);
        }
    }
    let buffer = Arc::new(MeshVertices(vertices.clone()));
    if pool.len() < MAX_POOLED_BUFFERS {
        pool.push(Arc::clone(&buffer));
    }
    buffer
}

impl Batcher<'_> {
    /// いまの run を閉じる。
    fn flush(&mut self) {
        let Some(key) = self.pending_key.take() else {
            return;
        };
        let end = self.pending.len();
        if end > self.run_start {
            self.runs.push(Run::Mesh { key, range: self.run_start..end });
        }
        self.run_start = end;
    }

    fn set_clip(&mut self, clip: Option<[f32; 4]>) {
        if self.clip == clip {
            return;
        }
        self.flush();
        if self.clip.is_some() {
            self.runs.push(Run::PopClip);
        }
        if let Some([left, bottom, right, top]) = clip {
            self.runs.push(Run::PushClip(Rect {
                x: left / self.skin_width,
                y: 1.0 - top / self.skin_height,
                width: (right - left) / self.skin_width,
                height: (top - bottom) / self.skin_height,
            }));
        }
        self.clip = clip;
    }

    fn finish(mut self) -> Vec<SkinRenderItem> {
        self.set_clip(None);
        self.flush();
        let mut items = Vec::new();
        if !self.runs.is_empty() {
            // 全 run が 1 つのバッファを共有する。確保は item の配列の 1 回だけ。
            let vertices = pooled_vertices(&mut self.pool, &mut self.pending);
            items.reserve_exact(self.runs.len());
            items.extend(self.runs.drain(..).map(|run| match run {
                Run::Mesh { key: (texture, sampling, wrap, blend), range } => {
                    SkinRenderItem::Mesh {
                        texture,
                        sampling,
                        wrap,
                        blend,
                        vertices: Arc::clone(&vertices),
                        range,
                    }
                }
                Run::PushClip(rect) => SkinRenderItem::PushClip { rect },
                Run::PopClip => SkinRenderItem::PopClip,
            }));
        }
        let scratch = SceneScratch {
            runs: std::mem::take(&mut self.runs),
            texture_ids: Vec::new(),
            masks: std::mem::take(&mut self.masks),
            pending: std::mem::take(&mut self.pending),
            scratch: std::mem::take(&mut self.scratch),
            polygon: std::mem::take(&mut self.polygon),
            cut: std::mem::take(&mut self.cut),
            pool: std::mem::take(&mut self.pool),
            mask_stack: Vec::new(),
            list: LeafList::default(),
        };
        SCRATCH.with_borrow_mut(|slot| *slot = scratch);
        items
    }

    /// 投影したマスクの矩形（skin の pixel 上の 4 隅）。カメラの後ろなら `None`。
    fn mask_quad(&self, mask: &Mask) -> Option<[(f32, f32); 4]> {
        let [x, y, width, height] = mask.rect;
        let mut quad = [(0.0, 0.0); 4];
        for (i, corner) in quad.iter_mut().enumerate() {
            let cx = x + if i == 1 || i == 2 { width } else { 0.0 };
            let cy = y + if i >= 2 { height } else { 0.0 };
            let world = transform_point(&mask.world, cx, cy, 0.0);
            let (px, py, _) = project(world, mask.focal, mask.camera)?;
            *corner = self.to_screen(px, py);
        }
        Some(quad)
    }

    fn to_screen(&self, x: f32, y: f32) -> (f32, f32) {
        let root = &self.root;
        (root[0] * x + root[4] * y + root[12], root[1] * x + root[5] * y + root[13])
    }

    /// `masks` を有効にして leaf を 1 個描く。
    fn draw(&mut self, instance: &SceneInstance, level: &Level, masks: &[Mask]) {
        self.masks.clear();
        self.masks.extend_from_slice(masks);
        self.leaf(instance, level);
    }

    fn leaf(&mut self, instance: &SceneInstance, level: &Level) {
        let mode = match instance.blend {
            SceneBlend::Normal => MeshBlendMode::Normal,
            SceneBlend::Add => MeshBlendMode::Add,
            SceneBlend::Subtract => MeshBlendMode::Subtract,
            SceneBlend::Multiply => MeshBlendMode::Multiply,
            SceneBlend::Screen => MeshBlendMode::Screen,
            SceneBlend::Erase => MeshBlendMode::Erase,
            SceneBlend::Invert => MeshBlendMode::Invert,
        };
        let Some(texture) = self.texture_ids.get(instance.ref_index).copied().flatten() else {
            return;
        };
        let Some(texture_def) = self.scene.textures.get(instance.ref_index) else {
            return;
        };
        let blend = MeshBlend { mode, premultiplied: texture_def.premultiplied_alpha };
        let sampling = if texture_def.filter == SceneFilter::Linear {
            ImageSampling::Linear
        } else {
            ImageSampling::Nearest
        };
        let uv_rect = [
            instance.uv_rect.first().copied().unwrap_or(0.0),
            instance.uv_rect.get(1).copied().unwrap_or(0.0),
            instance.uv_rect.get(2).copied().unwrap_or(1.0),
            instance.uv_rect.get(3).copied().unwrap_or(1.0),
        ];
        let (u0, v0) = (uv_rect[0], uv_rect[1]);
        let (du, dv) = (uv_rect[2] - u0, uv_rect[3] - v0);
        let (positions, uvs, indices): (&[f32], &[f32], Indices) =
            match instance.mesh_index.and_then(|index| self.scene.meshes.get(index)) {
                Some(mesh) => (&mesh.positions, &mesh.uv, Indices::Mesh(&mesh.indices)),
                None => (
                    &UNIT_POSITIONS,
                    if self.top_left { &TOP_LEFT_UNIT_UV } else { &BOTTOM_LEFT_UNIT_UV },
                    Indices::Unit,
                ),
            };
        if level.focal && level.camera[3] <= 0.0 {
            return;
        }
        // 頂点を投影する。1 つでもカメラの後ろにあれば、この図形は描かない。
        self.scratch.clear();
        for position in 0..indices.len() {
            let vertex = indices.get(position);
            let (Some(p), Some(uv)) =
                (positions.get(vertex * 3..vertex * 3 + 3), uvs.get(vertex * 2..vertex * 2 + 2))
            else {
                continue;
            };
            let world = transform_point(&level.world, p[0], p[1], p[2]);
            let Some((x, y, w)) = project(world, level.focal, level.camera) else {
                return;
            };
            let (x, y) = self.to_screen(x, y);
            self.scratch.push(ClipVertex { x, y, w, u: u0 + uv[0] * du, v: v0 + uv[1] * dv });
        }
        // マスク: 軸に平行なら scissor、そうでなければ三角形をマスクの四角形で切り取る。
        let mut clip = None;
        let mut quads = [[(0.0, 0.0); 4]; MAX_MASKS];
        let mask_count = level.masks.min(MAX_MASKS);
        if mask_count > 0 {
            let mut aligned = true;
            for (index, mask) in self.masks[..mask_count].iter().enumerate() {
                let Some(quad) = self.mask_quad(mask) else {
                    return;
                };
                aligned &= is_axis_aligned(&quad);
                quads[index] = quad;
            }
            if aligned {
                let mut rect = [f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY];
                for quad in &quads[..mask_count] {
                    rect[0] = rect[0].max(quad[0].0.min(quad[2].0));
                    rect[1] = rect[1].max(quad[0].1.min(quad[2].1));
                    rect[2] = rect[2].min(quad[0].0.max(quad[2].0));
                    rect[3] = rect[3].min(quad[0].1.max(quad[2].1));
                }
                if !(rect[2] > rect[0] && rect[3] > rect[1]) {
                    return;
                }
                clip = Some(rect);
            }
        }
        self.set_clip(clip);
        // `repeat` is only selected on an axis whose UVs leave 0..1. Inside that range a
        // part of an image (`uvRect`) never samples the opposite edge of the file, and the
        // scene keeps sharing draw calls with clamped textures.
        let leaves_unit = |uv: fn(&ClipVertex) -> f32| {
            self.scratch
                .iter()
                .any(|vertex| !(-UV_EPSILON..=1.0 + UV_EPSILON).contains(&uv(vertex)))
        };
        let wrap = TextureWrap {
            repeat_x: texture_def.wrap_x == SceneWrap::Repeat && leaves_unit(|vertex| vertex.u),
            repeat_y: texture_def.wrap_y == SceneWrap::Repeat && leaves_unit(|vertex| vertex.v),
        };
        let key = (texture, sampling, wrap, blend);
        if self.pending_key != Some(key) {
            self.flush();
            self.pending_key = Some(key);
        }
        let clip_by_quads = mask_count > 0 && clip.is_none();
        let scratch = std::mem::take(&mut self.scratch);
        for triangle in scratch.as_chunks::<3>().0 {
            if clip_by_quads {
                self.polygon.clear();
                self.polygon.extend_from_slice(triangle);
                for quad in &quads[..mask_count] {
                    clip_polygon(&mut self.polygon, &mut self.cut, quad);
                    if self.polygon.is_empty() {
                        break;
                    }
                }
                for k in 1..self.polygon.len().saturating_sub(1) {
                    for vertex in [self.polygon[0], self.polygon[k], self.polygon[k + 1]] {
                        self.push_vertex(vertex, level);
                    }
                }
            } else {
                for vertex in triangle {
                    self.push_vertex(*vertex, level);
                }
            }
        }
        self.scratch = scratch;
    }

    fn push_vertex(&mut self, vertex: ClipVertex, level: &Level) {
        self.pending.push(MeshVertex {
            // skin の pixel（bottom-left origin）を、正規化した canvas（top-origin）へ。
            position: [
                vertex.x / self.skin_width,
                1.0 - vertex.y / self.skin_height,
                0.0,
                vertex.w,
            ],
            uv: [vertex.u, vertex.v],
            mul: level.mul,
            add: level.add,
            hsl: level.hsl,
        });
    }
}

fn is_axis_aligned(quad: &[(f32, f32); 4]) -> bool {
    let close = |a: f32, b: f32| (a - b).abs() <= AXIS_EPSILON;
    close(quad[0].0, quad[3].0)
        && close(quad[1].0, quad[2].0)
        && close(quad[0].1, quad[1].1)
        && close(quad[3].1, quad[2].1)
}

/// 凸四角形 `quad` の内側だけを残す（Sutherland–Hodgman）。辺で切るときは、画面上の位置を線形に、
/// UV と W は `1/w` と `uv/w` を線形に補間して、遠近補間と同じ結果になるようにする。
fn clip_polygon(polygon: &mut Vec<ClipVertex>, cut: &mut Vec<ClipVertex>, quad: &[(f32, f32); 4]) {
    let area: f32 = (0..4)
        .map(|i| {
            let (a, b) = (quad[i], quad[(i + 1) % 4]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum();
    if area.abs() < 1e-6 {
        polygon.clear();
        return;
    }
    let orientation = area.signum();
    for edge in 0..4 {
        let (a, b) = (quad[edge], quad[(edge + 1) % 4]);
        let distance = |vertex: &ClipVertex| {
            orientation * ((b.0 - a.0) * (vertex.y - a.1) - (b.1 - a.1) * (vertex.x - a.0))
        };
        cut.clear();
        for i in 0..polygon.len() {
            let (current, next) = (polygon[i], polygon[(i + 1) % polygon.len()]);
            let (dc, dn) = (distance(&current), distance(&next));
            if dc >= 0.0 {
                cut.push(current);
            }
            if (dc >= 0.0) != (dn >= 0.0) {
                let t = dc / (dc - dn);
                let (iw0, iw1) = (1.0 / current.w, 1.0 / next.w);
                let iw = iw0 + (iw1 - iw0) * t;
                let uw = current.u * iw0 + (next.u * iw1 - current.u * iw0) * t;
                let vw = current.v * iw0 + (next.v * iw1 - current.v * iw0) * t;
                cut.push(ClipVertex {
                    x: current.x + (next.x - current.x) * t,
                    y: current.y + (next.y - current.y) * t,
                    w: 1.0 / iw,
                    u: uw / iw,
                    v: vw / iw,
                });
            }
        }
        std::mem::swap(polygon, cut);
        if polygon.is_empty() {
            return;
        }
    }
}

enum Indices<'a> {
    Unit,
    Mesh(&'a [i64]),
}

impl Indices<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Unit => UNIT_INDICES.len(),
            Self::Mesh(indices) => indices.len() / 3 * 3,
        }
    }

    fn get(&self, position: usize) -> usize {
        match self {
            Self::Unit => UNIT_INDICES[position],
            Self::Mesh(indices) => indices[position] as usize,
        }
    }
}

thread_local! {
    /// scene texture の source id を、毎フレーム確保せずに作るための作業用文字列。
    static SOURCE_KEY: RefCell<String> = const { RefCell::new(String::new()) };
    static SCRATCH: RefCell<SceneScratch> = RefCell::new(SceneScratch::default());
}

const MAX_MASKS: usize = 8;
/// Rounding slack before a UV counts as outside `0..1`.
const UV_EPSILON: f32 = 1.0e-5;

/// Scene を `tick` で評価して描画 item を作る。
///
/// `sources` は scene の texture（`scene_texture_source_id`）を引くための、読み込み済みの source。
pub(in crate::skin) fn scene_render_items(
    loaded: &LoadedScene,
    tick: i64,
    frame: &SceneObjectFrame,
    skin_size: (f32, f32),
    sources: &HashMap<String, SkinDocumentTexture>,
) -> Vec<SkinRenderItem> {
    let scene = &*loaded.document;
    // 作業用の領域を取り出す（評価中に同じスレッドから再入しても、空の領域で動く）。
    let mut taken = SCRATCH.with_borrow_mut(std::mem::take);
    let mut texture_ids = std::mem::take(&mut taken.texture_ids);
    texture_ids.clear();
    texture_ids.extend(loaded.texture_requests.iter().map(|request| {
        SOURCE_KEY.with_borrow_mut(|key| {
            key.clear();
            let _ = write!(key, "{SCENE_TEXTURE_SOURCE_PREFIX}{request}");
            sources.get(key.as_str()).map(|source| source.texture)
        })
    }));
    let root_level = Level {
        world: IDENTITY,
        mul: frame.color,
        add: [0.0; 4],
        hsl: [0.0; 3],
        focal: false,
        camera: DEFAULT_CAMERA,
        masks: 0,
    };
    let inputs = SceneInputs {
        document: &loaded.document,
        root: root_transform(scene, frame),
        skin_size: (skin_size.0.max(1.0), skin_size.1.max(1.0)),
        texture_ids: &texture_ids,
    };
    let mut mask_stack = std::mem::take(&mut taken.mask_stack);
    mask_stack.clear();
    // 再利用の対象は、先に全体を標本化し、頂点を作る入力が前回と同じなら作り直さない。
    // 大きな Scene は比較と複製の分だけ遅くなるので、走査しながら直接頂点を作る。
    let instances: usize = scene.clips.iter().map(|clip| clip.instances.len()).sum();
    let compare = instances <= cache::MAX_CACHED_INSTANCES && cache::should_compare(&inputs);
    let mut unchanged = false;
    let mut list = std::mem::take(&mut taken.list);
    list.clear();
    if compare {
        walk_clip(
            scene,
            scene.root_clip_index,
            tick,
            &root_level,
            &mut mask_stack,
            &mut |clip, instance, _, level, masks| list.push(clip, instance, level, masks),
        );
        match cache::lookup(&inputs, &list) {
            cache::Lookup::Reuse(items) => {
                taken.texture_ids = texture_ids;
                taken.mask_stack = mask_stack;
                taken.list = list;
                SCRATCH.with_borrow_mut(|slot| *slot = taken);
                return items;
            }
            cache::Lookup::Unchanged => unchanged = true,
            cache::Lookup::Changed => {}
        }
    }
    taken.masks.clear();
    taken.pending.clear();
    taken.runs.clear();
    let mut batcher = Batcher {
        scene,
        texture_ids: &texture_ids,
        root: inputs.root,
        skin_width: inputs.skin_size.0,
        skin_height: inputs.skin_size.1,
        top_left: scene.canvas.origin == SceneOrigin::TopLeft,
        masks: taken.masks,
        pending: taken.pending,
        pending_key: None,
        run_start: 0,
        runs: taken.runs,
        clip: None,
        scratch: taken.scratch,
        polygon: taken.polygon,
        cut: taken.cut,
        pool: taken.pool,
    };
    if compare {
        for leaf in &list.leaves {
            let Some(instance) = scene
                .clips
                .get(leaf.clip as usize)
                .and_then(|clip| clip.instances.get(leaf.instance as usize))
            else {
                continue;
            };
            batcher.draw(instance, &leaf.level, list.masks_of(leaf));
        }
    } else {
        walk_clip(
            scene,
            scene.root_clip_index,
            tick,
            &root_level,
            &mut mask_stack,
            &mut |_, _, instance, level, masks| batcher.draw(instance, level, masks),
        );
    }
    let vertices = batcher.pending.len();
    let items = batcher.finish();
    if compare {
        cache::store(&inputs, &mut list, unchanged, &items, vertices);
    }
    SCRATCH.with_borrow_mut(|slot| {
        slot.texture_ids = texture_ids;
        slot.mask_stack = mask_stack;
        slot.list = list;
    });
    items
}

/// `clip_index` の `tick` で見える leaf を、描画の順に `sink` へ渡す。
/// `masks` は有効な `clipRectTrack` の積み重ね（外側から順）。
fn walk_clip(
    scene: &SceneDocument,
    clip_index: usize,
    tick: i64,
    parent: &Level,
    masks: &mut Vec<Mask>,
    sink: &mut impl FnMut(usize, usize, &SceneInstance, &Level, &[Mask]),
) {
    let Some(clip) = scene.clips.get(clip_index) else {
        return;
    };
    for (instance_index, instance) in clip.instances.iter().enumerate() {
        let end = instance.end.unwrap_or(clip.duration);
        if tick < instance.start || tick >= end {
            continue;
        }
        let local = sample_transform(instance.transform_track.as_ref(), tick);
        let (local_mul, local_add, local_hsl) = sample_color(instance.color_track.as_ref(), tick);
        let mut level = Level {
            world: multiply(&parent.world, &local),
            mul: [0.0; 4],
            add: [0.0; 4],
            hsl: [0.0; 3],
            focal: parent.focal,
            camera: parent.camera,
            masks: parent.masks,
        };
        for i in 0..4 {
            level.mul[i] = local_mul[i] * parent.mul[i];
            level.add[i] = local_add[i] * parent.mul[i] + parent.add[i];
        }
        level.hsl = std::array::from_fn(|i| parent.hsl[i] + local_hsl[i]);
        if level.mul[3] <= 0.0 && level.add[3] <= 0.0 {
            continue;
        }
        if let Some(camera) = &instance.camera_track
            && !camera.keys.is_empty()
        {
            level.focal = camera.projection == SceneProjection::Focal;
            level.camera = sample_camera(camera, tick);
        }
        let mask_depth = masks.len();
        if let Some(track) = &instance.clip_rect_track
            && !track.keys.is_empty()
        {
            // 深さの上限（8）は検証で保証している。
            masks.push(Mask {
                world: level.world,
                rect: sample_rect(track, tick),
                focal: level.focal,
                camera: level.camera,
            });
            level.masks += 1;
        }
        if instance.kind == SceneInstanceKind::Clip {
            if let Some(child) = scene.clips.get(instance.ref_index) {
                let tick =
                    child_tick(scene, instance, tick, child.duration, child.frames_per_second);
                walk_clip(scene, instance.ref_index, tick, &level, masks, sink);
            }
        } else {
            let active = &masks[..level.masks.min(masks.len())];
            sink(clip_index, instance_index, instance, &level, active);
        }
        masks.truncate(mask_depth);
    }
}

/// カメラ track を `tick` で標本化する（中心 xyz と焦点距離）。
fn sample_camera(track: &SceneCameraTrack, tick: i64) -> [f32; 4] {
    let at = |key: &SceneCameraKey| {
        let center = array(&key.center, [0.0, 0.0, -1.0]);
        [center[0], center[1], center[2], key.focal_length.unwrap_or(1.0)]
    };
    let Some(index) = find_key(&track.keys, tick, |key| key.t) else {
        return DEFAULT_CAMERA;
    };
    let key = &track.keys[index];
    if index + 1 >= track.keys.len() || track.interpolation == SceneInterpolation::Step {
        return at(key);
    }
    let next = &track.keys[index + 1];
    lerp_into(at(key), at(next), key_rate(key.t, next.t, tick))
}

/// `clipRectTrack` を `tick` で標本化する（局所座標の `[x, y, width, height]`）。
fn sample_rect(track: &SceneRectTrack, tick: i64) -> [f32; 4] {
    let at = |key: &SceneRectKey| array(&key.rect, [0.0; 4]);
    let Some(index) = find_key(&track.keys, tick, |key| key.t) else {
        return [0.0; 4];
    };
    let key = &track.keys[index];
    if index + 1 >= track.keys.len() || track.interpolation == SceneInterpolation::Step {
        return at(key);
    }
    let next = &track.keys[index + 1];
    lerp_into(at(key), at(next), key_rate(key.t, next.t, tick))
}

fn child_tick(
    scene: &SceneDocument,
    instance: &SceneInstance,
    parent_tick: i64,
    child_duration: i64,
    child_fps: f32,
) -> i64 {
    if let Some(index) = find_key(&instance.frame_track, parent_tick, |key| key.t) {
        let key = &instance.frame_track[index];
        let end = key.end.unwrap_or(i64::MAX);
        if parent_tick >= key.t && parent_tick < end {
            return floor_to_i64(
                key.frame as f64 * scene.timebase.ticks_per_second as f64 / f64::from(child_fps),
            );
        }
    }
    let elapsed =
        (parent_tick - instance.start + instance.start_offset) as f64 * instance.playback_rate;
    let result = floor_to_i64(elapsed);
    if instance.loop_mode == SceneLoop::Repeat && child_duration > 0 {
        result.rem_euclid(child_duration)
    } else {
        result.clamp(0, child_duration.max(0))
    }
}

/// `time(key) <= tick` を満たす最後の key の位置。最初の key より前なら 0。key が無ければ `None`。
fn find_key<K>(keys: &[K], tick: i64, time: impl Fn(&K) -> i64) -> Option<usize> {
    if keys.is_empty() {
        return None;
    }
    Some(keys.partition_point(|key| time(key) <= tick).saturating_sub(1))
}

fn key_rate(from: i64, to: i64, tick: i64) -> f32 {
    let span = to - from;
    if span <= 0 {
        return 0.0;
    }
    ((tick - from) as f32 / span as f32).clamp(0.0, 1.0)
}

fn array<const N: usize>(value: &Option<Vec<f32>>, default: [f32; N]) -> [f32; N] {
    match value {
        Some(value) if value.len() == N => std::array::from_fn(|i| value[i]),
        _ => default,
    }
}

fn lerp_into<const N: usize>(from: [f32; N], to: [f32; N], rate: f32) -> [f32; N] {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * rate)
}

fn sample_transform(track: Option<&SceneTransformTrack>, tick: i64) -> Mat {
    let Some(track) = track else {
        return IDENTITY;
    };
    let Some(index) = find_key(&track.keys, tick, |key| key.t) else {
        return IDENTITY;
    };
    let trs = track.kind == SceneTransformKind::Trs;
    let last = index + 1 >= track.keys.len();
    let key = &track.keys[index];
    if last || track.interpolation == SceneInterpolation::Step {
        return key_matrix(track.kind, key);
    }
    let next = &track.keys[index + 1];
    let rate = key_rate(key.t, next.t, tick);
    if !trs {
        return lerp_into(key_matrix(track.kind, key), key_matrix(track.kind, next), rate);
    }
    let a = trs_parts(key);
    let b = trs_parts(next);
    matrix_from_trs(
        lerp_into(a.0, b.0, rate),
        slerp(a.1, b.1, rate),
        lerp_into(a.2, b.2, rate),
        lerp_into(a.3, b.3, rate),
    )
}

fn trs_parts(key: &SceneTransformKey) -> ([f32; 3], [f32; 4], [f32; 3], [f32; 3]) {
    (
        array(&key.translation, [0.0; 3]),
        array(&key.rotation, [0.0, 0.0, 0.0, 1.0]),
        array(&key.scale, [1.0; 3]),
        array(&key.pivot, [0.0; 3]),
    )
}

fn key_matrix(kind: SceneTransformKind, key: &SceneTransformKey) -> Mat {
    let pivot = array(&key.pivot, [0.0; 3]);
    let mut matrix = IDENTITY;
    match kind {
        SceneTransformKind::Trs => {
            let (translation, rotation, scale, pivot) = trs_parts(key);
            return matrix_from_trs(translation, rotation, scale, pivot);
        }
        SceneTransformKind::Affine2 => {
            let v = array(&key.value, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
            matrix[0] = v[0];
            matrix[1] = v[1];
            matrix[4] = v[2];
            matrix[5] = v[3];
            matrix[12] = v[4];
            matrix[13] = v[5];
        }
        SceneTransformKind::Affine3 => {
            let v = array(&key.value, [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
            matrix[0] = v[0];
            matrix[4] = v[1];
            matrix[8] = v[2];
            matrix[12] = v[3];
            matrix[1] = v[4];
            matrix[5] = v[5];
            matrix[9] = v[6];
            matrix[13] = v[7];
            matrix[2] = v[8];
            matrix[6] = v[9];
            matrix[10] = v[10];
            matrix[14] = v[11];
        }
    }
    if pivot == [0.0; 3] {
        return matrix;
    }
    let mut left = IDENTITY;
    left[12..15].copy_from_slice(&pivot);
    let mut right = IDENTITY;
    right[12] = -pivot[0];
    right[13] = -pivot[1];
    right[14] = -pivot[2];
    multiply(&multiply(&left, &matrix), &right)
}

/// `Translate(pivot) * (T * R * S) * Translate(-pivot)` を 1 つの行列にしたもの。
fn matrix_from_trs(
    translation: [f32; 3],
    quaternion: [f32; 4],
    scale: [f32; 3],
    pivot: [f32; 3],
) -> Mat {
    let [x, y, z, w] = quaternion;
    let (xx, xy, xz, xw) = (x * x, x * y, x * z, x * w);
    let (yy, yz, yw) = (y * y, y * z, y * w);
    let (zz, zw) = (z * z, z * w);
    let mut m = IDENTITY;
    m[0] = (1.0 - 2.0 * (yy + zz)) * scale[0];
    m[1] = 2.0 * (xy + zw) * scale[0];
    m[2] = 2.0 * (xz - yw) * scale[0];
    m[3] = 0.0;
    m[4] = 2.0 * (xy - zw) * scale[1];
    m[5] = (1.0 - 2.0 * (xx + zz)) * scale[1];
    m[6] = 2.0 * (yz + xw) * scale[1];
    m[7] = 0.0;
    m[8] = 2.0 * (xz + yw) * scale[2];
    m[9] = 2.0 * (yz - xw) * scale[2];
    m[10] = (1.0 - 2.0 * (xx + yy)) * scale[2];
    m[11] = 0.0;
    m[12] = translation[0] + pivot[0] - (m[0] * pivot[0] + m[4] * pivot[1] + m[8] * pivot[2]);
    m[13] = translation[1] + pivot[1] - (m[1] * pivot[0] + m[5] * pivot[1] + m[9] * pivot[2]);
    m[14] = translation[2] + pivot[2] - (m[2] * pivot[0] + m[6] * pivot[1] + m[10] * pivot[2]);
    m[15] = 1.0;
    m
}

/// 最短経路の slerp。ほぼ同じ向きでは線形補間して正規化する。
fn slerp(from: [f32; 4], to: [f32; 4], rate: f32) -> [f32; 4] {
    let dot: f32 = from.iter().zip(&to).map(|(a, b)| a * b).sum();
    let sign = if dot < 0.0 { -1.0 } else { 1.0 };
    let dot = dot.abs();
    if dot > 0.9995 {
        let mut result: [f32; 4] =
            std::array::from_fn(|i| from[i] + (to[i] * sign - from[i]) * rate);
        let length = result.iter().map(|v| v * v).sum::<f32>().sqrt();
        if length < 0.000_001 {
            return [0.0, 0.0, 0.0, 1.0];
        }
        result.iter_mut().for_each(|v| *v /= length);
        return result;
    }
    let theta = dot.min(1.0).acos();
    let denominator = theta.sin();
    let a = ((1.0 - rate) * theta).sin() / denominator;
    let b = (rate * theta).sin() / denominator * sign;
    std::array::from_fn(|i| from[i] * a + to[i] * b)
}

fn sample_color(track: Option<&SceneColorTrack>, tick: i64) -> ([f32; 4], [f32; 4], [f32; 3]) {
    const DEFAULT: ([f32; 4], [f32; 4], [f32; 3]) = ([1.0; 4], [0.0; 4], [0.0; 3]);
    let Some(track) = track else {
        return DEFAULT;
    };
    let Some(index) = find_key(&track.keys, tick, |key| key.t) else {
        return DEFAULT;
    };
    let key = &track.keys[index];
    let at = |key: &SceneColorKey| {
        (array(&key.mul, [1.0; 4]), array(&key.add, [0.0; 4]), array(&key.hsl, [0.0; 3]))
    };
    let last = index + 1 >= track.keys.len();
    if last || track.interpolation == SceneInterpolation::Step {
        return at(key);
    }
    let next = &track.keys[index + 1];
    let rate = key_rate(key.t, next.t, tick);
    let (a, b) = (at(key), at(next));
    (lerp_into(a.0, b.0, rate), lerp_into(a.1, b.1, rate), lerp_into(a.2, b.2, rate))
}

/// canvas を destination の矩形へ写す。origin が `top-left` のときは Y 軸を 1 回だけ反転する。
/// 回転は destination の矩形の中心まわり（bottom-left origin の skin 座標で反時計回りが正）。
fn root_transform(scene: &SceneDocument, frame: &SceneObjectFrame) -> Mat {
    let scale_x = frame.width / scene.canvas.width;
    let scale_y = frame.height / scene.canvas.height;
    let top_left = scene.canvas.origin == SceneOrigin::TopLeft;
    let mut root = IDENTITY;
    root[0] = scale_x;
    root[5] = if top_left { -scale_y } else { scale_y };
    root[12] = frame.x;
    root[13] = if top_left { frame.y + frame.height } else { frame.y };
    if frame.angle_deg == 0.0 {
        return root;
    }
    let radians = frame.angle_deg.to_radians();
    let (sine, cosine) = radians.sin_cos();
    let center_x = frame.x + frame.width * 0.5;
    let center_y = frame.y + frame.height * 0.5;
    let mut rotation = IDENTITY;
    rotation[0] = cosine;
    rotation[4] = -sine;
    rotation[1] = sine;
    rotation[5] = cosine;
    rotation[12] = center_x - cosine * center_x + sine * center_y;
    rotation[13] = center_y - sine * center_x - cosine * center_y;
    multiply(&rotation, &root)
}

fn multiply(left: &Mat, right: &Mat) -> Mat {
    let mut result = [0.0; 16];
    for column in 0..4 {
        let r = &right[column * 4..column * 4 + 4];
        for row in 0..4 {
            result[column * 4 + row] = left[row] * r[0]
                + left[4 + row] * r[1]
                + left[8 + row] * r[2]
                + left[12 + row] * r[3];
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn scene(value: Value) -> LoadedScene {
        let document: SceneDocument = serde_json::from_value(value).unwrap();
        bmz_skin::validate_scene(document, |path| Ok((path.into(), path.to_string()))).unwrap()
    }

    fn base(instances: Value) -> Value {
        json!({
            "formatVersion": 1,
            "canvas": {"width": 100, "height": 50, "origin": "top-left"},
            "timebase": {"ticksPerSecond": 1000},
            "duration": 1000,
            "textures": [{"id": "t", "path": "t.png"}, {"id": "p", "path": "p.png", "premultipliedAlpha": true}],
            "meshes": [{"id": "quad", "positions": [0,0,0, 10,0,0, 10,10,0, 0,10,0],
                        "uv": [0,0, 1,0, 1,1, 0,1], "indices": [0,1,2, 0,2,3]}],
            "clips": [{"id": "root", "instances": instances}, {"id": "child", "duration": 500, "framesPerSecond": 100,
                      "instances": [{"id": "c1", "ref": "t", "transformTrack": {"keys": [
                          {"t": 0, "value": [1,0,0,1,0,0]}, {"t": 500, "value": [1,0,0,1,100,0]}]}}]}],
            "rootClip": "root"
        })
    }

    fn sources() -> HashMap<String, SkinDocumentTexture> {
        ["t", "p"]
            .iter()
            .enumerate()
            .map(|(index, _)| {
                let id = format!("{SCENE_TEXTURE_SOURCE_PREFIX}{}", ["t.png", "p.png"][index]);
                (
                    id.clone(),
                    SkinDocumentTexture {
                        source_id: id,
                        texture: SkinTextureId(100 + index as u32),
                        source_size: SkinImageSize { width: 64.0, height: 64.0 },
                    },
                )
            })
            .collect()
    }

    fn frame() -> SceneObjectFrame {
        // canvas 100x50 を skin の (10, 20) から 200x100 へ（2 倍）。
        SceneObjectFrame {
            x: 10.0,
            y: 20.0,
            width: 200.0,
            height: 100.0,
            angle_deg: 0.0,
            color: [1.0; 4],
        }
    }

    fn vertices(items: &[SkinRenderItem]) -> Vec<MeshVertex> {
        items
            .iter()
            .flat_map(|item| match item {
                SkinRenderItem::Mesh { vertices, range, .. } => vertices.run(range).to_vec(),
                other => panic!("unexpected item {other:?}"),
            })
            .collect()
    }

    fn eval(value: Value, tick: i64) -> Vec<SkinRenderItem> {
        scene_render_items(&scene(value), tick, &frame(), (1000.0, 500.0), &sources())
    }

    #[test]
    fn cycle_ms_follows_cycle_duration_and_playback_rate() {
        let mut loaded = scene(base(json!([{"id": "i", "ref": "t"}])));
        assert_eq!(loaded.cycle_ms(), 1000);
        loaded.definition.cycle = 600;
        assert_eq!(loaded.cycle_ms(), 600);
        loaded.definition.playback_rate = 2.0;
        assert_eq!(loaded.cycle_ms(), 300);
        loaded.definition.playback_rate = 0.0;
        assert_eq!(loaded.cycle_ms(), 0);
    }

    #[test]
    fn clock_follows_the_spec_formula() {
        let loaded = scene(base(json!([{"id": "a", "ref": "t"}])));
        let document = &*loaded.document;
        let params = |cycle_ms, playback_rate, looping| SceneClockParams {
            cycle_ms,
            playback_rate,
            looping,
        };
        // 1 s で 1000 tick。
        assert_eq!(scene_tick(document, 250_000, params(0, 1.0, true)), 250);
        // loop は cycle（0 なら duration = 1000 tick）で割った余り。
        assert_eq!(scene_tick(document, 1_250_000, params(0, 1.0, true)), 250);
        assert_eq!(scene_tick(document, 1_250_000, params(500, 1.0, true)), 250);
        // loop=false は 0..=cycle に収める。
        assert_eq!(scene_tick(document, 1_250_000, params(0, 1.0, false)), 1000);
        assert_eq!(scene_tick(document, -50_000, params(0, 1.0, false)), 0);
        assert_eq!(scene_tick(document, -50_000, params(0, 1.0, true)), 950);
        // playbackRate は経過時間に掛ける。
        assert_eq!(scene_tick(document, 100_000, params(0, 2.5, true)), 250);
    }

    #[test]
    fn root_maps_canvas_to_the_destination_and_flips_y_once() {
        // top-left origin: canvas の (0,0)=左上 が destination の左上（y = 20 + 100）へ。
        let items = eval(base(json!([{"id": "a", "ref": "t"}])), 0);
        let v = vertices(&items);
        assert_eq!(v.len(), 6);
        // 単位 quad (0..1) は canvas 上で 1x1 pixel。root で x2 / y2 倍。
        let px =
            |vertex: &MeshVertex| (vertex.position[0] * 1000.0, (1.0 - vertex.position[1]) * 500.0);
        let first = px(&v[0]);
        assert!((first.0 - 10.0).abs() < 1e-3 && (first.1 - 120.0).abs() < 1e-3, "{first:?}");
        let third = px(&v[2]);
        assert!((third.0 - 12.0).abs() < 1e-3 && (third.1 - 118.0).abs() < 1e-3, "{third:?}");
        // top-left の既定 UV は画像の先頭（上側）が v=0。
        assert_eq!(v[0].uv, [0.0, 0.0]);
        assert_eq!(v[2].uv, [1.0, 1.0]);
    }

    #[test]
    fn bottom_left_origin_flips_the_default_uv() {
        let mut value = base(json!([{"id": "a", "ref": "t"}]));
        value["canvas"]["origin"] = json!("bottom-left");
        let v = vertices(&eval(value, 0));
        assert_eq!(v[0].uv, [0.0, 1.0]);
        assert_eq!(v[2].uv, [1.0, 0.0]);
        // 反転せず、canvas の (0,0) が destination の左下。
        assert!((v[0].position[1] - (1.0 - 20.0 / 500.0)).abs() < 1e-5);
    }

    #[test]
    fn instances_are_half_open_and_ordered_by_depth() {
        let value = base(json!([
            {"id": "late", "ref": "t", "start": 100, "end": 200, "depth": 5},
            {"id": "early", "ref": "p", "start": 0, "end": 100, "depth": 1},
            {"id": "both", "ref": "t", "depth": 5}
        ]));
        // tick 99: early(p) と both(t)。depth 昇順なので p が先。
        let items = eval(value.clone(), 99);
        let textures: Vec<u32> = items
            .iter()
            .map(|item| match item {
                SkinRenderItem::Mesh { texture, .. } => texture.0,
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(textures, [101, 100]);
        // tick 100: early は終わり（半開区間）、late と both（記載順）が同じ texture で 1 item にまとまる。
        let items = eval(value.clone(), 100);
        assert_eq!(items.len(), 1);
        assert_eq!(vertices(&items).len(), 12);
        // tick 200: late も終わる。
        assert_eq!(vertices(&eval(value, 200)).len(), 6);
    }

    #[test]
    fn transforms_colors_and_child_clips_compose() {
        let value = base(json!([
            {"id": "parent", "kind": "clip", "ref": "child", "startOffset": 0,
             "transformTrack": {"keys": [{"t": 0, "value": [1,0,0,1,0,10]}]},
             "colorTrack": {"keys": [{"t": 0, "mul": [0.5,1,1,0.5], "add": [0,0,0.1,0]}]}},
            {"id": "mesh", "kind": "mesh", "ref": "t", "mesh": "quad", "blend": "add",
             "colorTrack": {"keys": [{"t": 0, "add": [0.1,0,0,0]}]},
             "transformTrack": {"kind": "trs", "interpolation": "linear", "keys": [
                 {"t": 0, "translation": [0,0,0], "scale": [1,1,1]},
                 {"t": 1000, "translation": [100,0,0], "scale": [2,2,1]}]}}
        ]));
        let items = eval(value, 250);
        // child clip の c1: 親の tick 250 → child tick 250、x が 50 進む。親の y 移動 10 と色が掛かる。
        let SkinRenderItem::Mesh { blend, vertices: all, range, .. } = &items[0] else { panic!() };
        let normal = all.run(range);
        assert_eq!(blend.mode, MeshBlendMode::Normal);
        assert!((normal[0].mul[0] - 0.5).abs() < 1e-6 && (normal[0].mul[3] - 0.5).abs() < 1e-6);
        assert!((normal[0].add[2] - 0.1).abs() < 1e-6);
        let x = normal[0].position[0] * 1000.0;
        let y = (1.0 - normal[0].position[1]) * 500.0;
        // x: 10 + (50 * 2) = 110, y: 120 - 10 * 2 = 100。
        assert!((x - 110.0).abs() < 1e-3 && (y - 100.0).abs() < 1e-3, "{x} {y}");
        // 2 つ目は add 合成の mesh。TRS（25% 進んだ translation / scale）で、add は親の mul を掛けない。
        let SkinRenderItem::Mesh { blend, vertices: all, range, .. } = &items[1] else { panic!() };
        let mesh = all.run(range);
        assert_eq!(blend.mode, MeshBlendMode::Add);
        assert!(!blend.premultiplied);
        assert!((mesh[0].add[0] - 0.1).abs() < 1e-6);
        // mesh の頂点 (10,10) → scale 1.25 で 12.5、translation 25 → canvas x = 37.5、root で 10 + 75。
        let x = mesh[1].position[0] * 1000.0;
        assert!((x - (10.0 + 2.0 * (25.0 + 10.0 * 1.25))).abs() < 1e-2, "{x}");
    }

    #[test]
    fn premultiplied_textures_and_transparent_instances_are_handled() {
        let value = base(json!([
            {"id": "pre", "ref": "p"},
            {"id": "screen", "ref": "t", "blend": "screen"},
            {"id": "transparent", "ref": "t", "colorTrack": {"keys": [{"t": 0, "mul": [1,1,1,0]}]}}
        ]));
        let items = eval(value, 0);
        assert_eq!(items.len(), 2);
        let modes: Vec<_> = items
            .iter()
            .map(|item| match item {
                SkinRenderItem::Mesh { blend, .. } => (blend.mode, blend.premultiplied),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(modes, [(MeshBlendMode::Normal, true), (MeshBlendMode::Screen, false)]);
    }

    #[test]
    fn every_blend_mode_is_mapped() {
        for (name, mode) in [
            ("normal", MeshBlendMode::Normal),
            ("add", MeshBlendMode::Add),
            ("subtract", MeshBlendMode::Subtract),
            ("multiply", MeshBlendMode::Multiply),
            ("screen", MeshBlendMode::Screen),
            ("erase", MeshBlendMode::Erase),
            ("invert", MeshBlendMode::Invert),
        ] {
            let items = eval(base(json!([{"id": "a", "ref": "t", "blend": name}])), 0);
            let [SkinRenderItem::Mesh { blend, .. }] = items.as_slice() else { panic!("{name}") };
            assert_eq!(blend.mode, mode, "{name}");
        }
    }

    #[test]
    fn hsl_shifts_accumulate_from_parent_to_child() {
        let value = base(json!([
            {"id": "parent", "kind": "clip", "ref": "child",
             "colorTrack": {"keys": [{"t": 0, "hsl": [0.25, 0.0, 0.0]}]}},
        ]));
        let mut value = value;
        value["clips"][1]["instances"][0]["colorTrack"] =
            json!({"keys": [{"t": 0, "hsl": [0.25, 0.1, -0.2]}]});
        let items = eval(value, 0);
        let v = vertices(&items);
        assert!((v[0].hsl[0] - 0.5).abs() < 1e-6 && (v[0].hsl[1] - 0.1).abs() < 1e-6);
        assert!((v[0].hsl[2] + 0.2).abs() < 1e-6);
    }

    /// canvas 100x50（top-left）の `(0,0)`..`(10,10)` の quad を z = 1 に置き、カメラを通す。
    fn focal_scene(center: [f32; 3], focal: f32, z: f32) -> Value {
        base(json!([{
            "id": "m", "kind": "mesh", "ref": "t", "mesh": "quad",
            "transformTrack": {"kind": "affine3", "keys": [
                {"t": 0, "value": [1,0,0,0, 0,1,0,0, 0,0,1,z]}]},
            "cameraTrack": {"projection": "focal", "keys": [
                {"t": 0, "center": center, "focalLength": focal}]}
        }]))
    }

    #[test]
    fn focal_projection_divides_by_w_and_keeps_w_for_perspective_uv() {
        // z = 1、カメラ中心 (50, 25, -1)、f = 1: w = (1 - -1) / 1 = 2。
        // 画面座標 = (cx*w + x - cx) / w = (50*2 + x - 50) / 2。中心 (50, 25) は動かず、縮尺は 1/2。
        let items = eval(focal_scene([50.0, 25.0, -1.0], 1.0, 1.0), 0);
        let v = vertices(&items);
        assert_eq!(v.len(), 6);
        // 頂点 1 = (10, 0): canvas x = (50*2 + 10 - 50) / 2 = 30、y = (25*2 + 0 - 25) / 2 = 12.5。
        // root（x2、origin top-left で y 反転、destination (10, 20)）→ skin x = 10 + 2 * 30 = 70。
        assert!((v[1].position[0] * 1000.0 - 70.0).abs() < 1e-3, "{:?}", v[1].position);
        // y: canvas y 12.5 は skin y = 20 + 100 - 2 * 12.5 = 95（bottom-origin）→ 正規化 1 - 95 / 500。
        assert!((v[1].position[1] - (1.0 - 95.0 / 500.0)).abs() < 1e-5, "{:?}", v[1].position);
        assert!((v[1].position[3] - 2.0).abs() < 1e-6);
        // orthographic（w = 1）との違い: 同じ点が遠いほど中心へ寄る。
        let near = vertices(&eval(focal_scene([50.0, 25.0, -1.0], 1.0, -0.5), 0));
        assert!(near[1].position[3] < v[1].position[3]);
    }

    #[test]
    fn figures_behind_the_camera_are_not_drawn() {
        // z - cz <= 0.0001（カメラと同じ面、後ろ）は図形ごと描かない。
        assert!(eval(focal_scene([50.0, 25.0, 1.0], 1.0, 1.0), 0).is_empty());
        assert!(eval(focal_scene([50.0, 25.0, 2.0], 1.0, 1.0), 0).is_empty());
        // 焦点距離が 0 以下も描かない（検証でも拒否される）。
        let mut value = focal_scene([50.0, 25.0, -1.0], 1.0, 1.0);
        value["clips"][0]["instances"][0]["cameraTrack"]["keys"][0]["focalLength"] = json!(-1.0);
        let document: SceneDocument = serde_json::from_value(value).unwrap();
        assert!(bmz_skin::validate_scene(document, |p| Ok((p.into(), p.to_string()))).is_err());
    }

    fn masked(rect: Value, extra: Value) -> Value {
        let mut value = base(json!([{
            "id": "outer", "kind": "clip", "ref": "child",
            "clipRectTrack": {"keys": [{"t": 0, "rect": rect}]}
        }]));
        // child の c1 は (0..10, 0..10) の quad を 0..100 まで動かす。ここでは動かさない。
        value["clips"][1]["instances"][0]["transformTrack"] =
            json!({"kind": "affine2", "keys": [{"t": 0, "value": [10,0,0,10,0,0]}]});
        if let Value::Object(extra) = extra {
            value["clips"][0]["instances"][0].as_object_mut().unwrap().extend(extra);
        }
        value
    }

    #[test]
    fn axis_aligned_masks_become_a_scissor() {
        // canvas の矩形 (5, 2, 20, 4) = skin では x 20..60、y（bottom-origin）… 検証は正規化値で行う。
        let items = eval(masked(json!([5, 0, 3, 100]), json!({})), 0);
        let [
            SkinRenderItem::PushClip { rect },
            SkinRenderItem::Mesh { range, .. },
            SkinRenderItem::PopClip,
        ] = items.as_slice()
        else {
            panic!("{items:?}")
        };
        // canvas x 5..8 → skin x = 10 + 2 * 5 .. 10 + 2 * 8 = 20..26。
        assert!((rect.x - 20.0 / 1000.0).abs() < 1e-5 && (rect.width - 6.0 / 1000.0).abs() < 1e-5);
        // scissor なので、頂点は切らずにそのまま。
        assert_eq!(range.len(), 6);
    }

    #[test]
    fn nested_masks_intersect_and_an_empty_intersection_hides_the_leaf() {
        let mut value = masked(json!([0, 0, 50, 50]), json!({}));
        // child の内側にもう 1 つ mask。c1 は x10 に拡大しているので、局所の 0.6..2.0 が canvas の x 6..20。
        value["clips"][1]["instances"][0]["clipRectTrack"] =
            json!({"keys": [{"t": 0, "rect": [0.6, 0, 1.4, 5]}]});
        let items = eval(value.clone(), 0);
        let SkinRenderItem::PushClip { rect } = &items[0] else { panic!("{items:?}") };
        // 外側は canvas x 0..50、内側は 6..20 → 6..20 → skin x 22..50。
        assert!((rect.x - 22.0 / 1000.0).abs() < 1e-5 && (rect.width - 28.0 / 1000.0).abs() < 1e-5);
        // 重ならない mask は何も描かない。
        value["clips"][1]["instances"][0]["clipRectTrack"] =
            json!({"keys": [{"t": 0, "rect": [6.0, 0, 1.0, 5]}]});
        value["clips"][0]["instances"][0]["clipRectTrack"] =
            json!({"keys": [{"t": 0, "rect": [0, 0, 50, 50]}]});
        assert!(eval(value, 0).is_empty());
    }

    #[test]
    fn rotated_masks_cut_the_triangles_geometrically() {
        // mask の rect (0..10) を 45 度回し、中心 (5, 5) の菱形（半径 5 * sqrt(2)）にする。
        // child の quad は回さない 10x10 の正方形で、その 4 隅が菱形で切り落とされる。
        let (sin, cos) = std::f32::consts::FRAC_PI_4.sin_cos();
        let radius = 5.0 * std::f32::consts::SQRT_2;
        let mut value = masked(json!([0, 0, 10, 10]), json!({}));
        value["clips"][0]["instances"][0]["transformTrack"] = json!({"kind": "affine2", "keys": [
            {"t": 0, "value": [cos, sin, -sin, cos, 5.0, 5.0 - radius]}]});
        // 回した mask の中では child の quad も回るので、child 側は逆回転して 10x10 に戻す。
        value["clips"][1]["instances"][0]["transformTrack"] = json!({"kind": "affine2", "keys": [
            {"t": 0, "value": [10.0 * cos, -10.0 * sin, 10.0 * sin, 10.0 * cos, 0, 0]}]});
        let items = eval(value, 0);
        // 回転した mask は scissor にできないので、PushClip は出ない。
        assert!(items.iter().all(|item| matches!(item, SkinRenderItem::Mesh { .. })), "{items:?}");
        let v = vertices(&items);
        assert!(!v.is_empty() && v.len().is_multiple_of(3));
        for vertex in &v {
            let (x, y) = (vertex.position[0] * 1000.0, (1.0 - vertex.position[1]) * 500.0);
            // skin の座標を canvas へ戻す: x = (skin x - 10) / 2、y = (120 - skin y) / 2。
            let (cx, cy) = ((x - 10.0) / 2.0, (120.0 - y) / 2.0);
            // 親の回転・移動を戻した座標が、菱形 |dx| + |dy| <= radius の中にある。
            assert!((cx - 5.0).abs() + (cy - 5.0).abs() <= radius + 0.01, "{cx} {cy}");
        }
        // 4 隅が切り落とされる（八角形）ので、元の 2 三角形（6 頂点）より増える。
        assert!(v.len() > 6, "{}", v.len());
    }

    #[test]
    fn clipping_an_edge_interpolates_uv_and_w_perspective_correctly() {
        let a = ClipVertex { x: 0.0, y: 0.0, w: 1.0, u: 0.0, v: 0.0 };
        let b = ClipVertex { x: 10.0, y: 0.0, w: 2.0, u: 1.0, v: 0.0 };
        let c = ClipVertex { x: 0.0, y: 10.0, w: 1.0, u: 0.0, v: 1.0 };
        let mut polygon = vec![a, b, c];
        let mut cut = Vec::new();
        // x <= 5 の半平面（四角形 (-1,-1)..(5,11)）で切る。
        clip_polygon(
            &mut polygon,
            &mut cut,
            &[(-1.0, -1.0), (5.0, -1.0), (5.0, 11.0), (-1.0, 11.0)],
        );
        let on_cut = polygon.iter().find(|v| (v.x - 5.0).abs() < 1e-4 && v.y.abs() < 1e-4).unwrap();
        // 画面上の中点 s = 0.5: 1/w = 0.75、u/w = 0.25 → u = 0.25 / 0.75 = 1/3、w = 4/3。
        // 線形補間（u = 0.5）にはならない。
        assert!((on_cut.u - 1.0 / 3.0).abs() < 1e-5, "{}", on_cut.u);
        assert!((on_cut.w - 4.0 / 3.0).abs() < 1e-5, "{}", on_cut.w);
        // 辺の外へ全て出た図形は空になる。
        let mut polygon = vec![a, b, c];
        clip_polygon(
            &mut polygon,
            &mut cut,
            &[(20.0, 20.0), (30.0, 20.0), (30.0, 30.0), (20.0, 30.0)],
        );
        assert!(polygon.is_empty());
    }

    #[test]
    fn nothing_is_drawn_without_a_loaded_texture() {
        let items = scene_render_items(
            &scene(base(json!([{"id": "a", "ref": "t"}]))),
            0,
            &frame(),
            (1000.0, 500.0),
            &HashMap::new(),
        );
        assert!(items.is_empty());
    }

    #[test]
    fn root_rotation_turns_about_the_destination_center() {
        let mut object = frame();
        object.angle_deg = 90.0;
        let loaded = scene(base(json!([{"id": "a", "ref": "t"}])));
        let root = root_transform(&loaded.document, &object);
        // destination 中心 (110, 70) は動かない。canvas の中心 (50, 25) も中心へ写る。
        let map = |x: f32, y: f32| {
            (root[0] * x + root[4] * y + root[12], root[1] * x + root[5] * y + root[13])
        };
        let center = map(50.0, 25.0);
        assert!((center.0 - 110.0).abs() < 1e-3 && (center.1 - 70.0).abs() < 1e-3, "{center:?}");
        // 反時計回り 90 度: 中心の右 (+x) が上 (+y) へ。canvas (60, 25) → 中心 + (0, +20)。
        let right = map(60.0, 25.0);
        assert!((right.0 - 110.0).abs() < 1e-3 && (right.1 - 90.0).abs() < 1e-3, "{right:?}");
    }

    #[test]
    fn quaternion_slerp_takes_the_shortest_path() {
        let identity = [0.0, 0.0, 0.0, 1.0];
        let half_turn_z = [0.0, 0.0, 1.0, 0.0];
        let mid = slerp(identity, half_turn_z, 0.5);
        let expected = std::f32::consts::FRAC_1_SQRT_2;
        assert!((mid[2] - expected).abs() < 1e-5 && (mid[3] - expected).abs() < 1e-5);
        // 逆符号の同じ回転へは動かない。
        let same = slerp(identity, [0.0, 0.0, 0.0, -1.0], 0.5);
        assert!((same[3].abs() - 1.0).abs() < 1e-5);
    }

    // ---- 性能 ----

    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    /// 数えている間だけ、このスレッドの確保回数を数える allocator（他のテストのスレッドは数えない）。
    struct CountingAllocator;

    thread_local! {
        static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
    }

    // SAFETY: すべて `System` に委ね、数えるだけ。thread-local は const 初期化で確保しない。
    unsafe impl GlobalAlloc for CountingAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let _ = ALLOCATIONS.try_with(|count| {
                if let Some(value) = count.get() {
                    count.set(Some(value + 1));
                }
            });
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            unsafe { System.dealloc(pointer, layout) }
        }

        unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            let _ = ALLOCATIONS.try_with(|count| {
                if let Some(value) = count.get() {
                    count.set(Some(value + 1));
                }
            });
            unsafe { System.realloc(pointer, layout, new_size) }
        }
    }

    #[global_allocator]
    static ALLOCATOR: CountingAllocator = CountingAllocator;

    fn count_allocations<R>(run: impl FnOnce() -> R) -> (R, usize) {
        ALLOCATIONS.with(|count| count.set(Some(0)));
        let result = run();
        let count = ALLOCATIONS.with(|count| count.replace(None)).unwrap_or(0);
        (result, count)
    }

    /// 全 instance が同じ tick で有効な、`leaves` 個の leaf を持つ Scene。
    /// 各 leaf に 2 key の変形と色の track を付ける。
    fn crowded_scene(leaves: usize, keys: usize) -> Value {
        let track = |step: i64| -> Vec<Value> {
            (0..keys)
                .map(|k| json!({"t": k as i64 * step, "value": [1, 0, 0, 1, k as f32, k as f32 * 0.5]}))
                .collect()
        };
        let color: Vec<Value> = (0..keys)
            .map(|k| json!({"t": k as i64 * 10, "mul": [1, 1, 1, 0.5 + 0.01 * (k % 10) as f32]}))
            .collect();
        let instances: Vec<Value> = (0..leaves)
            .map(|i| {
                json!({
                    "id": format!("leaf{i}"), "ref": if i % 2 == 0 { "t" } else { "p" },
                    "depth": (i % 7) as i32,
                    "blend": if i % 5 == 0 { "add" } else { "normal" },
                    "transformTrack": {"kind": "affine2", "keys": track(10)},
                    "colorTrack": {"keys": color}
                })
            })
            .collect();
        let mut value = base(json!([]));
        value["duration"] = json!(100_000);
        value["clips"][0]["instances"] = Value::Array(instances);
        value
    }

    #[test]
    fn evaluation_allocations_do_not_grow_with_the_instance_count() {
        let measure = |leaves: usize| {
            let loaded = scene(crowded_scene(leaves, 2));
            let sources = sources();
            let frame = frame();
            // 1 回目で作業用の領域と頂点バッファが育つ。2 回目以降は使い回す。
            for tick in [100, 200] {
                drop(scene_render_items(&loaded, tick, &frame, (1000.0, 500.0), &sources));
            }
            let (items, count) = count_allocations(|| {
                scene_render_items(&loaded, 300, &frame, (1000.0, 500.0), &sources)
            });
            assert!(!items.is_empty());
            let drawn: usize = items
                .iter()
                .map(|item| match item {
                    SkinRenderItem::Mesh { range, .. } => range.len(),
                    _ => 0,
                })
                .sum();
            assert_eq!(drawn, leaves * 6);
            count
        };
        let small = measure(60);
        let large = measure(6000);
        // item の配列（と、その伸長）だけで、instance の数には依存しない。
        assert_eq!(small, large, "60 instances: {small}, 6000 instances: {large}");
        assert!(large <= 8, "{large}");
    }

    /// 約 11 MB・instance 6,000 個の Scene の読み込みと評価の時間を表示する（`--ignored --nocapture`）。
    #[test]
    #[ignore = "prints timings; run with --release --ignored --nocapture"]
    fn large_scene_timings() {
        use std::time::Instant;
        let json = crowded_scene(6000, 20).to_string();
        println!("scene json: {:.1} MB", json.len() as f64 / 1_048_576.0);
        let started = Instant::now();
        let document = bmz_skin::parse_scene_json(json.as_bytes()).unwrap();
        println!("parse: {:?}", started.elapsed());
        let started = Instant::now();
        let loaded =
            bmz_skin::validate_scene(document, |path| Ok((path.into(), path.to_string()))).unwrap();
        println!("validate: {:?}", started.elapsed());
        println!("stats: {:?}", loaded.stats);
        let sources = sources();
        let frame = frame();
        for _ in 0..3 {
            drop(scene_render_items(&loaded, 50, &frame, (1000.0, 500.0), &sources));
        }
        let frames = 200;
        let started = Instant::now();
        for i in 0..frames {
            let items =
                scene_render_items(&loaded, 10 + i % 100, &frame, (1000.0, 500.0), &sources);
            std::hint::black_box(&items);
        }
        println!("evaluate: {:?} per frame", started.elapsed() / frames as u32);
    }

    /// A scene with one instance of a `repeat`-capable texture whose quad UVs span `uv`.
    fn wrapped_scene(wrap_x: &str, wrap_y: &str, uv: [f32; 2], instance: Value) -> Value {
        let mut value = base(json!([instance]));
        value["textures"][0]["wrapX"] = json!(wrap_x);
        value["textures"][0]["wrapY"] = json!(wrap_y);
        let [u, v] = uv;
        value["meshes"][0]["uv"] = json!([0, 0, u, 0, u, v, 0, v]);
        value
    }

    fn wraps(items: &[SkinRenderItem]) -> Vec<(bool, bool, usize)> {
        items
            .iter()
            .map(|item| match item {
                SkinRenderItem::Mesh { wrap, range, .. } => {
                    (wrap.repeat_x, wrap.repeat_y, range.len())
                }
                other => panic!("unexpected item {other:?}"),
            })
            .collect()
    }

    #[test]
    fn repeat_is_selected_per_axis_for_uvs_outside_the_unit_range() {
        let instance = json!({"id": "i", "ref": "t", "mesh": "quad"});
        for (wrap_x, wrap_y, expected) in [
            ("clamp", "clamp", (false, false)),
            ("repeat", "clamp", (true, false)),
            ("clamp", "repeat", (false, true)),
            ("repeat", "repeat", (true, true)),
        ] {
            let value = wrapped_scene(wrap_x, wrap_y, [2.0, 3.0], instance.clone());
            assert_eq!(wraps(&eval(value, 0)), [(expected.0, expected.1, 6)], "{wrap_x} {wrap_y}");
        }
        // Negative UVs leave the range too.
        let value = wrapped_scene("repeat", "repeat", [-1.0, 1.0], instance.clone());
        assert_eq!(wraps(&eval(value, 0)), [(true, false, 6)]);
        // A part of the image that stays inside 0..1 never samples the opposite edge.
        let part = json!({"id": "i", "ref": "t", "mesh": "quad", "uvRect": [0.5, 0, 1, 1]});
        let value = wrapped_scene("repeat", "repeat", [1.0, 1.0], part);
        assert_eq!(wraps(&eval(value, 0)), [(false, false, 6)]);
    }

    #[test]
    fn differing_wraps_split_batches_and_share_one_texture_source() {
        let mut value = base(json!([
            {"id": "a", "ref": "t", "mesh": "quad"},
            {"id": "b", "ref": "t", "mesh": "quad"},
            {"id": "c", "ref": "r", "mesh": "quad"},
            {"id": "d", "ref": "r", "mesh": "quad"},
            {"id": "e", "ref": "t", "mesh": "quad"}
        ]));
        value["textures"] = json!([
            {"id": "t", "path": "t.png"},
            {"id": "r", "path": "t.png", "wrapX": "repeat"}
        ]);
        value["meshes"][0]["uv"] = json!([0, 0, 2, 0, 2, 1, 0, 1]);
        let items = eval(value, 0);
        assert_eq!(wraps(&items), [(false, false, 12), (true, false, 12), (false, false, 6)]);
        assert!(
            items.iter().all(|item| matches!(
                item,
                SkinRenderItem::Mesh { texture: SkinTextureId(100), .. }
            ))
        );
    }

    /// 100 tick ごとに値が決まる leaf を `leaves` 個持つ Scene。
    /// tick 0..=200 は変化せず、300 までに `field` の track だけが変化する。
    fn held_scene(leaves: usize, field: &str) -> Value {
        let keys = |name: &str, held: Value, moved: Value| {
            let to = if name == field { moved } else { held.clone() };
            json!([{"t": 0, name_of(name): held}, {"t": 200, name_of(name): held}, {"t": 300, name_of(name): to}])
        };
        fn name_of(track: &str) -> &'static str {
            match track {
                "transform" => "value",
                "color" => "mul",
                _ => "rect",
            }
        }
        let instances: Vec<Value> = (0..leaves)
            .map(|i| {
                json!({
                    "id": format!("leaf{i}"), "ref": "t",
                    "transformTrack": {"kind": "affine2",
                        "keys": keys("transform", json!([10, 0, 0, 10, 0, 0]), json!([10, 0, 0, 10, 5, 0]))},
                    "colorTrack": {"keys": keys("color", json!([1, 1, 1, 1]), json!([1, 0.5, 1, 1]))},
                    "clipRectTrack": {"keys": keys("mask", json!([0, 0, 50, 50]), json!([0, 0, 5, 50]))}
                })
            })
            .collect();
        base(Value::Array(instances))
    }

    fn mesh_buffer(items: &[SkinRenderItem]) -> *const MeshVertices {
        items
            .iter()
            .find_map(|item| match item {
                SkinRenderItem::Mesh { vertices, .. } => Some(Arc::as_ptr(vertices)),
                _ => None,
            })
            .expect("a mesh")
    }

    #[test]
    fn unchanged_scenes_are_reused_and_any_changed_input_rebuilds_them() {
        const SIZE: (f32, f32) = (1000.0, 500.0);
        for field in ["transform", "color", "mask"] {
            cache::clear();
            let loaded = scene(held_scene(40, field));
            let sources = sources();
            let draw = |loaded: &LoadedScene,
                        tick: i64,
                        frame: &SceneObjectFrame,
                        size: (f32, f32),
                        sources: &HashMap<String, SkinDocumentTexture>| {
                scene_render_items(loaded, tick, frame, size, sources)
            };
            // 同じ入力を 2 回見てから item を保存する。
            drop(draw(&loaded, 0, &frame(), SIZE, &sources));
            // 返した item を持ち続けるので、バッファが同じなら再利用されている。
            let first = draw(&loaded, 0, &frame(), SIZE, &sources);
            let later = draw(&loaded, 150, &frame(), SIZE, &sources);
            assert_eq!(mesh_buffer(&first), mesh_buffer(&later), "{field}");
            assert_eq!(first, later);

            let moved = draw(&loaded, 300, &frame(), SIZE, &sources);
            assert_ne!(mesh_buffer(&first), mesh_buffer(&moved), "{field}");
            assert_ne!(first, moved, "{field}");
            cache::clear();
            assert_eq!(moved, draw(&loaded, 300, &frame(), SIZE, &sources), "{field}");
        }

        cache::clear();
        let loaded = scene(held_scene(40, "none"));
        let base_sources = sources();
        let mut swapped = sources();
        swapped.values_mut().for_each(|source| source.texture.0 += 10);
        let moved = SceneObjectFrame { x: 11.0, ..frame() };
        let resized = SceneObjectFrame { width: 201.0, ..frame() };
        let turned = SceneObjectFrame { angle_deg: 1.0, ..frame() };
        let tinted = SceneObjectFrame { color: [1.0, 1.0, 1.0, 0.5], ..frame() };
        // 同じ内容を読み直した Scene は、別の定義として作り直す。
        let reloaded = scene(held_scene(40, "none"));
        let variants: [(&str, &LoadedScene, &SceneObjectFrame, (f32, f32), &HashMap<_, _>); 7] = [
            ("position", &loaded, &moved, SIZE, &base_sources),
            ("size", &loaded, &resized, SIZE, &base_sources),
            ("angle", &loaded, &turned, SIZE, &base_sources),
            ("color", &loaded, &tinted, SIZE, &base_sources),
            ("skin size", &loaded, &frame(), (1001.0, 500.0), &base_sources),
            ("texture", &loaded, &frame(), SIZE, &swapped),
            ("reload", &reloaded, &frame(), SIZE, &base_sources),
        ];
        for (name, loaded_variant, frame_variant, size, sources) in variants {
            cache::clear();
            drop(scene_render_items(&loaded, 0, &frame(), SIZE, &base_sources));
            let before = scene_render_items(&loaded, 0, &frame(), SIZE, &base_sources);
            let after = scene_render_items(loaded_variant, 0, frame_variant, size, sources);
            assert_ne!(mesh_buffer(&before), mesh_buffer(&after), "{name}");
            cache::clear();
            let fresh = scene_render_items(loaded_variant, 0, frame_variant, size, sources);
            assert_eq!(after, fresh, "{name}");
        }
    }

    #[test]
    fn a_scene_that_keeps_changing_is_drawn_directly_and_reused_once_it_settles() {
        cache::clear();
        // tick 200..300 は毎回値が変わり、300 以降は止まる。
        let loaded = scene(held_scene(40, "transform"));
        let sources = sources();
        let draw = |tick| scene_render_items(&loaded, tick, &frame(), (1000.0, 500.0), &sources);
        let mut held = Vec::new();
        for tick in 201..=260 {
            let items = draw(tick);
            held.push(items);
        }
        let settled: Vec<_> = (0..u64::from(cache::SKIPPED_DRAWS) + 4).map(|_| draw(300)).collect();
        let last = &settled[settled.len() - 1];
        assert_eq!(mesh_buffer(last), mesh_buffer(&settled[settled.len() - 2]));
        cache::clear();
        assert_eq!(*last, draw(300));
    }

    #[test]
    fn large_scenes_bypass_the_cache() {
        cache::clear();
        let loaded = scene(held_scene(cache::MAX_CACHED_INSTANCES + 1, "none"));
        let sources = sources();
        let items = scene_render_items(&loaded, 0, &frame(), (1000.0, 500.0), &sources);
        assert!(!items.is_empty());
        assert_eq!(cache::usage(), (0, 0));
    }

    #[test]
    fn scene_cache_stays_bounded_and_skips_small_scenes() {
        cache::clear();
        let sources = sources();
        let small = scene(held_scene(4, "none"));
        drop(scene_render_items(&small, 0, &frame(), (1000.0, 500.0), &sources));
        assert_eq!(cache::usage(), (0, 0));

        let loaded = scene(held_scene(40, "none"));
        for x in 0..cache::MAX_ENTRIES * 3 {
            let frame = SceneObjectFrame { x: x as f32, ..frame() };
            drop(scene_render_items(&loaded, 0, &frame, (1000.0, 500.0), &sources));
        }
        let (entries, vertices) = cache::usage();
        assert_eq!(entries, cache::MAX_ENTRIES);
        assert!(vertices <= cache::MAX_CACHED_VERTICES);

        // 頂点の合計の上限が、entry の数より先に効く大きさ。
        let large = scene(held_scene(cache::MAX_CACHED_INSTANCES - 8, "none"));
        for x in 0..32 {
            let frame = SceneObjectFrame { x: x as f32, ..frame() };
            for _ in 0..2 {
                drop(scene_render_items(&large, 0, &frame, (1000.0, 500.0), &sources));
            }
            assert!(cache::usage().1 <= cache::MAX_CACHED_VERTICES);
        }

        // 解放した Scene の entry は、次に覚えるときに捨てる。
        drop((loaded, large));
        let next = scene(held_scene(40, "none"));
        drop(scene_render_items(&next, 0, &frame(), (1000.0, 500.0), &sources));
        assert_eq!(cache::usage().0, 1);
    }

    #[test]
    fn reused_vertex_buffers_match_fresh_evaluation() {
        // 入れ替える大きさと複製する大きさを混ぜ、直前の plan が item を保持する状態を再現する。
        let large = scene(held_scene(MIN_SWAPPED_VERTICES / 6 + 1, "transform"));
        let small = scene(held_scene(40, "transform"));
        let sources = sources();
        let draw = |loaded: &LoadedScene, tick| {
            scene_render_items(loaded, tick, &frame(), (1000.0, 500.0), &sources)
        };
        let ticks = || (201..=240).flat_map(|tick| [(&large, tick), (&small, tick)]);
        let fresh: Vec<_> = ticks()
            .map(|(loaded, tick)| {
                cache::clear();
                SCRATCH.with_borrow_mut(|slot| *slot = SceneScratch::default());
                draw(loaded, tick)
            })
            .collect();
        cache::clear();
        SCRATCH.with_borrow_mut(|slot| *slot = SceneScratch::default());
        let mut held = std::collections::VecDeque::new();
        for ((loaded, tick), expected) in ticks().zip(&fresh) {
            let items = draw(loaded, tick);
            assert_eq!(&items, expected, "tick {tick}");
            held.push_back((items, expected));
            if held.len() > 3 {
                held.pop_front();
            }
            // 保持している item は、後の評価で書き換わらない。
            assert!(held.iter().all(|(items, expected)| items == *expected));
        }
        let pooled = SCRATCH.with_borrow(|slot| slot.pool.len());
        assert!(pooled <= 4, "buffers are reused: {pooled}");
    }
}
