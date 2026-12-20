use super::*;

const SKIN: &str = r#"
local main_state = require("main_state")
local started = 0
return {
    type = 0,
    image = {
        { id = "anim", src = 1, x = 0, y = 0, w = 10, h = 10, divx = 2, cycle = 100,
          timer = function() started = started + 1; return 1000000 end },
        { id = "plain", src = 1, x = 0, y = 0, w = 10, h = 10, timer = 41 },
    },
    value = {
        { id = "num", src = 1, x = 0, y = 0, w = 100, h = 10, divx = 10, digit = 3, ref = 71,
          timer = function() return main_state.timer(41) end },
    },
    imageset = {
        { id = "set", images = { "anim", "plain" }, value = function() return started % 2 end },
    },
    destination = {
        { id = "anim", dst = {{ x = 0, y = 0, w = 10, h = 10 }} },
        { id = "set", dst = {{ x = 0, y = 0, w = 10, h = 10 }} },
    }
}
"#;

#[test]
fn image_and_value_timer_functions_become_runtime_callbacks() {
    let root = unique_test_dir("bmz-skin-lua-object-timers");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("play7.luaskin"), SKIN).unwrap();

    let loaded = load_lua_skin(
        &root.join("play7.luaskin"),
        SkinKind::Play,
        &BTreeMap::new(),
        &BTreeMap::new(),
    )
    .unwrap();

    let messages = loaded.warnings.iter().map(|w| w.message.as_str()).collect::<Vec<_>>();
    assert!(
        messages
            .iter()
            .all(|m| !m.contains("unsupported field") && !m.contains("unsupported value function")),
        "unexpected warnings: {messages:?}"
    );
    let image = &loaded.document.image[0];
    assert!(image.timer.is_none());
    assert!(image.timer_expr.starts_with("bmz:lua_timer_callback:"), "{}", image.timer_expr);
    // A numeric timer id stays a plain id.
    assert_eq!(loaded.document.image[1].timer, Some(41));
    assert!(loaded.document.image[1].timer_expr.is_empty());
    // A timer function that only reads a built-in timer is inferred to its id.
    let value = &loaded.document.value[0];
    assert!(value.timer == Some(41) || value.timer_expr.starts_with("bmz:lua_timer_callback:"));
    // imageset.value is an IntegerProperty holding the runtime callback expression.
    let set = &loaded.document.imageset[0];
    let expression = set.value.as_ref().and_then(|value| value.expression());
    assert!(
        expression.is_some_and(|e| e.starts_with("bmz:lua_value_callback:")),
        "imageset value: {:?}",
        set.value
    );
    assert!(loaded.lua_runtime.is_some());
}

#[test]
fn scene_timer_functions_and_fields_survive_lua_conversion() {
    let root = unique_test_dir("bmz-skin-lua-scene-timer");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("play7.luaskin"),
        r#"
        local main_state = require("main_state")
        return {
            type = 0,
            scenes = {
                { id = "frame", path = "scene/frame.scene.json", cycle = 2500, playbackRate = 1.5, loop = false,
                  timer = function() return main_state.time() end },
                { id = "fixed", path = "scene/fixed.scene.json", timer = 41 },
            },
            destination = { { id = "frame", dst = {{ x = 0, y = 0, w = 10, h = 10 }} } },
        }
        "#,
    )
    .unwrap();
    let loaded = load_lua_skin(
        &root.join("play7.luaskin"),
        SkinKind::Play,
        &BTreeMap::new(),
        &BTreeMap::new(),
    )
    .unwrap();
    let messages = loaded.warnings.iter().map(|w| w.message.as_str()).collect::<Vec<_>>();
    assert!(
        messages.iter().all(|m| !m.contains("$.scenes")),
        "unexpected scene warnings: {messages:?}"
    );
    let scene = &loaded.document.scenes[0];
    assert_eq!((scene.cycle, scene.playback_rate, scene.loop_playback), (2500, 1.5, false));
    assert!(scene.timer.is_some() || scene.timer_expr.starts_with("bmz:lua_timer_callback:"));
    assert_eq!(loaded.document.scenes[1].timer, Some(41));
}

#[test]
fn graph_and_slider_timer_functions_become_runtime_callbacks() {
    let root = unique_test_dir("bmz-skin-lua-graph-slider-timers");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("play7.luaskin"),
        r#"
local count = 0
return {
    type = 0,
    graph = {
        { id = "bar", src = 1, x = 0, y = 0, w = 10, h = 10, divx = 2, cycle = 100, type = 111,
          timer = function() count = count + 1; return 1000000 end },
    },
    slider = {
        { id = "knob", src = 1, x = 0, y = 0, w = 10, h = 10, divx = 2, cycle = 100, angle = 0,
          range = 10, type = 1,
          timer = function() count = count + 1; return 2000000 end },
    },
    destination = {
        { id = "bar", dst = {{ x = 0, y = 0, w = 10, h = 10 }} },
        { id = "knob", dst = {{ x = 0, y = 0, w = 10, h = 10 }} },
    }
}
"#,
    )
    .unwrap();

    let loaded = load_lua_skin(
        &root.join("play7.luaskin"),
        SkinKind::Play,
        &BTreeMap::new(),
        &BTreeMap::new(),
    )
    .unwrap();

    let messages = loaded.warnings.iter().map(|w| w.message.as_str()).collect::<Vec<_>>();
    assert!(messages.iter().all(|m| !m.contains("unsupported field")), "{messages:?}");
    let graph = &loaded.document.graph[0];
    assert!(graph.timer.is_none());
    assert!(graph.timer_expr.starts_with("bmz:lua_timer_callback:"), "{}", graph.timer_expr);
    let slider = &loaded.document.slider[0];
    assert!(slider.timer.is_none());
    assert!(slider.timer_expr.starts_with("bmz:lua_timer_callback:"), "{}", slider.timer_expr);
}
