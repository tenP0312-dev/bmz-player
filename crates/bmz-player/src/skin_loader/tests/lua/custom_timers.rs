use super::*;

#[test]
fn select_custom_timers_advance_before_helpers_and_destination_gates_once_per_frame() {
    let root = unique_test_dir("bmz-select-custom-timers");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("skin.lua");
    fs::write(
        &path,
        r#"
        local s = require('main_state')
        local frames = 0
        return {type=5, w=1280, h=720,
            customTimers={
                {id=10001, timer=function() return 0 end},
                {id=10002},
                {id=10003, timer=function()
                    frames=frames+1
                    s.set_timer(10002, s.time()<6000000 and 0 or s.timer_off_value)
                end}
            },
            text={
                {id='gate',size=24,constantText='ON'},
                {id='helpers',size=24,value=function()
                    assert(s.timer_is_on(10001) and not s.timer_is_off(10001))
                    if s.time()>=6000000 then
                        assert(s.timer_is_off(10002) and s.timer_elapsed(10002)==-1)
                    end
                    return string.format('%d:%d:%.3f:%d', s.timer_elapsed(10001),
                        s.timer_elapsed_ms(10001), s.timer_elapsed_seconds(10001), frames)
                end}
            },
            destination={
                {id='gate',timer=10002,dst={{x=0,y=0,w=100,h=24}}},
                {id='helpers',dst={{x=0,y=40,w=800,h=24}}}
            }
        }
        "#,
    )
    .unwrap();
    for mode in [bmz_skin::LuaSkinRuntimeMode::Auto, bmz_skin::LuaSkinRuntimeMode::Compat] {
        let loaded = bmz_skin::load_lua_skin_with_runtime_state(
            &path,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &LuaLoadRuntimeState { runtime_mode: mode, ..Default::default() },
        )
        .unwrap();
        let mut context = SkinContext::from_manifest_and_document(
            bmz_render::skin::default_skin_manifest(),
            loaded.document,
            [],
        );
        let adapter = Arc::new(LuaSkinDrawRuntimeAdapter::new(loaded.lua_runtime.unwrap()));
        context.set_lua_draw_runtime(Some(adapter.clone()));
        for (frame, (ms, on)) in [(5000, true), (5000, true), (6000, false)].into_iter().enumerate()
        {
            let snapshot =
                bmz_render::scene::SelectSnapshot { time: TimeUs(ms * 1000), ..Default::default() };
            context.begin_frame();
            for _ in 0..2 {
                let texts = context
                    .select_document_items(&snapshot)
                    .into_iter()
                    .filter_map(|item| {
                        if let SkinRenderItem::Text { text, .. } = item { Some(text) } else { None }
                    })
                    .collect::<Vec<_>>();
                let mut expected = Vec::new();
                if on {
                    expected.push("ON".to_string());
                }
                expected.push(format!(
                    "{}:{ms}:{:.3}:{}",
                    ms * 1000,
                    ms as f64 / 1000.0,
                    frame + 1
                ));
                assert_eq!(texts, expected, "{mode:?} frame={frame}");
            }
        }
        assert_eq!(adapter.runtime.lock().unwrap().as_ref().unwrap().failure_log_count(), 0);
    }
}

