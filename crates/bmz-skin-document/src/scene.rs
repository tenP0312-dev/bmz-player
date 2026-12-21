//! Arena oraja 互換の Skin Scene v1 の schema。
//!
//! スキンの `scenes[]` 参照（[`SkinSceneDef`]）と、`.scene.json` の document
//! （[`SceneDocument`]）の型だけを持つ。検証・ファイル読み込みは `bmz-skin`、
//! 描画評価は `bmz-render` が担当する。wgpu / egui には依存しない。
//!
//! `.scene.json` は未知のフィールドをエラーにする（`deny_unknown_fields`）。

use std::sync::Arc;

use serde::Deserialize;

/// スキンの `scenes[]` 要素。destination の順番どおりに 1 個の通常オブジェクトとして描く。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SkinSceneDef {
    #[serde(default, deserialize_with = "crate::deserialize_skin_id")]
    pub id: String,
    /// スキンのフォルダー以下の相対パス（`SkinPathContext` の許可範囲内のみ）。
    #[serde(default)]
    pub path: String,
    /// `0` または未指定ならスキン（state）の開始から進む。
    #[serde(default)]
    pub timer: Option<i32>,
    /// Lua `timer = function()`（runtime callback の式）。`timer` より優先する。
    #[serde(default)]
    pub timer_expr: String,
    /// 1 周のミリ秒。0 なら document の `duration`。
    #[serde(default)]
    pub cycle: i32,
    #[serde(default = "default_playback_rate", rename = "playbackRate")]
    pub playback_rate: f32,
    #[serde(default = "default_true_value", rename = "loop")]
    pub loop_playback: bool,
}

impl Default for SkinSceneDef {
    fn default() -> Self {
        Self {
            id: String::new(),
            path: String::new(),
            timer: None,
            timer_expr: String::new(),
            cycle: 0,
            playback_rate: default_playback_rate(),
            loop_playback: default_true_value(),
        }
    }
}

fn default_playback_rate() -> f32 {
    1.0
}

fn default_true_value() -> bool {
    true
}

/// 検証済みの Scene と、描画側が使う導出値。`SkinDocument` に付く（serde 対象外）。
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedScene {
    pub document: Arc<SceneDocument>,
    pub stats: SceneStats,
    /// `document.textures` と同じ順の、解決済みの実ファイルパス。
    pub texture_paths: Vec<std::path::PathBuf>,
    /// この Scene を参照する `scenes[]` の定義（描画のたびに `scenes` を探さずに済むよう持つ）。
    /// `validate_scene` は既定値を入れ、`load_skin_scenes` が実際の定義へ置き換える。
    pub definition: SkinSceneDef,
    /// `document.textures` と同じ順の、スキンからの相対パス（source として読み込むときの `path`）。
    pub texture_requests: Vec<String>,
}

impl LoadedScene {
    /// 1 周のミリ秒（`scenes[].cycle`、0 なら Scene の `duration`）を、`playbackRate` で割ったもの。
    /// 時計が止まる・逆に進む定義では 0。
    pub fn cycle_ms(&self) -> i32 {
        let rate = f64::from(self.definition.playback_rate);
        if !(rate.is_finite() && rate > 0.0) {
            return 0;
        }
        let ticks_per_second = self.document.timebase.ticks_per_second;
        let cycle_ms = if self.definition.cycle > 0 {
            f64::from(self.definition.cycle)
        } else if ticks_per_second > 0 {
            self.document.duration as f64 * 1000.0 / ticks_per_second as f64
        } else {
            0.0
        };
        (cycle_ms / rate).ceil().clamp(0.0, f64::from(i32::MAX)) as i32
    }
}

/// Scene の texture を、通常の `source` として読み込むときの id。ファイルのパス（スキンからの相対）で決まるので、
/// 同じ画像を使う複数の Scene（と texture）は 1 つの source を共有し、画像は 1 回だけ読み込まれる。
pub fn scene_texture_source_id(request: &str) -> String {
    format!("{SCENE_TEXTURE_SOURCE_PREFIX}{request}")
}

