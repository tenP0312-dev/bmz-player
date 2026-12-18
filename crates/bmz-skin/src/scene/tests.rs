use super::*;
use serde_json::{Value, json};

fn base_scene() -> Value {
    json!({
        "formatVersion": 1,
        "canvas": {"width": 1920, "height": 1080, "origin": "top-left"},
        "timebase": {"ticksPerSecond": 60000},
        "duration": 150000,
        "textures": [{"id": "tex", "path": "tex.png"}],
        "meshes": [{
            "id": "quad",
            "positions": [0,0,0, 1,0,0, 1,1,0, 0,1,0],
            "uv": [0,0, 1,0, 1,1, 0,1],
            "indices": [0,1,2, 0,2,3]
        }],
        "clips": [{
            "id": "root",
            "instances": [{"id": "leaf", "kind": "texture", "ref": "tex"}]
        }],
        "rootClip": "root"
    })
}

fn validate(value: Value) -> Result<LoadedScene> {
    let document = parse_scene_json(value.to_string().as_bytes())?;
    validate_scene(document, |path| Ok((PathBuf::from(path), path.to_string())))
}

fn error_of(value: Value) -> String {
    format!("{:#}", validate(value).expect_err("scene should be rejected"))
}

#[test]
fn minimal_scene_validates_and_fills_defaults() {
    let mut value = base_scene();
    value["clips"][0]["instances"] = json!([
        {"id": "b", "kind": "mesh", "ref": "tex", "mesh": "quad", "depth": 2,
         "transformTrack": {"kind": "affine2", "keys": [
             {"t": 100, "value": [2,0,0,2,5,5]},
             {"t": 0, "value": [1,0,0,1,0,0]},
             {"t": 100, "value": [3,0,0,3,9,9]}
         ]},
         "colorTrack": {"keys": [{"t": 0, "mul": [1,0.5,1,1]}, {"t": 10, "add": [0,0,0.25,0]}]}},
        {"id": "a", "kind": "texture", "ref": "tex", "depth": 1, "end": 1000}
    ]);
    let scene = validate(value).unwrap();
    let document = &scene.document;
    assert_eq!(scene.stats, SceneStats { max_commands: 2, max_depth: 1, max_mask_depth: 0 });
    assert_eq!(scene.texture_paths, [PathBuf::from("tex.png")]);
    let instances = &document.clips[0].instances;
    // depth 昇順。
    assert_eq!(instances[0].id, "a");
    assert_eq!(instances[0].end, Some(1000));
    assert_eq!(instances[1].end, Some(150000));
    assert_eq!(document.clips[0].duration, 150000);
    // key は昇順で、同時刻は後の key が勝つ。
    let keys = &instances[1].transform_track.as_ref().unwrap().keys;
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0].t, 0);
    assert_eq!(keys[1].value.as_deref(), Some(&[3.0, 0.0, 0.0, 3.0, 9.0, 9.0][..]));
    // 省略した値は前の key から継承する。
    let colors = &instances[1].color_track.as_ref().unwrap().keys;
    assert_eq!(colors[1].mul.as_deref(), Some(&[1.0, 0.5, 1.0, 1.0][..]));
    assert_eq!(colors[1].add.as_deref(), Some(&[0.0, 0.0, 0.25, 0.0][..]));
}

#[test]
fn unknown_fields_and_values_are_load_errors() {
    let mut value = base_scene();
    value["surprise"] = json!(1);
    assert!(error_of(value).contains("surprise"));

    let mut value = base_scene();
    value["clips"][0]["instances"][0]["blend"] = json!("overlay");
    assert!(error_of(value).contains("overlay"));

    let mut value = base_scene();
    value["formatVersion"] = json!(2);
    assert!(error_of(value).contains("formatVersion"));

    // 範囲外の浮動小数（f32 で無限大）と NaN 相当は拒否する。
    let mut value = base_scene();
    value["meshes"][0]["positions"][0] = json!(1e60);
    assert!(validate(value).is_err());
    let raw = r#"{"formatVersion":1,"canvas":{"width":NaN,"height":1}}"#;
    assert!(parse_scene_json(raw.as_bytes()).is_err());
}