#[test]
fn custom_timers_reach_rendering_before_draw_and_are_shared_by_render_passes() {
    let root = unique_test_dir("bmz-render-custom-timers");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("skin.lua");
    fs::write(
        &path,
        r#"
        local s = require('main_state')
        local frames = 0
        return {type=7, w=1280, h=720,
            customTimers={
                {id=10001},
                {id=10002, timer=function()
                    frames=frames+1
                    if s.number(71)>0 then
                        if s.timer(10001)==s.timer_off_value then s.set_timer(10001,s.time()) end
                    else s.set_timer(10001,s.timer_off_value) end
                end}
            },
            text={
                {id='timer',size=24,constantText='ON'},
                {id='counter',size=24,value=function() return tostring(frames) end},
                {id='native',size=24,value=function() return tostring(s.timer(41)) end}
            },
            destination={
                {id='timer',timer=10001,dst={{x=0,y=0,w=100,h=24},{time=1000,x=100}}},
                {id='counter',dst={{x=0,y=40,w=100,h=24}}},
                {id='native',dst={{x=0,y=80,w=100,h=24}}}
            }
        }
    "#,
    )
    .unwrap();
    for mode in [bmz_skin::LuaSkinRuntimeMode::Auto, bmz_skin::LuaSkinRuntimeMode::Compat] {
        let loaded = bmz_skin::load_lua_skin_with_runtime_state(
            &path,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &LuaLoadRuntimeState { runtime_mode: mode, ..Default::default() },
        )
        .unwrap();
        let mut context = SkinContext::from_manifest_and_document(
            bmz_render::skin::default_skin_manifest(),
            loaded.document,
            [],
        );
        let adapter = Arc::new(LuaSkinDrawRuntimeAdapter::new(loaded.lua_runtime.unwrap()));
        context.set_lua_draw_runtime(Some(adapter.clone()));
        for (frame, (ms, score, on)) in
            [(5000, 0, false), (5000, 1, true), (5500, 1, true), (6000, 0, false), (7000, 1, true)]
                .into_iter()
                .enumerate()
        {
            let state = SkinDrawState {
                elapsed_ms: ms,
                ex_score: score,
                play_timer_ms: Some(ms - 1000),
                ..Default::default()
            };
            context.begin_frame();
            for _ in 0..2 {
                let texts = context
                    .static_document_items_for_state(&state)
                    .into_iter()
                    .filter_map(|item| {
                        if let SkinRenderItem::Text { text, .. } = item { Some(text) } else { None }
                    })
                    .collect::<Vec<_>>();
                let mut expected = Vec::new();
                if on {
                    expected.push("ON".to_string());
                }
                expected.push((frame + 1).to_string());
                expected.push("1000000".to_string());
                assert_eq!(texts, expected, "{mode:?} frame={frame}");
            }
        }
        assert_eq!(adapter.runtime.lock().unwrap().as_ref().unwrap().failure_log_count(), 0);
    }
}

#[test]
fn luxe_flat_custom_timer_switches_option_warning_on_current_frame_when_available() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/skins/Luxez-Flat/music_select.luaskin");
    if !path.is_file() {
        return;
    }
    let loaded = bmz_skin::load_lua_skin_with_runtime_state(
        &path,
        &BTreeMap::new(),
        &BTreeMap::new(),
        &LuaLoadRuntimeState::default(),
    )
    .unwrap();
    assert!(
        !loaded.warnings.iter().any(|warning| warning.message.contains("unsupported custom timer"))
    );
    let timer = loaded
        .document
        .destination
        .iter()
        .find_map(|entry| match entry {
            bmz_render::skin::DestinationListEntry::Single(dst) if dst.id == "warning_dp" => {
                dst.timer
            }
            _ => None,
        })
        .unwrap();
    let mut runtime = loaded.lua_runtime.unwrap();
    for (ms, double, expected) in
        [(100, 0, None), (250, 2, Some(250000)), (300, 2, Some(250000)), (400, 0, None)]
    {
        let state = SkinDrawState {
            elapsed_ms: ms,
            select_double_option_index: double,
            ..Default::default()
        };
        let provider = RenderLuaMainState {
            state: &state,
            enabled_options: &[],
            text_values: &BTreeMap::new(),
            chart_text_read: &AtomicBool::new(false),
        };
        runtime.begin_frame();
        assert_eq!(runtime.advance_custom_timers(&provider)[&timer], expected);
    }
    assert_eq!(runtime.failure_log_count(), 0);
}

#[test]
fn mz_select_custom_timers_run_without_missing_callback_failures_when_available() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/skins/mz-select/music_select.luaskin");
    if !path.is_file() {
        return;
    }
    let loaded = bmz_skin::load_lua_skin_with_runtime_state(
        &path,
        &BTreeMap::new(),
        &BTreeMap::new(),
        &LuaLoadRuntimeState::default(),
    )
    .unwrap();
    assert!(
        !loaded.warnings.iter().any(|warning| warning.message.contains("unsupported custom timer"))
    );
    let mut runtime = loaded.lua_runtime.unwrap();
    for ms in [0, 100, 200] {
        let state = SkinDrawState { elapsed_ms: ms, ..Default::default() };
        let provider = RenderLuaMainState {
            state: &state,
            enabled_options: &[],
            text_values: &BTreeMap::new(),
            chart_text_read: &AtomicBool::new(false),
        };
        runtime.begin_frame();
        assert!(!runtime.advance_custom_timers(&provider).is_empty());
    }
    assert_eq!(runtime.failure_log_count(), 0);
}

