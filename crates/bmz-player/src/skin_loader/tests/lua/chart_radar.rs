use super::*;

/// JSON と同じ `radargraph` と number 1330〜1335 を Lua スキンから使い、
/// `main_state.number` も同じ値を返すことを確かめる。
#[test]
fn lua_skin_reads_chart_radar_numbers_and_draws_the_radar() {
    let root = unique_test_dir("bmz-chart-radar");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("skin.lua");
    fs::write(
        &path,
        r#"
        local s = require('main_state')
        return {type=5, w=1280, h=720,
            radargraph={{id='radar', color='00ff00'}},
            text={{id='numbers', size=24, value=function()
                local out = {}
                for id = 1330, 1335 do out[#out + 1] = tostring(s.number(id)) end
                return table.concat(out, ',')
            end}},
            destination={
                {id='radar', dst={{x=0, y=0, w=200, h=200}}},
                {id='numbers', dst={{x=0, y=300, w=800, h=24}}}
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
    let mut context = SkinContext::from_manifest_and_document(
        bmz_render::skin::default_skin_manifest(),
        loaded.document,
        [],
    );
    context.set_lua_draw_runtime(Some(Arc::new(LuaSkinDrawRuntimeAdapter::new(
        loaded.lua_runtime.unwrap(),
    ))));
    let missing = i32::MIN.to_string();
    // 描くまでは使うかどうか分からない。
    assert!(!context.uses_chart_radar());
    for (chart_radar, expected, meshes) in [
        (Some([10, 20, 30, 40, 50, 60]), "10,20,30,40,50,60".to_string(), 1),
        (None, [missing.as_str(); 6].join(","), 0),
    ] {
        let snapshot = bmz_render::scene::SelectSnapshot {
            selected_chart_id: Some(1),
            chart_radar,
            rows: vec![bmz_render::scene::SelectRowSnapshot {
                kind: bmz_render::scene::SelectRowKind::Song,
                ..Default::default()
            }],
            ..Default::default()
        };
        context.begin_frame();
        let items = context.select_document_items(&snapshot);
        let text = items.iter().find_map(|item| match item {
            SkinRenderItem::Text { text, .. } => Some(text.as_str()),
            _ => None,
        });
        assert_eq!(text, Some(expected.as_str()));
        let drawn = items.iter().filter(|item| matches!(item, SkinRenderItem::Mesh { .. })).count();
        assert_eq!(drawn, meshes);
    }
}

/// Lua の関数だけで読むスキンも印が立ち、読まないスキンは立たない。
#[test]
fn only_skins_that_read_the_radar_are_marked_as_using_it() {
    for (name, body, used) in [
        ("lua-only", "return tostring(s.number(1335))", true),
        ("other-number", "return tostring(s.number(350))", false),
    ] {
        let root = unique_test_dir(&format!("bmz-chart-radar-{name}"));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("skin.lua");
        fs::write(
            &path,
            format!(
                r#"
                local s = require('main_state')
                return {{type=5, w=1280, h=720,
                    text={{{{id='t', size=24, value=function() {body} end}}}},
                    destination={{{{id='t', dst={{{{x=0, y=0, w=800, h=24}}}}}}}}
                }}
                "#
            ),
        )
        .unwrap();
        let loaded = bmz_skin::load_lua_skin_with_runtime_state(
            &path,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &LuaLoadRuntimeState::default(),
        )
        .unwrap();
        let mut context = SkinContext::from_manifest_and_document(
            bmz_render::skin::default_skin_manifest(),
            loaded.document,
            [],
        );
        context.set_lua_draw_runtime(Some(Arc::new(LuaSkinDrawRuntimeAdapter::new(
            loaded.lua_runtime.unwrap(),
        ))));
        let snapshot = bmz_render::scene::SelectSnapshot {
            selected_chart_id: Some(1),
            rows: vec![bmz_render::scene::SelectRowSnapshot {
                kind: bmz_render::scene::SelectRowKind::Song,
                ..Default::default()
            }],
            ..Default::default()
        };
        context.begin_frame();
        context.select_document_items(&snapshot);
        assert_eq!(context.uses_chart_radar(), used, "{name}");
    }
}
