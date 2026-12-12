//! Title / mode select skins (BMZ skin types 30 / 31) through the real JSON / Lua
//! loaders, the renderer install, and the draw plan.
use super::*;
use bmz_render::scene::{FrontItemSnapshot, FrontScreenState, FrontSnapshot};
use bmz_render::skin::{SKIN_EVENT_BMZ_FRONT_ITEM_BASE, SkinClickTarget};

fn install(path: &Path, kind: SkinKind) -> Renderer {
    let mut renderer = Renderer::default();
    let decoded = decode_beatoraja_skin(path, kind)
        .unwrap_or_else(|error| panic!("failed to decode {}: {error:#}", path.display()));
    install_decoded_skin(&mut renderer, decoded, bmz_render::skin::default_skin_manifest())
        .unwrap();
    renderer
}

fn screen(mode_select: bool) -> FrontScreenState {
    FrontScreenState {
        skinned: true,
        mode_select,
        version: "v1.2.3".into(),
        heading: "Mode".into(),
        press_any: "Press any".into(),
        notice: Some("Not logged in".into()),
        items: vec![
            FrontItemSnapshot {
                label: "Normal".into(),
                description: "Play songs".into(),
                available: true,
                status: None,
            },
            FrontItemSnapshot {
                label: "Arena".into(),
                description: "Online".into(),
                available: false,
                status: Some("Soon".into()),
            },
        ],
        cursor: 0,
        enter_ms: 100,
        ..Default::default()
    }
}

fn texts(renderer: &mut Renderer, screen: FrontScreenState) -> Vec<String> {
    renderer.prepare_scene(AppSceneSnapshot::Front(FrontSnapshot { screen, ..Default::default() }));
    renderer
        .last_plan()
        .unwrap()
        .commands
        .iter()
        .filter_map(|command| match command {
            DrawCommand::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn json_mode_select_skin_loads_draws_the_values_and_hit_tests() {
    let root = unique_test_dir("front-json");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("mode_select.json");
    fs::write(
        &path,
        r#"{
            "type": 31, "w": 100, "h": 100,
            "text": [
                { "id": "version", "size": 12, "ref": 21000 },
                { "id": "label1", "size": 12, "ref": 21010 },
                { "id": "status2", "size": 12, "ref": 21031 }
            ],
            "image": [
                { "id": "hit1", "src": 1, "x": 0, "y": 0, "w": 1, "h": 1, "act": 21100 },
                { "id": "hit2", "src": 1, "x": 0, "y": 0, "w": 1, "h": 1, "act": 21101 }
            ],
            "destination": [
                { "id": "version", "dst": [{ "x": 0, "y": 0, "w": 50, "h": 12 }] },
                { "id": "label1", "op": [21020], "dst": [{ "x": 0, "y": 20, "w": 50, "h": 12 }] },
                { "id": "status2", "op": [-21011], "dst": [{ "x": 0, "y": 40, "w": 50, "h": 12 }] },
                { "id": "hit1", "dst": [{ "x": 0, "y": 60, "w": 50, "h": 10 }] },
                { "id": "hit2", "dst": [{ "x": 0, "y": 80, "w": 50, "h": 10 }] }
            ]
        }"#,
    )
    .unwrap();
    let mut renderer = install(&path, SkinKind::ModeSelect);
    assert!(renderer.has_mode_select_skin());
    assert!(!renderer.has_title_skin(), "only the mode select slot holds a skin");

    // The cursor is on item 1, item 2 cannot be chosen (its reason shows).
    assert_eq!(texts(&mut renderer, screen(true)), ["v1.2.3", "Normal", "Soon"]);
    // Cursor off item 1 hides its highlighted label.
    let moved = FrontScreenState { cursor: 5, ..screen(true) };
    assert_eq!(texts(&mut renderer, moved), ["v1.2.3", "Soon"]);

    // The title is drawn by the title skin slot, which is empty: nothing is drawn.
    assert!(texts(&mut renderer, screen(false)).is_empty());
    assert!(!renderer.has_title_skin());

    // Clicks reach the item events through the renderer.
    let snapshot = FrontSnapshot { screen: screen(true), ..Default::default() };
    let hit = |y| renderer.front_skin_click_hit(&snapshot, 0.25, y).map(|hit| hit.target);
    assert_eq!(
        hit(1.0 - 0.65),
        Some(SkinClickTarget::Event { event_id: SKIN_EVENT_BMZ_FRONT_ITEM_BASE, click: 0 })
    );
    assert_eq!(
        hit(1.0 - 0.85),
        Some(SkinClickTarget::Event { event_id: SKIN_EVENT_BMZ_FRONT_ITEM_BASE + 1, click: 0 })
    );
    assert_eq!(hit(0.05), None);
}

#[test]
fn lua_title_skin_reads_the_front_names() {
    let root = unique_test_dir("front-lua");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("title.lua");
    fs::write(
        &path,
        r#"
            local s = require('main_state')
            return {type=30,w=320,h=180,
                text={
                    {id='version',size=12,value=function() return 'ver ' .. s.text('bmz_front_version') end},
                    {id='press',size=12,value=function() return s.text('bmz_front_press_any') end},
                    {id='notice',size=12,value=function() return s.text('bmz_front_notice') end},
                },
                destination={
                    {id='version',dst={{x=0,y=0,w=300,h=20}}},
                    {id='press',draw=function() return s.option('bmz_front_title') end,dst={{x=0,y=20,w=300,h=20}}},
                    {id='notice',draw=function() return s.option('bmz_front_notice_visible') end,dst={{x=0,y=40,w=300,h=20}}},
                },
            }
        "#,
    )
    .unwrap();
    let mut renderer = install(&path, SkinKind::Title);
    assert!(renderer.has_title_skin());
    assert_eq!(texts(&mut renderer, screen(false)), ["ver v1.2.3", "Press any", "Not logged in"]);
    // No refusal: the notice is hidden.
    let calm = FrontScreenState { notice: None, ..screen(false) };
    assert_eq!(texts(&mut renderer, calm), ["ver v1.2.3", "Press any"]);
}

#[test]
fn a_skin_of_the_wrong_type_is_not_used_so_the_built_in_screen_stays() {
    let root = unique_test_dir("front-wrong-type");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("title.json");
    // A select skin placed in the title slot.
    fs::write(&path, r#"{ "type": 5, "w": 100, "h": 100 }"#).unwrap();
    let renderer = install(&path, SkinKind::Title);
    assert!(!renderer.has_title_skin());
    assert!(!renderer.has_mode_select_skin());
}