#[test]
fn play_key_timing_is_only_readable_on_the_play_screen() {
    let text_values = BTreeMap::new();
    let chart_text_read = AtomicBool::new(false);
    for play_screen in [false, true] {
        let state = SkinDrawState {
            play_screen,
            play_key_timing: [[Some((true, 10)), None], [None, Some((false, 20))]],
            ..Default::default()
        };
        let provider = RenderLuaMainState {
            state: &state,
            enabled_options: &[],
            text_values: &text_values,
            chart_text_read: &chart_text_read,
        };
        let timing = |side, scratch| {
            bmz_skin::LuaMainState::play_key_timing(&provider, side, scratch)
                .map(|timing| (timing.fast, timing.elapsed_ms))
        };
        assert_eq!(timing(1, false), play_screen.then_some((true, 10)));
        assert_eq!(timing(2, true), play_screen.then_some((false, 20)));
        assert_eq!(timing(1, true), None);
        assert_eq!(timing(0, false), None);
        assert_eq!(timing(3, false), None);
    }
}

/// Arena oraja の #189 の報告の回帰。graph / slider の Lua `timer` 関数は `cycle` の起点になり、
/// フレーム間隔より短い連続判定でも `main_state.timer(46)` は新しい開始時刻を返す。
#[test]
fn graph_and_slider_timer_functions_and_judge_restarts_reach_play_rendering() {
    let root = unique_test_dir("bmz-play-object-timers");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("skin.lua");
    fs::write(
        &path,
        r#"
        local s = require('main_state')
        local function started() return 250000 end
        return {type=0, w=100, h=100,
            source={{id=1, path='bar.png'}},
            graph={{id='bar', src=1, x=0, y=0, w=100, h=10, divx=2, cycle=100,
                value=function() return 1 end, timer=started}},
            slider={{id='knob', src=1, x=0, y=10, w=100, h=10, divx=2, cycle=100,
                angle=1, range=10, type=17, timer=started}},
            text={{id='judge', size=24, value=function() return tostring(s.timer(46)) end}},
            destination={
                {id='bar', dst={{x=0, y=0, w=50, h=10}}},
                {id='knob', dst={{x=0, y=20, w=50, h=10}}},
                {id='judge', dst={{x=0, y=40, w=100, h=24}}}
            }
        }
        "#,
    )
    .unwrap();
    let loaded = bmz_skin::load_lua_skin_with_runtime_state(
        &path,
        &BTreeMap::new(),
        &BTreeMap::new(),
        &LuaLoadRuntimeState::default(),
    )
    .unwrap();
    let source = bmz_render::skin::SkinDocumentTexture {
        source_id: "1".to_string(),
        texture: bmz_render::skin::SkinTextureId(1),
        source_size: bmz_render::skin::SkinImageSize { width: 100.0, height: 20.0 },
    };
    let mut context = SkinContext::from_manifest_and_document(
        bmz_render::skin::default_skin_manifest(),
        loaded.document,
        [source],
    );
    context.set_lua_draw_runtime(Some(Arc::new(LuaSkinDrawRuntimeAdapter::new(
        loaded.lua_runtime.unwrap(),
    ))));
    // (scene ms, judge age ms, judged at µs, source column, `main_state.timer(46)`).
    // The object timer started at 250 ms: 310 ms is the second half of the cycle, although
    // the scene clock (310 % 100) would still show the first frame.
    for (ms, age, judged_at, column, start) in
        [(310, 5, 1_000, 0.5, "305000"), (326, 12, 2_000, 0.5, "314000")]
    {
        let mut state = SkinDrawState { elapsed_ms: ms, play_screen: true, ..Default::default() };
        state.judge_ms[0] = Some(age);
        state.judge_started_us[0] = Some(judged_at);
        context.begin_frame();
        let mut columns = Vec::new();
        let mut texts = Vec::new();
        for item in context.static_document_items_for_state(&state) {
            match item {
                SkinRenderItem::Image { uv, .. } => columns.push(uv.x),
                SkinRenderItem::Text { text, .. } => texts.push(text),
                _ => {}
            }
        }
        assert_eq!(columns, [column, column], "scene {ms} ms");
        assert_eq!(texts, [start], "scene {ms} ms");
    }
}