#[test]
fn invalid_references_and_geometry_are_rejected() {
    let mut value = base_scene();
    value["clips"][0]["instances"][0]["ref"] = json!("missing");
    assert!(error_of(value).contains("unknown id"));

    let mut value = base_scene();
    value["rootClip"] = json!("nope");
    assert!(error_of(value).contains("rootClip"));

    let mut value = base_scene();
    value["meshes"][0]["indices"][0] = json!(9);
    assert!(error_of(value).contains("indices"));

    let mut value = base_scene();
    value["clips"][0]["instances"][0]["start"] = json!(200000);
    assert!(error_of(value).contains("active interval"));

    let mut value = base_scene();
    value["clips"][0]["instances"][0]["transformTrack"] =
        json!({"kind": "affine2", "keys": [{"t": 0, "value": [1, 0, 0]}]});
    assert!(error_of(value).contains("6 values"));

    let mut value = base_scene();
    value["clips"][0]["instances"][0]["transformTrack"] =
        json!({"kind": "trs", "keys": [{"t": 0, "rotation": [0, 0, 0, 0]}]});
    assert!(error_of(value).contains("zero quaternion"));

    let mut value = base_scene();
    value["clips"][0]["instances"][0]["cameraTrack"] =
        json!({"projection": "focal", "keys": [{"t": 0, "focalLength": 0}]});
    assert!(error_of(value).contains("focalLength"));

    // 重複した instance id。
    let mut value = base_scene();
    value["clips"][0]["instances"] = json!([
        {"id": "x", "ref": "tex"}, {"id": "x", "ref": "tex"}
    ]);
    assert!(error_of(value).contains("unique"));
}

#[test]
fn clip_cycles_and_expansion_limits_are_rejected() {
    let mut value = base_scene();
    value["clips"] = json!([
        {"id": "root", "instances": [{"id": "c1", "kind": "clip", "ref": "child"}]},
        {"id": "child", "instances": [{"id": "c2", "kind": "clip", "ref": "root"}]}
    ]);
    assert!(error_of(value).contains("cycle"));

    // 入れ子の clipRectTrack は深さ 8 まで。
    let mut clips = Vec::new();
    for depth in 0..9 {
        let instance = if depth == 8 {
            json!({"id": format!("leaf{depth}"), "ref": "tex"})
        } else {
            json!({"id": format!("c{depth}"), "kind": "clip", "ref": format!("clip{}", depth + 1),
                   "clipRectTrack": {"keys": [{"t": 0, "rect": [0, 0, 10, 10]}]}})
        };
        clips.push(json!({"id": format!("clip{depth}"), "instances": [instance]}));
    }
    let mut value = base_scene();
    value["clips"] = Value::Array(clips.clone());
    value["rootClip"] = json!("clip0");
    assert_eq!(validate(value).unwrap().stats.max_mask_depth, 8);
    clips[8]["instances"][0]["clipRectTrack"] = json!({"keys": [{"t": 0, "rect": [0, 0, 1, 1]}]});
    let mut value = base_scene();
    value["clips"] = Value::Array(clips);
    value["rootClip"] = json!("clip0");
    assert!(error_of(value).contains("runtime limit"));

    // 展開後の leaf が 16384 を超える。
    let fan_out = |count: usize, prefix: &str| -> Vec<Value> {
        (0..count)
            .map(|i| json!({"id": format!("{prefix}{i}"), "kind": "clip", "ref": "inner"}))
            .collect()
    };
    let mut value = base_scene();
    value["clips"] = json!([
        {"id": "root", "instances": fan_out(200, "r")},
        {"id": "inner", "instances": (0..100).map(|i| json!({"id": format!("l{i}"), "ref": "tex"})).collect::<Vec<_>>()}
    ]);
    assert!(error_of(value).contains("too many draw commands"));
}

