//! Arena oraja 互換 Skin Scene v1 の読み込みと検証。
//!
//! `scenes[]` が参照する `.scene.json` を `SkinPathContext` の許可範囲内で読み、
//! 未知のフィールド・NaN・不正な参照・上限超過をエラーにする。検証した Scene は
//! 描画側が使いやすいよう正規化する（key の昇順・重複の解消・省略値の補完）。
//! 描画（GPU）は `bmz-render` の責務で、ここには持ち込まない。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail, ensure};
use bmz_skin_document::{
    DestinationListEntry, LoadedScene, SceneBlend, SceneCameraKey, SceneColorKey, SceneDocument,
    SceneInstanceKind, SceneInterpolation, SceneProjection, SceneRectKey, SceneStats,
    SceneTransformKey, SceneTransformKind, SkinDocument,
};

use crate::{SkinLoadWarning, SkinPathContext};

pub const MAX_TEXTURES: usize = 512;
pub const MAX_MESHES: usize = 2048;
pub const MAX_CLIPS: usize = 1024;
pub const MAX_INSTANCES: usize = 16_384;
pub const MAX_KEYS: usize = 1_000_000;
pub const MAX_VERTICES: usize = 1_000_000;
pub const MAX_MESH_VERTICES: usize = 65_532;
pub const MAX_MESH_INDICES: usize = 196_596;
pub const MAX_RECURSION: usize = 64;
pub const MAX_MASK_DEPTH: usize = 8;
/// `.scene.json` 1 ファイルの上限（実スキンで約 11 MB）。
pub const MAX_SCENE_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// `.scene.json` の本文を読み、未知のフィールドをエラーにして parse する。
pub fn parse_scene_json(bytes: &[u8]) -> Result<SceneDocument> {
    serde_json::from_slice(bytes).map_err(|error| anyhow!("invalid scene JSON: {error}"))
}

