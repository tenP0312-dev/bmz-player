//! Skin Scene v1 の評価（Arena oraja 互換）。
//!
//! 検証済みの [`LoadedScene`] を 1 tick で評価し、三角形リストの [`SkinRenderItem::Mesh`] を作る。
//! 時間・instance・変形・色は Arena oraja の `SceneClock` / `SceneEvaluator` と同じ式で、
//! 行列は列優先（`m[col * 4 + row]`）の 4x4 float です。
//!
//! 段階3の範囲: メッシュ、`affine2` / `affine3` / `trs`、`colorTrack`、normal / add、
//! 時間・instance・depth、root の写し。`focal` のカメラ・`clipRectTrack`・normal / add 以外の合成・
//! HSL を使う leaf は、まだ描かずに飛ばす（段階4で追加する）。

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

use super::*;
use crate::plan::{ImageSampling, MeshBlend, MeshBlendMode, MeshVertex};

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

#[derive(Clone, Copy)]
struct Level {
    world: Mat,
    mul: [f32; 4],
    add: [f32; 4],
    hsl: [f32; 3],
    focal: bool,
    masks: usize,
}

/// 評価結果を、同じ texture / blend ごとの連続した三角形リストにまとめる。
struct Batcher<'a> {
    scene: &'a SceneDocument,
    texture_ids: &'a [Option<SkinTextureId>],
    root: Mat,
    skin_width: f32,
    skin_height: f32,
    top_left: bool,
    items: Vec<SkinRenderItem>,
    pending: Vec<MeshVertex>,
    pending_key: Option<(SkinTextureId, ImageSampling, MeshBlend)>,
}

