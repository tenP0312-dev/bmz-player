use super::*;

fn document() -> SkinDocument {
    serde_json::from_str(
        r#"{"type":5,"w":100,"h":100,
            "radargraph":[{"id":"radar"}],
            "value":[],
            "destination":[{"id":"radar","dst":[{"x":0,"y":0,"w":100,"h":100}]}]}"#,
    )
    .unwrap()
}

fn snapshot(chart_radar: Option<crate::scene::ChartRadar>) -> SelectSnapshot {
    SelectSnapshot {
        selected_chart_id: Some(1),
        chart_radar,
        rows: vec![SelectRowSnapshot { kind: SelectRowKind::Song, ..Default::default() }],
        ..Default::default()
    }
}

#[test]
fn radargraph_draws_six_axes_clockwise_from_the_top() {
    let document = document();
    assert_eq!(document.radargraph[0].color, "ff0000");
    let items = document
        .select_render_items(&HashMap::new(), &snapshot(Some([200, 100, 200, 0, 200, 200])));
    let [SkinRenderItem::Mesh { vertices, range, blend, .. }] = items.as_slice() else {
        panic!("{items:?}");
    };
    let vertices = vertices.run(range);
    assert_eq!(vertices.len(), 18);
    assert!(!blend.premultiplied);
    assert_eq!(vertices[0].mul, [1.0, 0.0, 0.0, 0.5]);
    // 三角形は (中心, 軸, 次の軸)。座標は上が y = 0。
    let expected = [(0.5, 0.0), (0.716_506, 0.375), (0.933_013, 0.75), (0.5, 0.5)];
    for (axis, (x, y)) in expected.into_iter().enumerate() {
        let position = vertices[axis * 3 + 1].position;
        assert!((position[0] - x).abs() < 1e-4, "{axis}: {position:?}");
        assert!((position[1] - y).abs() < 1e-4, "{axis}: {position:?}");
    }
}

#[test]
fn chart_radar_values_are_hidden_until_available() {
    let document = document();
    assert!(document.select_render_items(&HashMap::new(), &snapshot(None)).is_empty());

    let state = SkinDrawState {
        select_screen: true,
        chart_radar: Some([1, 2, 3, 4, 5, 200]),
        ..Default::default()
    };
    for (ref_id, value) in (1330..=1335).zip([1, 2, 3, 4, 5, 200]) {
        assert_eq!(skin_state_number(ref_id, &state), Some(value));
        assert_eq!(lua_main_state_number(ref_id, &state), value);
    }
    let missing = SkinDrawState { select_screen: true, ..Default::default() };
    assert_eq!(skin_state_number(1330, &missing), None);
    assert_eq!(lua_main_state_number(1330, &missing), i64::from(i32::MIN));
}

#[test]
fn static_references_mark_the_skin_as_using_the_radar() {
    let unused: SkinDocument = serde_json::from_str(
        r#"{"type":5,"w":100,"h":100,
            "text":[{"id":"t","numberRef":350}],
            "destination":[{"id":"t","dst":[{"x":0,"y":0,"w":10,"h":10}]}]}"#,
    )
    .unwrap();
    unused.select_render_items(&HashMap::new(), &snapshot(None));
    assert!(!unused.chart_radar_use.is_marked());

    for json in [
        r#"{"type":5,"w":100,"h":100,
            "radargraph":[{"id":"radar"}],
            "destination":[{"id":"radar","dst":[{"x":0,"y":0,"w":10,"h":10}]}]}"#,
        r#"{"type":5,"w":100,"h":100,
            "text":[{"id":"t","numberRef":1330}],
            "destination":[{"id":"t","dst":[{"x":0,"y":0,"w":10,"h":10}]}]}"#,
    ] {
        let document: SkinDocument = serde_json::from_str(json).unwrap();
        document.select_render_items(&HashMap::new(), &snapshot(None));
        assert!(document.chart_radar_use.is_marked(), "{json}");
    }
}

#[test]
fn replacing_the_select_skin_clears_the_mark() {
    let document = document();
    document.chart_radar_use.mark();
    let context = SkinContext::from_manifest_and_document(default_skin_manifest(), document, []);
    let mut renderer = crate::renderer::Renderer::default();
    renderer.set_select_skin_context(context);
    assert!(!renderer.select_skin_uses_chart_radar());
}