/// Scene を検証して正規化する。`resolve_texture` は texture の `path` を実ファイルへ解決する。
pub fn validate_scene(
    mut document: SceneDocument,
    mut resolve_texture: impl FnMut(&str) -> Result<(PathBuf, String)>,
) -> Result<LoadedScene> {
    ensure!(
        document.format_version == 1,
        "formatVersion: unsupported version {}",
        document.format_version
    );
    let canvas = &document.canvas;
    ensure!(
        canvas.width.is_finite()
            && canvas.width > 0.0
            && canvas.height.is_finite()
            && canvas.height > 0.0,
        "canvas: width and height must be finite and positive"
    );
    ensure!(document.timebase.ticks_per_second > 0, "timebase.ticksPerSecond: must be positive");
    ensure!(document.duration > 0, "duration: must be positive");
    ensure!(
        document.textures.len() <= MAX_TEXTURES
            && document.meshes.len() <= MAX_MESHES
            && document.clips.len() <= MAX_CLIPS,
        "resources: resource count exceeds the scene limit"
    );

    let mut texture_ids = HashMap::with_capacity(document.textures.len());
    let mut texture_paths = Vec::with_capacity(document.textures.len());
    let mut texture_requests = Vec::with_capacity(document.textures.len());
    for (index, texture) in document.textures.iter().enumerate() {
        let field = format!("textures[{index}]");
        require_id(&texture.id, &mut texture_ids, index, &field)?;
        ensure!(!texture.path.trim().is_empty(), "{field}.path: is required");
        let (path, request) = resolve_texture(&texture.path)
            .with_context(|| format!("{field}.path: {}", texture.path))?;
        texture_paths.push(path);
        texture_requests.push(request);
    }

    let mut mesh_ids = HashMap::with_capacity(document.meshes.len());
    let mut vertex_total = 0usize;
    for (index, mesh) in document.meshes.iter().enumerate() {
        let field = format!("meshes[{index}]");
        require_id(&mesh.id, &mut mesh_ids, index, &field)?;
        ensure!(
            !mesh.positions.is_empty() && mesh.positions.len() % 3 == 0,
            "{field}.positions: must contain xyz triples"
        );
        let vertices = mesh.positions.len() / 3;
        vertex_total += vertices;
        ensure!(
            vertices <= MAX_MESH_VERTICES
                && vertex_total <= MAX_VERTICES
                && mesh.uv.len() == vertices * 2,
            "{field}: vertex limit exceeded or UV count does not match"
        );
        ensure!(
            !mesh.indices.is_empty()
                && mesh.indices.len() % 3 == 0
                && mesh.indices.len() <= MAX_MESH_INDICES,
            "{field}.indices: must contain triangles"
        );
        require_all_finite(&mesh.positions, &format!("{field}.positions"))?;
        require_all_finite(&mesh.uv, &format!("{field}.uv"))?;
        for (i, &value) in mesh.indices.iter().enumerate() {
            ensure!(
                value >= 0 && (value as usize) < vertices,
                "{field}.indices[{i}]: is outside the vertex range"
            );
        }
    }

    let mut clip_ids = HashMap::with_capacity(document.clips.len());
    for (index, clip) in document.clips.iter().enumerate() {
        require_id(&clip.id, &mut clip_ids, index, &format!("clips[{index}]"))?;
    }
    document.root_clip_index = *clip_ids
        .get(document.root_clip.as_str())
        .ok_or_else(|| anyhow!("rootClip: does not reference a clip"))?;

    let scene_duration = document.duration;
    let mut instance_ids: HashSet<String> = HashSet::new();
    let mut instance_total = 0usize;
    let mut key_total = 0usize;
    for (clip_index, clip) in document.clips.iter_mut().enumerate() {
        let field = format!("clips[{clip_index}]");
        ensure!(clip.duration >= 0, "{field}.duration: cannot be negative");
        if clip.duration == 0 {
            clip.duration = scene_duration;
        }
        ensure!(
            clip.frames_per_second.is_finite() && clip.frames_per_second > 0.0,
            "{field}: has invalid duration or frame rate"
        );
        instance_total += clip.instances.len();
        ensure!(instance_total <= MAX_INSTANCES, "clips: instance count exceeds {MAX_INSTANCES}");
        let clip_duration = clip.duration;
        for (index, instance) in clip.instances.iter_mut().enumerate() {
            let field = format!("clips[{clip_index}].instances[{index}]");
            ensure!(
                !instance.id.trim().is_empty() && instance_ids.insert(instance.id.clone()),
                "{field}.id: must be globally unique and non-empty"
            );
            let target = match instance.kind {
                SceneInstanceKind::Clip => &clip_ids,
                SceneInstanceKind::Texture | SceneInstanceKind::Mesh => &texture_ids,
            };
            instance.ref_index = *target.get(instance.reference.as_str()).ok_or_else(|| {
                anyhow!("{field}.ref: references an unknown id: {}", instance.reference)
            })?;
            instance.mesh_index =
                match &instance.mesh {
                    Some(mesh) => Some(*mesh_ids.get(mesh.as_str()).ok_or_else(|| {
                        anyhow!("{field}.mesh: references an unknown id: {mesh}")
                    })?),
                    None => None,
                };
            ensure!(
                instance.kind != SceneInstanceKind::Mesh || instance.mesh.is_some(),
                "{field}.mesh: is required for a mesh instance"
            );
            let end = *instance.end.get_or_insert(clip_duration);
            ensure!(
                instance.start >= 0 && end > instance.start && end <= clip_duration,
                "{field}: active interval must satisfy 0 <= start < end <= clip duration"
            );
            ensure!(
                instance.playback_rate.is_finite() && instance.playback_rate > 0.0,
                "{field}.playbackRate: must be finite and positive"
            );
            ensure!(instance.uv_rect.len() == 4, "{field}.uvRect: must contain 4 values");
            require_all_finite(&instance.uv_rect, &format!("{field}.uvRect"))?;
            let _: SceneBlend = instance.blend;
            key_total += normalize_transform(
                instance.transform_track.as_mut(),
                clip_duration,
                &format!("{field}.transformTrack"),
            )?;
            key_total += normalize_color(
                instance.color_track.as_mut(),
                clip_duration,
                &format!("{field}.colorTrack"),
            )?;
            key_total += normalize_camera(
                instance.camera_track.as_mut(),
                clip_duration,
                &format!("{field}.cameraTrack"),
            )?;
            key_total += normalize_rect(
                instance.clip_rect_track.as_mut(),
                clip_duration,
                &format!("{field}.clipRectTrack"),
            )?;
            key_total += normalize_frames(instance, end, &format!("{field}.frameTrack"))?;
            ensure!(key_total <= MAX_KEYS, "clips: key count exceeds {MAX_KEYS}");
        }
        // depth の昇順、同値は記載順（安定ソート）。
        clip.instances.sort_by_key(|instance| instance.depth);
    }

    let stats = expanded_stats(&document, &clip_ids)?;
    ensure!(stats.max_commands > 0, "rootClip: does not contain a drawable leaf");
    ensure!(
        stats.max_commands <= MAX_INSTANCES
            && stats.max_depth <= MAX_RECURSION
            && stats.max_mask_depth <= MAX_MASK_DEPTH,
        "rootClip: expanded scene exceeds a runtime limit"
    );
    Ok(LoadedScene {
        document: Arc::new(document),
        stats,
        texture_paths,
        definition: Default::default(),
        texture_requests,
    })
}