/// `scene_texture_source_id` の接頭辞。
pub const SCENE_TEXTURE_SOURCE_PREFIX: &str = "bmz:scene-texture:";

/// 検証時に求める、展開後の上限値。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SceneStats {
    /// 子 clip を展開した leaf の最大数。
    pub max_commands: usize,
    /// clip の最大の入れ子の深さ（root を 1 とする）。
    pub max_depth: usize,
    /// `clipRectTrack` の最大の入れ子の深さ。
    pub max_mask_depth: usize,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SceneDocument {
    pub format_version: i32,
    #[serde(default)]
    pub canvas: SceneCanvas,
    #[serde(default)]
    pub timebase: SceneTimebase,
    #[serde(default)]
    pub duration: i64,
    #[serde(default)]
    pub textures: Vec<SceneTexture>,
    #[serde(default)]
    pub meshes: Vec<SceneMesh>,
    #[serde(default)]
    pub clips: Vec<SceneClip>,
    #[serde(default)]
    pub root_clip: String,
    /// `root_clip` の `clips` 上の位置。検証時に設定する（`.scene.json` には書けない）。
    #[serde(skip)]
    pub root_clip_index: usize,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneCanvas {
    #[serde(default)]
    pub width: f32,
    #[serde(default)]
    pub height: f32,
    #[serde(default)]
    pub origin: SceneOrigin,
}

impl Default for SceneCanvas {
    fn default() -> Self {
        Self { width: 0.0, height: 0.0, origin: SceneOrigin::BottomLeft }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SceneOrigin {
    #[default]
    BottomLeft,
    TopLeft,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SceneTimebase {
    #[serde(default = "default_ticks_per_second")]
    pub ticks_per_second: i64,
}

impl Default for SceneTimebase {
    fn default() -> Self {
        Self { ticks_per_second: default_ticks_per_second() }
    }
}

fn default_ticks_per_second() -> i64 {
    60_000
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SceneTexture {
    #[serde(default)]
    pub id: String,
    /// `.scene.json` と同じフォルダー以下の相対パス。
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub filter: SceneFilter,
    #[serde(default)]
    pub wrap_x: SceneWrap,
    #[serde(default)]
    pub wrap_y: SceneWrap,
    #[serde(default)]
    pub premultiplied_alpha: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SceneFilter {
    Nearest,
    #[default]
    Linear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SceneWrap {
    #[default]
    Clamp,
    Repeat,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneMesh {
    #[serde(default)]
    pub id: String,
    /// xyz の組。scene の pixel 単位。
    #[serde(default)]
    pub positions: Vec<f32>,
    #[serde(default)]
    pub uv: Vec<f32>,
    #[serde(default)]
    pub indices: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SceneClip {
    #[serde(default)]
    pub id: String,
    /// 0 なら document の `duration`。
    #[serde(default)]
    pub duration: i64,
    #[serde(default = "default_frames_per_second")]
    pub frames_per_second: f32,
    #[serde(default)]
    pub instances: Vec<SceneInstance>,
}

fn default_frames_per_second() -> f32 {
    60.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SceneInstanceKind {
    #[default]
    Texture,
    Mesh,
    Clip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SceneBlend {
    #[default]
    Normal,
    Add,
    Subtract,
    Multiply,
    Screen,
    Erase,
    Invert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SceneLoop {
    #[default]
    None,
    Repeat,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SceneInstance {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub depth: i32,
    #[serde(default)]
    pub kind: SceneInstanceKind,
    /// texture / mesh では texture の id、clip では子 clip の id。
    #[serde(default, rename = "ref")]
    pub reference: String,
    #[serde(default)]
    pub mesh: Option<String>,
    /// `reference` の位置（clip なら `clips`、texture / mesh なら `textures`）。検証時に設定する。
    #[serde(skip)]
    pub ref_index: usize,
    /// `mesh` の `meshes` 上の位置。検証時に設定する。
    #[serde(skip)]
    pub mesh_index: Option<usize>,
    #[serde(default)]
    pub start: i64,
    /// 省略時は clip の duration。
    #[serde(default)]
    pub end: Option<i64>,
    #[serde(default)]
    pub blend: SceneBlend,
    #[serde(default = "default_uv_rect")]
    pub uv_rect: Vec<f32>,
    #[serde(default)]
    pub transform_track: Option<SceneTransformTrack>,
    #[serde(default)]
    pub color_track: Option<SceneColorTrack>,
    #[serde(default)]
    pub camera_track: Option<SceneCameraTrack>,
    #[serde(default)]
    pub clip_rect_track: Option<SceneRectTrack>,
    #[serde(default)]
    pub start_offset: i64,
    #[serde(default = "default_instance_playback_rate")]
    pub playback_rate: f64,
    #[serde(default, rename = "loop")]
    pub loop_mode: SceneLoop,
    #[serde(default)]
    pub frame_track: Vec<SceneFrameKey>,
}

fn default_uv_rect() -> Vec<f32> {
    vec![0.0, 0.0, 1.0, 1.0]
}

fn default_instance_playback_rate() -> f64 {
    1.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SceneTransformKind {
    #[default]
    Affine2,
    Affine3,
    Trs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SceneInterpolation {
    Step,
    #[default]
    Linear,
    /// `trs` の track だけで使える（quaternion の slerp）。
    Trs,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneTransformTrack {
    #[serde(default)]
    pub kind: SceneTransformKind,
    #[serde(default)]
    pub interpolation: SceneInterpolation,
    #[serde(default)]
    pub keys: Vec<SceneTransformKey>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneTransformKey {
    #[serde(default)]
    pub t: i64,
    /// affine2（6 値）または row-major affine3（12 値）。
    #[serde(default)]
    pub value: Option<Vec<f32>>,
    #[serde(default)]
    pub translation: Option<Vec<f32>>,
    /// quaternion（x, y, z, w）。
    #[serde(default)]
    pub rotation: Option<Vec<f32>>,
    #[serde(default)]
    pub scale: Option<Vec<f32>>,
    #[serde(default)]
    pub pivot: Option<Vec<f32>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneColorTrack {
    #[serde(default)]
    pub interpolation: SceneInterpolation,
    #[serde(default)]
    pub keys: Vec<SceneColorKey>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneColorKey {
    #[serde(default)]
    pub t: i64,
    #[serde(default)]
    pub mul: Option<Vec<f32>>,
    #[serde(default)]
    pub add: Option<Vec<f32>>,
    #[serde(default)]
    pub hsl: Option<Vec<f32>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SceneProjection {
    #[default]
    Orthographic,
    Focal,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneCameraTrack {
    #[serde(default)]
    pub projection: SceneProjection,
    #[serde(default)]
    pub interpolation: SceneInterpolation,
    #[serde(default)]
    pub keys: Vec<SceneCameraKey>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SceneCameraKey {
    #[serde(default)]
    pub t: i64,
    #[serde(default)]
    pub center: Option<Vec<f32>>,
    #[serde(default)]
    pub focal_length: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneRectTrack {
    #[serde(default)]
    pub interpolation: SceneInterpolation,
    #[serde(default)]
    pub keys: Vec<SceneRectKey>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneRectKey {
    #[serde(default)]
    pub t: i64,
    /// local `[x, y, width, height]`。
    #[serde(default)]
    pub rect: Option<Vec<f32>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneFrameKey {
    #[serde(default)]
    pub t: i64,
    /// 排他的な終端。省略時は次の key、なければ instance の終端。
    #[serde(default)]
    pub end: Option<i64>,
    #[serde(default)]
    pub frame: i64,
}
