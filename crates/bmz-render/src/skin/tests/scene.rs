use super::*;

fn scene_document(scene_timer: i32) -> SkinDocument {
    let mut document: SkinDocument = serde_json::from_value(serde_json::json!({
        "w": 1000, "h": 500,
        "scenes": [{"id": "s", "path": "s.scene.json", "timer": scene_timer, "loop": false}],
        "destination": [{"id": "s", "dst": [{"x": 0, "y": 0, "w": 200, "h": 100}]}]
    }))
    .unwrap();
    let scene: SceneDocument = serde_json::from_value(serde_json::json!({
        "formatVersion": 1,
        "canvas": {"width": 20, "height": 10, "origin": "top-left"},
        "timebase": {"ticksPerSecond": 1000},
        "duration": 1000,
        "textures": [{"id": "t", "path": "t.png"}],
        "clips": [{"id": "root", "instances": [
            {"id": "a", "ref": "t", "transformTrack": {"keys": [
                {"t": 0, "value": [10,0,0,10,0,0]}, {"t": 1000, "value": [10,0,0,10,100,0]}]}}
        ]}],
        "rootClip": "root"
    }))
    .unwrap();
    let loaded =
        bmz_skin::validate_scene(scene, |path| Ok((path.into(), path.to_string()))).unwrap();
    let mut loaded = loaded;
    loaded.definition = document.scenes[0].clone();
    document.loaded_scenes.insert("s".to_owned(), loaded);
    document
}

fn scene_sources() -> HashMap<String, SkinDocumentTexture> {
    HashMap::from([(
        "bmz:scene-texture:t.png".to_owned(),
        SkinDocumentTexture {
            source_id: "bmz:scene-texture:t.png".to_owned(),
            texture: SkinTextureId(77),
            source_size: SkinImageSize { width: 8.0, height: 8.0 },
        },
    )])
}

fn mesh_x_range(items: &[SkinRenderItem]) -> (f32, f32) {
    let SkinRenderItem::Mesh { vertices, range, .. } = &items[0] else {
        panic!("expected a mesh: {items:?}")
    };
    let xs = vertices.run(range).iter().map(|v| v.position[0]);
    (xs.clone().fold(f32::MAX, f32::min), xs.fold(f32::MIN, f32::max))
}

#[test]
fn a_scene_destination_draws_one_mesh_object_at_the_destination_rect() {
    let document = scene_document(0);
    let state = SkinDrawState { elapsed_ms: 500, ..SkinDrawState::default() };
    let items = document.static_render_items(&scene_sources(), &state, &SkinTextState::default());
    assert_eq!(items.len(), 1, "{items:?}");
    // tick 500: 10 canvas px 幅の quad が x = 50 まで進む。canvas 20px → destination 200px（x10）。
    let (min, max) = mesh_x_range(&items);
    assert!((min - 0.5).abs() < 1e-4 && (max - 0.6).abs() < 1e-4, "{min} {max}");

    let mut commands = Vec::new();
    append_skin_render_items(&mut commands, &items);
    let [crate::plan::DrawCommand::Mesh { texture, range, .. }] = commands.as_slice() else {
        panic!("expected one mesh command: {commands:?}");
    };
    assert_eq!((texture.0, range.len()), (77, 6));
}

#[test]
fn a_scene_timer_that_is_off_hides_the_scene_and_a_running_timer_drives_the_clock() {
    // timer 40 (READY) は OFF の間は描かない。ON なら、その開始からの経過で進む。
    let document = scene_document(40);
    let sources = scene_sources();
    let mut state = SkinDrawState { elapsed_ms: 900, ..SkinDrawState::default() };
    assert!(document.static_render_items(&sources, &state, &SkinTextState::default()).is_empty());
    state.ready_timer_ms = Some(250);
    let items = document.static_render_items(&sources, &state, &SkinTextState::default());
    let (min, _) = mesh_x_range(&items);
    assert!((min - 0.25).abs() < 1e-4, "{min}");
}

#[test]
fn a_scene_without_loaded_textures_or_a_loaded_document_draws_nothing() {
    let document = scene_document(0);
    let state = SkinDrawState::default();
    assert!(
        document.static_render_items(&HashMap::new(), &state, &SkinTextState::default()).is_empty()
    );
    let mut document = document;
    document.loaded_scenes.clear();
    assert!(
        document
            .static_render_items(&scene_sources(), &state, &SkinTextState::default())
            .is_empty()
    );
}