fn require_id(id: &str, ids: &mut HashMap<String, usize>, index: usize, field: &str) -> Result<()> {
    ensure!(
        !id.trim().is_empty() && ids.insert(id.to_string(), index).is_none(),
        "{field}.id: must be unique and non-empty"
    );
    Ok(())
}

fn require_all_finite(values: &[f32], field: &str) -> Result<()> {
    for (index, value) in values.iter().enumerate() {
        ensure!(value.is_finite(), "{field}[{index}]: must be finite");
    }
    Ok(())
}

/// `values` を長さ付きで取り出す。省略は `previous` を継承し、無ければエラー。
fn vector(
    value: &Option<Vec<f32>>,
    length: usize,
    field: &str,
    previous: Option<&[f32]>,
) -> Result<Vec<f32>> {
    let result = match (value, previous) {
        (Some(value), _) => value.clone(),
        (None, Some(previous)) => previous.to_vec(),
        (None, None) => bail!("{field}: is required"),
    };
    ensure!(result.len() == length, "{field}: must contain {length} values");
    require_all_finite(&result, field)?;
    Ok(result)
}

/// 時刻の昇順に並べ、同じ時刻は後の key が勝つ。負の時刻・clip 終端を超える時刻はエラー。
fn sort_unique<T>(
    keys: &mut Vec<T>,
    time: impl Fn(&T) -> i64,
    duration: i64,
    field: &str,
) -> Result<()> {
    ensure!(keys.len() <= MAX_KEYS, "{field}: contains too many keys");
    keys.sort_by_key(|key| time(key));
    let mut unique: Vec<T> = Vec::with_capacity(keys.len());
    for key in keys.drain(..) {
        let t = time(&key);
        ensure!(t >= 0, "{field}: contains a negative time");
        ensure!(t <= duration, "{field}: contains a key beyond the clip duration");
        if unique.last().is_some_and(|last| time(last) == t) {
            tracing::debug!(field, time = t, "duplicate scene key time; the last key wins");
            unique.pop();
        }
        unique.push(key);
    }
    *keys = unique;
    Ok(())
}