#[test]
fn deep_nesting_and_empty_clips_do_not_explode() {
    // 空の clip を大量に参照しても、clip ごとに 1 回だけ評価する。
    let mut value = base_scene();
    value["clips"] = json!([
        {"id": "root", "instances": (0..8000).map(|i| json!({"id": format!("a{i}"), "kind": "clip", "ref": "mid"})).collect::<Vec<_>>()},
        {"id": "mid", "instances": (0..8000).map(|i| json!({"id": format!("b{i}"), "kind": "clip", "ref": "empty"})).collect::<Vec<_>>()},
        {"id": "empty"}
    ]);
    assert!(error_of(value).contains("drawable leaf"));
}

#[test]
fn texture_paths_stay_inside_the_scene_directory() {
    assert_eq!(join_inside("scene", "a/b.png").unwrap(), "scene/a/b.png");
    assert_eq!(join_inside("scene", "a/../b.png").unwrap(), "scene/b.png");
    assert_eq!(join_inside("", "tex.png").unwrap(), "tex.png");
    assert!(join_inside("scene", "../x.png").is_err());
    assert!(join_inside("scene", "/etc/passwd").is_err());
    assert!(join_inside("scene", "a/../../x.png").is_err());
    assert_eq!(parent_request("scene/play.scene.json"), "scene");
    assert_eq!(parent_request("play.scene.json"), "");
}

fn skin_document(scenes: Value, destination: Value, extra: Value) -> SkinDocument {
    let mut value = json!({"type": 0, "scenes": scenes, "destination": destination});
    value.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    SkinDocument::from_json_value(&value).unwrap()
}