impl Batcher<'_> {
    fn flush(&mut self) {
        let Some((texture, sampling, blend)) = self.pending_key.take() else {
            return;
        };
        if self.pending.is_empty() {
            return;
        }
        let vertices: Arc<[MeshVertex]> = Arc::from(self.pending.as_slice());
        self.pending.clear();
        self.items.push(SkinRenderItem::Mesh { texture, sampling, blend, vertices });
    }

    fn leaf(&mut self, instance: &SceneInstance, level: &Level) {
        // 段階4で扱う機能は、描かずに飛ばす。
        if level.focal || level.masks > 0 || level.hsl != [0.0; 3] {
            return;
        }
        let mode = match instance.blend {
            SceneBlend::Normal => MeshBlendMode::Normal,
            SceneBlend::Add => MeshBlendMode::Add,
            _ => return,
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
        let key = (texture, sampling, blend);
        if self.pending_key != Some(key) {
            self.flush();
            self.pending_key = Some(key);
        }
        let model = multiply(&self.root, &level.world);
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
        let count = indices.len();
        self.pending.reserve(count);
        for position in 0..count {
            let vertex = indices.get(position);
            let (Some(p), Some(uv)) =
                (positions.get(vertex * 3..vertex * 3 + 3), uvs.get(vertex * 2..vertex * 2 + 2))
            else {
                continue;
            };
            let x = model[0] * p[0] + model[4] * p[1] + model[8] * p[2] + model[12];
            let y = model[1] * p[0] + model[5] * p[1] + model[9] * p[2] + model[13];
            self.pending.push(MeshVertex {
                // skin の pixel（bottom-left origin）を、正規化した canvas（top-origin）へ。
                position: [x / self.skin_width, 1.0 - y / self.skin_height, 0.0, 1.0],
                uv: [u0 + uv[0] * du, v0 + uv[1] * dv],
                mul: level.mul,
                add: level.add,
            });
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
}

/// Scene を `tick` で評価して描画 item を作る。
///
/// `sources` は scene の texture（`scene_texture_source_id`）を引くための、読み込み済みの source。
pub(in crate::skin) fn scene_render_items(
    scene_id: &str,
    loaded: &LoadedScene,
    tick: i64,
    frame: &SceneObjectFrame,
    skin_size: (f32, f32),
    sources: &HashMap<String, SkinDocumentTexture>,
) -> Vec<SkinRenderItem> {
    let scene = &*loaded.document;
    let texture_ids: Vec<Option<SkinTextureId>> = (0..scene.textures.len())
        .map(|index| {
            SOURCE_KEY.with_borrow_mut(|key| {
                key.clear();
                let _ = write!(key, "bmz:scene:{scene_id}:{index}");
                sources.get(key.as_str()).map(|source| source.texture)
            })
        })
        .collect();
    let top_left = scene.canvas.origin == SceneOrigin::TopLeft;
    let mut batcher = Batcher {
        scene,
        texture_ids: &texture_ids,
        root: root_transform(scene, frame),
        skin_width: skin_size.0.max(1.0),
        skin_height: skin_size.1.max(1.0),
        top_left,
        items: Vec::new(),
        pending: Vec::new(),
        pending_key: None,
    };
    let root = Level {
        world: IDENTITY,
        mul: frame.color,
        add: [0.0; 4],
        hsl: [0.0; 3],
        focal: false,
        masks: 0,
    };
    evaluate_clip(scene, scene.root_clip_index, tick, &root, &mut batcher);
    batcher.flush();
    batcher.items
}

fn evaluate_clip(
    scene: &SceneDocument,
    clip_index: usize,
    tick: i64,
    parent: &Level,
    batcher: &mut Batcher<'_>,
) {
    let Some(clip) = scene.clips.get(clip_index) else {
        return;
    };
    for instance in &clip.instances {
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
        }
        if instance.clip_rect_track.as_ref().is_some_and(|track| !track.keys.is_empty()) {
            level.masks += 1;
        }
        if instance.kind == SceneInstanceKind::Clip {
            let Some(child) = scene.clips.get(instance.ref_index) else {
                continue;
            };
            let child_tick =
                child_tick(scene, instance, tick, child.duration, child.frames_per_second);
            evaluate_clip(scene, instance.ref_index, child_tick, &level, batcher);
        } else {
            batcher.leaf(instance, &level);
        }
    }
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
                let id = format!("bmz:scene:s:{index}");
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
                SkinRenderItem::Mesh { vertices, .. } => vertices.to_vec(),
                other => panic!("unexpected item {other:?}"),
            })
            .collect()
    }

    fn eval(value: Value, tick: i64) -> Vec<SkinRenderItem> {
        scene_render_items("s", &scene(value), tick, &frame(), (1000.0, 500.0), &sources())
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
        let SkinRenderItem::Mesh { blend, vertices: normal, .. } = &items[0] else { panic!() };
        assert_eq!(blend.mode, MeshBlendMode::Normal);
        assert!((normal[0].mul[0] - 0.5).abs() < 1e-6 && (normal[0].mul[3] - 0.5).abs() < 1e-6);
        assert!((normal[0].add[2] - 0.1).abs() < 1e-6);
        let x = normal[0].position[0] * 1000.0;
        let y = (1.0 - normal[0].position[1]) * 500.0;
        // x: 10 + (50 * 2) = 110, y: 120 - 10 * 2 = 100。
        assert!((x - 110.0).abs() < 1e-3 && (y - 100.0).abs() < 1e-3, "{x} {y}");
        // 2 つ目は add 合成の mesh。TRS（25% 進んだ translation / scale）で、add は親の mul を掛けない。
        let SkinRenderItem::Mesh { blend, vertices: mesh, .. } = &items[1] else { panic!() };
        assert_eq!(blend.mode, MeshBlendMode::Add);
        assert!(!blend.premultiplied);
        assert!((mesh[0].add[0] - 0.1).abs() < 1e-6);
        // mesh の頂点 (10,10) → scale 1.25 で 12.5、translation 25 → canvas x = 37.5、root で 10 + 75。
        let x = mesh[1].position[0] * 1000.0;
        assert!((x - (10.0 + 2.0 * (25.0 + 10.0 * 1.25))).abs() < 1e-2, "{x}");
    }

    #[test]
    fn premultiplied_textures_and_unsupported_features_are_handled() {
        let value = base(json!([
            {"id": "pre", "ref": "p"},
            {"id": "screen", "ref": "t", "blend": "screen"},
            {"id": "focal", "ref": "t", "cameraTrack": {"projection": "focal", "keys": [{"t": 0, "center": [0,0,-1], "focalLength": 1}]}},
            {"id": "masked", "ref": "t", "clipRectTrack": {"keys": [{"t": 0, "rect": [0,0,5,5]}]}},
            {"id": "transparent", "ref": "t", "colorTrack": {"keys": [{"t": 0, "mul": [1,1,1,0]}]}}
        ]));
        let items = eval(value, 0);
        assert_eq!(items.len(), 1);
        let SkinRenderItem::Mesh { blend, .. } = &items[0] else { panic!() };
        assert!(blend.premultiplied);
    }

    #[test]
    fn nothing_is_drawn_without_a_loaded_texture() {
        let items = scene_render_items(
            "s",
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
}