fn normalize_transform(
    track: Option<&mut bmz_skin_document::SceneTransformTrack>,
    duration: i64,
    field: &str,
) -> Result<usize> {
    let Some(track) = track else { return Ok(0) };
    if track.keys.is_empty() {
        return Ok(0);
    }
    let trs = track.kind == SceneTransformKind::Trs;
    ensure!(
        track.interpolation != SceneInterpolation::Trs || trs,
        "{field}.interpolation: trs is valid only for a trs track"
    );
    sort_unique(&mut track.keys, |key: &SceneTransformKey| key.t, duration, field)?;
    let mut translation = vec![0.0, 0.0, 0.0];
    let mut rotation = vec![0.0, 0.0, 0.0, 1.0];
    let mut scale = vec![1.0, 1.0, 1.0];
    let mut pivot = vec![0.0, 0.0, 0.0];
    let mut value: Option<Vec<f32>> = None;
    let length = if track.kind == SceneTransformKind::Affine2 { 6 } else { 12 };
    for key in &mut track.keys {
        if trs {
            translation = vector(
                &key.translation,
                3,
                &format!("{field}.keys.translation"),
                Some(&translation),
            )?;
            rotation =
                vector(&key.rotation, 4, &format!("{field}.keys.rotation"), Some(&rotation))?;
            let norm = rotation.iter().map(|v| v * v).sum::<f32>().sqrt();
            ensure!(norm >= 0.000_001, "{field}.keys.rotation: cannot be a zero quaternion");
            rotation.iter_mut().for_each(|v| *v /= norm);
            scale = vector(&key.scale, 3, &format!("{field}.keys.scale"), Some(&scale))?;
            key.translation = Some(translation.clone());
            key.rotation = Some(rotation.clone());
            key.scale = Some(scale.clone());
        } else {
            let default: Vec<f32> = if length == 6 {
                vec![1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
            } else {
                vec![1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]
            };
            let previous = value.as_deref().unwrap_or(&default);
            let next = vector(&key.value, length, &format!("{field}.keys.value"), Some(previous))?;
            key.value = Some(next.clone());
            value = Some(next);
        }
        pivot = vector(&key.pivot, 3, &format!("{field}.keys.pivot"), Some(&pivot))?;
        key.pivot = Some(pivot.clone());
    }
    Ok(track.keys.len())
}

fn normalize_color(
    track: Option<&mut bmz_skin_document::SceneColorTrack>,
    duration: i64,
    field: &str,
) -> Result<usize> {
    let Some(track) = track else { return Ok(0) };
    ensure!(
        track.interpolation != SceneInterpolation::Trs,
        "{field}.interpolation: trs is valid only for a trs track"
    );
    if track.keys.is_empty() {
        return Ok(0);
    }
    sort_unique(&mut track.keys, |key: &SceneColorKey| key.t, duration, field)?;
    let (mut mul, mut add, mut hsl) =
        (vec![1.0, 1.0, 1.0, 1.0], vec![0.0, 0.0, 0.0, 0.0], vec![0.0, 0.0, 0.0]);
    for key in &mut track.keys {
        mul = vector(&key.mul, 4, &format!("{field}.keys.mul"), Some(&mul))?;
        add = vector(&key.add, 4, &format!("{field}.keys.add"), Some(&add))?;
        hsl = vector(&key.hsl, 3, &format!("{field}.keys.hsl"), Some(&hsl))?;
        key.mul = Some(mul.clone());
        key.add = Some(add.clone());
        key.hsl = Some(hsl.clone());
    }
    Ok(track.keys.len())
}

fn normalize_camera(
    track: Option<&mut bmz_skin_document::SceneCameraTrack>,
    duration: i64,
    field: &str,
) -> Result<usize> {
    let Some(track) = track else { return Ok(0) };
    ensure!(
        track.interpolation != SceneInterpolation::Trs,
        "{field}.interpolation: trs is valid only for a trs track"
    );
    if track.keys.is_empty() {
        return Ok(0);
    }
    sort_unique(&mut track.keys, |key: &SceneCameraKey| key.t, duration, field)?;
    let mut center = vec![0.0, 0.0, -1.0];
    let mut focal = 1.0f32;
    for key in &mut track.keys {
        center = vector(&key.center, 3, &format!("{field}.keys.center"), Some(&center))?;
        focal = key.focal_length.unwrap_or(focal);
        ensure!(focal.is_finite(), "{field}.keys.focalLength: must be finite");
        ensure!(
            track.projection != SceneProjection::Focal || focal > 0.0,
            "{field}.keys.focalLength: must be positive for focal projection"
        );
        key.center = Some(center.clone());
        key.focal_length = Some(focal);
    }
    Ok(track.keys.len())
}

fn normalize_rect(
    track: Option<&mut bmz_skin_document::SceneRectTrack>,
    duration: i64,
    field: &str,
) -> Result<usize> {
    let Some(track) = track else { return Ok(0) };
    ensure!(
        track.interpolation != SceneInterpolation::Trs,
        "{field}.interpolation: trs is valid only for a trs track"
    );
    if track.keys.is_empty() {
        return Ok(0);
    }
    sort_unique(&mut track.keys, |key: &SceneRectKey| key.t, duration, field)?;
    let mut rect: Option<Vec<f32>> = None;
    for key in &mut track.keys {
        let next = vector(&key.rect, 4, &format!("{field}.keys.rect"), rect.as_deref())?;
        ensure!(
            next[2] >= 0.0 && next[3] >= 0.0,
            "{field}.keys.rect: width and height cannot be negative"
        );
        key.rect = Some(next.clone());
        rect = Some(next);
    }
    Ok(track.keys.len())
}

fn normalize_frames(
    instance: &mut bmz_skin_document::SceneInstance,
    instance_end: i64,
    field: &str,
) -> Result<usize> {
    if instance.frame_track.is_empty() {
        return Ok(0);
    }
    sort_unique(&mut instance.frame_track, |key| key.t, instance_end, field)?;
    let times: Vec<i64> = instance.frame_track.iter().map(|key| key.t).collect();
    for (index, key) in instance.frame_track.iter_mut().enumerate() {
        let end = key.end.unwrap_or_else(|| times.get(index + 1).copied().unwrap_or(instance_end));
        ensure!(
            key.t >= instance.start && end > key.t && end <= instance_end && key.frame >= 0,
            "{field}: contains an invalid active interval or frame"
        );
        key.end = Some(end);
    }
    Ok(instance.frame_track.len())
}

/// 循環と深さを検査し、子 clip を展開した上限値を求める（clip ごとに 1 回だけ計算する）。
fn expanded_stats(
    document: &SceneDocument,
    clip_ids: &HashMap<String, usize>,
) -> Result<SceneStats> {
    #[derive(Clone, Copy)]
    struct Memo {
        commands: usize,
        depth: usize,
        masks: usize,
    }
    fn visit(
        clip: usize,
        document: &SceneDocument,
        clip_ids: &HashMap<String, usize>,
        state: &mut [u8],
        memo: &mut [Option<Memo>],
        nesting: usize,
    ) -> Result<Memo> {
        ensure!(
            nesting <= MAX_RECURSION && state[clip] != 1,
            "clips: contains a reference cycle or excessive nesting"
        );
        if let Some(memo) = memo[clip] {
            return Ok(memo);
        }
        state[clip] = 1;
        let mut result = Memo { commands: 0, depth: 1, masks: 0 };
        for instance in &document.clips[clip].instances {
            let own_mask = usize::from(instance.clip_rect_track.is_some());
            if instance.kind == SceneInstanceKind::Clip {
                let child = clip_ids[instance.reference.as_str()];
                let child = visit(child, document, clip_ids, state, memo, nesting + 1)?;
                result.commands = result.commands.saturating_add(child.commands);
                result.depth = result.depth.max(child.depth + 1);
                result.masks = result.masks.max(own_mask + child.masks);
            } else {
                result.commands = result.commands.saturating_add(1);
                result.masks = result.masks.max(own_mask);
            }
            ensure!(result.commands <= MAX_INSTANCES, "clips: expands to too many draw commands");
        }
        state[clip] = 2;
        memo[clip] = Some(result);
        Ok(result)
    }
    let root = clip_ids[document.root_clip.as_str()];
    let mut state = vec![0u8; document.clips.len()];
    let mut memo = vec![None; document.clips.len()];
    // root から届かない clip の循環も検出する。
    for clip in 0..document.clips.len() {
        if state[clip] == 0 {
            visit(clip, document, clip_ids, &mut state, &mut memo, 0)?;
        }
    }
    let root = memo[root].ok_or_else(|| anyhow!("rootClip: was not evaluated"))?;
    Ok(SceneStats {
        max_commands: root.commands,
        max_depth: root.depth,
        max_mask_depth: root.masks,
    })
}

/// `request`（スキン基準の相対パス）の親フォルダーを返す。空なら空文字列。
fn parent_request(request: &str) -> String {
    let normalized = request.replace('\\', "/");
    match normalized.rsplit_once('/') {
        Some((parent, _)) => parent.to_string(),
        None => String::new(),
    }
}

/// `base` の下の相対 `path` を、`base` から出ないよう字句的に結合する。
fn join_inside(base: &str, path: &str) -> Result<String> {
    let path = path.replace('\\', "/");
    ensure!(!path.starts_with('/') && !Path::new(&path).has_root(), "escapes the scene directory");
    let mut parts: Vec<String> =
        base.split('/').filter(|p| !p.is_empty() && *p != ".").map(str::to_string).collect();
    let floor = parts.len();
    for component in Path::new(&path).components() {
        match component {
            Component::Normal(name) => parts.push(name.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir => {
                ensure!(parts.len() > floor, "escapes the scene directory");
                parts.pop();
            }
            Component::Prefix(_) | Component::RootDir => bail!("escapes the scene directory"),
        }
    }
    Ok(parts.join("/"))
}

/// スキンの `scenes[]` を読み込んで検証し、`document.loaded_scenes` へ入れる。
///
/// 読み込みに失敗した Scene、id が他の resource と重複した Scene は、その Scene を使う
/// destination だけを取り除く（同名の画像などへ暗黙に fallback しない）。
pub fn load_skin_scenes(
    document: &mut SkinDocument,
    path_context: &SkinPathContext,
) -> Vec<SkinLoadWarning> {
    let mut warnings = Vec::new();
    document.loaded_scenes.clear();
    if document.scenes.is_empty() {
        return warnings;
    }
    let ordinary = ordinary_ids(document);
    let mut claimed: BTreeSet<String> = BTreeSet::new();
    let mut blocked: BTreeSet<String> = BTreeSet::new();
    let mut accepted: BTreeMap<String, usize> = BTreeMap::new();
    for (index, scene) in document.scenes.iter().enumerate() {
        if scene.id.trim().is_empty() {
            warnings.push(warn(format!("ignoring a scene at $.scenes[{index}] with a missing id")));
            continue;
        }
        claimed.insert(scene.id.clone());
        if scene.path.trim().is_empty() {
            warnings.push(warn(format!("skin scene {} has a missing path", scene.id)));
            accepted.remove(&scene.id);
            blocked.insert(scene.id.clone());
        } else if ordinary.contains(&scene.id)
            || blocked.contains(&scene.id)
            || accepted.insert(scene.id.clone(), index).is_some()
        {
            warnings.push(warn(format!("ignoring duplicate skin resource id: {}", scene.id)));
            accepted.remove(&scene.id);
            blocked.insert(scene.id.clone());
        }
    }
    let mut loaded = BTreeMap::new();
    // 同じファイルを参照する Scene（実スキンでは 100 件ほどが 40 ファイルほどを共有する）は、
    // 1 回だけ読み込んで検証し、結果（`Arc` の document）を共有する。失敗も共有する。
    let mut files: HashMap<&str, std::result::Result<LoadedScene, String>> = HashMap::new();
    for (id, index) in &accepted {
        let definition = &document.scenes[*index];
        let result = definition_valid(definition).and_then(|()| {
            files
                .entry(definition.path.as_str())
                .or_insert_with(|| {
                    load_scene_file(&definition.path, path_context)
                        .map_err(|error| format!("{error:#}"))
                })
                .clone()
                .map_err(|error| anyhow!(error))
        });
        match result {
            Ok(mut scene) => {
                scene.definition = definition.clone();
                loaded.insert(id.clone(), scene);
            }
            Err(error) => {
                warnings.push(warn(format!(
                    "failed to load skin scene {id} from {}: {error:#}",
                    definition.path
                )));
                blocked.insert(id.clone());
            }
        }
    }
    // 無効な Scene を使う destination だけを取り除く。
    let disabled: BTreeSet<&str> =
        claimed.iter().filter(|id| !loaded.contains_key(id.as_str())).map(String::as_str).collect();
    if !disabled.is_empty() {
        document.destination.retain_mut(|entry| match entry {
            DestinationListEntry::Single(destination) => {
                !disabled.contains(destination.id.as_str())
            }
            DestinationListEntry::Conditional { destinations, .. } => {
                destinations.retain(|destination| !disabled.contains(destination.id.as_str()));
                true
            }
        });
    }
    document.loaded_scenes = loaded;
    warnings
}

fn definition_valid(definition: &bmz_skin_document::SkinSceneDef) -> Result<()> {
    ensure!(
        definition.playback_rate.is_finite() && definition.playback_rate > 0.0,
        "playbackRate must be finite and positive"
    );
    ensure!(definition.cycle >= 0, "cycle cannot be negative");
    Ok(())
}

fn load_scene_file(path: &str, path_context: &SkinPathContext) -> Result<LoadedScene> {
    ensure!(
        path.to_ascii_lowercase().ends_with(".json"),
        "a scene file must be a .scene.json document"
    );
    let file = path_context.resolve_file(path)?;
    let size = std::fs::metadata(&file)?.len();
    ensure!(size <= MAX_SCENE_FILE_BYTES, "scene file is larger than {MAX_SCENE_FILE_BYTES} bytes");
    let bytes =
        std::fs::read(&file).with_context(|| format!("failed to read {}", file.display()))?;
    let document = parse_scene_json(&bytes)?;
    drop(bytes);
    let base = parent_request(path);
    validate_scene(document, |texture| {
        let request = join_inside(&base, texture)?;
        let path = path_context.resolve_asset(&request)?;
        Ok((path, request))
    })
}

fn warn(message: String) -> SkinLoadWarning {
    SkinLoadWarning { message }
}

fn ordinary_ids(document: &SkinDocument) -> HashSet<String> {
    let mut ids = HashSet::new();
    macro_rules! collect {
        ($($field:ident),* $(,)?) => {
            $(ids.extend(document.$field.iter().map(|item| item.id.clone()));)*
        };
    }
    collect!(
        source,
        font,
        image,
        imageset,
        value,
        floatvalue,
        text,
        slider,
        graph,
        gaugegraph,
        judgegraph,
        bpmgraph,
        radargraph,
        hiterror_visualizer,
        timingvisualizer,
        timingdistributiongraph,
        hidden_cover,
        lift_cover,
        judge,
        pmchara,
        camera,
    );
    ids.remove("");
    ids
}

#[cfg(test)]
mod tests;