#[test]
fn failed_scenes_disable_only_their_destinations() {
    let dir = crate::tests::TestDir::created("bmz-skin-scenes");
    std::fs::create_dir_all(dir.join("scene")).unwrap();
    std::fs::write(dir.join("skin.json"), "{}").unwrap();
    std::fs::write(dir.join("scene/tex.png"), b"png").unwrap();
    std::fs::write(dir.join("scene/ok.scene.json"), base_scene().to_string()).unwrap();
    let mut escaping = base_scene();
    escaping["textures"][0]["path"] = json!("../outside.png");
    std::fs::write(dir.join("scene/escape.scene.json"), escaping.to_string()).unwrap();
    let mut unknown = base_scene();
    unknown["extra"] = json!(true);
    std::fs::write(dir.join("scene/unknown.scene.json"), unknown.to_string()).unwrap();
    std::fs::write(dir.join("outside.png"), b"png").unwrap();

    let context = SkinPathContext::for_entry(&dir.join("skin.json")).unwrap();
    let mut document = skin_document(
        json!([
            {"id": "ok", "path": "scene/ok.scene.json", "timer": 41, "cycle": 2500, "playbackRate": 2.0, "loop": false},
            {"id": "escape", "path": "scene/escape.scene.json"},
            {"id": "unknown", "path": "scene/unknown.scene.json"},
            {"id": "missing", "path": "scene/none.scene.json"},
            {"id": "frame", "path": "scene/ok.scene.json"},
            {"id": "badrate", "path": "scene/ok.scene.json", "playbackRate": 0},
            {"id": "dup", "path": "scene/ok.scene.json"},
            {"id": "dup", "path": "scene/ok.scene.json"},
            {"id": "../traversal", "path": "../skin.json"},
        ]),
        json!([
            {"id": "ok", "dst": [{"x": 0, "y": 0, "w": 1, "h": 1}]},
            {"id": "escape", "dst": [{"x": 0, "y": 0, "w": 1, "h": 1}]},
            {"id": "unknown", "dst": [{"x": 0, "y": 0, "w": 1, "h": 1}]},
            {"id": "missing", "dst": [{"x": 0, "y": 0, "w": 1, "h": 1}]},
            {"id": "frame", "dst": [{"x": 0, "y": 0, "w": 1, "h": 1}]},
            {"id": "badrate", "dst": [{"x": 0, "y": 0, "w": 1, "h": 1}]},
            {"id": "dup", "dst": [{"x": 0, "y": 0, "w": 1, "h": 1}]},
            {"id": "../traversal", "dst": [{"x": 0, "y": 0, "w": 1, "h": 1}]},
            {"id": "plain", "dst": [{"x": 0, "y": 0, "w": 1, "h": 1}]},
        ]),
        // `frame` は通常の image と id が衝突する。
        json!({"image": [{"id": "frame", "src": "1", "x": 0, "y": 0, "w": 1, "h": 1}]}),
    );
    let ok = &document.scenes[0];
    assert_eq!(
        (ok.timer, ok.cycle, ok.playback_rate, ok.loop_playback),
        (Some(41), 2500, 2.0, false)
    );

    let warnings = load_skin_scenes(&mut document, &context);
    let messages: Vec<&str> = warnings.iter().map(|w| w.message.as_str()).collect();
    let remaining: Vec<&str> = document
        .destination
        .iter()
        .filter_map(|entry| match entry {
            DestinationListEntry::Single(d) => Some(d.id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(remaining, ["ok", "plain"], "warnings: {messages:#?}");
    assert_eq!(document.loaded_scenes.keys().collect::<Vec<_>>(), ["ok"]);
    let loaded = &document.loaded_scenes["ok"];
    assert!(loaded.texture_paths[0].ends_with("scene/tex.png"));
    assert_eq!(loaded.texture_requests, ["scene/tex.png"]);
    for expected in [
        "escape",
        "unknown",
        "missing",
        "duplicate skin resource id: frame",
        "badrate",
        "duplicate skin resource id: dup",
        "../traversal",
    ] {
        assert!(
            messages.iter().any(|m| m.contains(expected)),
            "no warning for {expected}: {messages:#?}"
        );
    }
}

#[test]
fn scenes_that_share_a_file_are_loaded_once() {
    let dir = crate::tests::TestDir::created("bmz-skin-scenes-shared");
    std::fs::write(dir.join("skin.json"), "{}").unwrap();
    std::fs::write(dir.join("tex.png"), b"png").unwrap();
    std::fs::write(dir.join("shared.scene.json"), base_scene().to_string()).unwrap();
    let mut broken = base_scene();
    broken["rootClip"] = json!("missing");
    std::fs::write(dir.join("broken.scene.json"), broken.to_string()).unwrap();
    let context = SkinPathContext::for_entry(&dir.join("skin.json")).unwrap();
    let mut document = skin_document(
        json!([
            {"id": "a", "path": "shared.scene.json", "cycle": 100},
            {"id": "b", "path": "shared.scene.json", "cycle": 200, "playbackRate": 2.0},
            {"id": "x", "path": "broken.scene.json"},
            {"id": "y", "path": "broken.scene.json"},
        ]),
        json!([
            {"id": "a", "dst": [{"x": 0, "y": 0, "w": 1, "h": 1}]},
            {"id": "b", "dst": [{"x": 0, "y": 0, "w": 1, "h": 1}]},
            {"id": "x", "dst": [{"x": 0, "y": 0, "w": 1, "h": 1}]},
        ]),
        json!({}),
    );
    // Scene の定義（cycle など）は id ごとに別で、parse 済みの document だけを共有する。
    let warnings = load_skin_scenes(&mut document, &context);
    let a = &document.loaded_scenes["a"];
    let b = &document.loaded_scenes["b"];
    assert!(Arc::ptr_eq(&a.document, &b.document));
    assert_eq!(
        (a.definition.cycle, b.definition.cycle, b.definition.playback_rate),
        (100, 200, 2.0)
    );
    assert_eq!(a.definition.id, "a");
    assert_eq!(b.definition.id, "b");
    // 壊れたファイルは、参照する全ての Scene が失敗する（警告は Scene ごと）。
    assert_eq!(document.loaded_scenes.len(), 2);
    assert_eq!(warnings.iter().filter(|w| w.message.contains("rootClip")).count(), 2);
}
