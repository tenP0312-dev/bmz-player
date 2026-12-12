//! Title / mode select skins (BMZ skin types 30 / 31): the values they read, the
//! fallback when the skin type does not match, and click targets.

use super::*;
use crate::plan::DrawPlan;
use crate::scene::{AppSceneSnapshot, FrontItemSnapshot, FrontScreenState, FrontSnapshot};

fn item(label: &str, available: bool, status: Option<&str>) -> FrontItemSnapshot {
    FrontItemSnapshot {
        label: label.to_string(),
        description: format!("{label} description"),
        available,
        status: status.map(str::to_string),
    }
}

fn mode_select_screen() -> FrontScreenState {
    FrontScreenState {
        skinned: true,
        mode_select: true,
        version: "v9.9.9".to_string(),
        heading: "Mode".to_string(),
        press_any: "Press any".to_string(),
        hint: "Hint".to_string(),
        notice: Some("Not logged in".to_string()),
        items: vec![
            item("Normal", true, None),
            item("Course", false, Some("Soon")),
            item("Exit", true, None),
        ],
        cursor: 2,
        enter_ms: 1200,
        cursor_moved_ms: Some(300),
        decided_ms: None,
    }
}

fn state(screen: FrontScreenState) -> SkinDrawState {
    SkinDrawState { front: Some(Arc::new(screen)), ..SkinDrawState::default() }
}

#[test]
fn front_numbers_options_texts_and_timers_follow_the_screen() {
    let state = state(mode_select_screen());
    assert_eq!(skin_state_number(SKIN_REF_BMZ_FRONT_CURSOR, &state), Some(2));
    assert_eq!(skin_state_number(SKIN_REF_BMZ_FRONT_ITEM_COUNT, &state), Some(3));
    assert_eq!(skin_state_number(SKIN_REF_BMZ_FRONT_STAGE, &state), Some(1));

    let option = |id| test_skin_op(id, &[], &state);
    assert!(option(SKIN_OPTION_BMZ_FRONT_MODE_SELECT));
    assert!(!option(SKIN_OPTION_BMZ_FRONT_TITLE));
    assert!(option(SKIN_OPTION_BMZ_FRONT_NOTICE_VISIBLE));
    let available = |n: i32| option(SKIN_OPTION_BMZ_FRONT_ITEM_AVAILABLE_BASE + n);
    assert_eq!(
        [available(0), available(1), available(2), available(3)],
        [true, false, true, false]
    );
    let selected = |n: i32| option(SKIN_OPTION_BMZ_FRONT_ITEM_SELECTED_BASE + n);
    assert_eq!([selected(0), selected(1), selected(2)], [false, false, true]);

    let text = |id| skin_main_state_text(id, Some(&state), &SkinTextState::default());
    assert_eq!(text(SKIN_TEXT_BMZ_FRONT_VERSION), "v9.9.9");
    assert_eq!(text(SKIN_TEXT_BMZ_FRONT_NOTICE), "Not logged in");
    assert_eq!(text(SKIN_TEXT_BMZ_FRONT_HEADING), "Mode");
    assert_eq!(text(SKIN_TEXT_BMZ_FRONT_ITEM_LABEL_BASE), "Normal");
    assert_eq!(text(SKIN_TEXT_BMZ_FRONT_ITEM_DESCRIPTION_BASE + 1), "Course description");
    assert_eq!(text(SKIN_TEXT_BMZ_FRONT_ITEM_STATUS_BASE + 1), "Soon");
    assert_eq!(text(SKIN_TEXT_BMZ_FRONT_ITEM_STATUS_BASE), "");
    // Past the last item: empty, never a panic.
    assert_eq!(text(SKIN_TEXT_BMZ_FRONT_ITEM_LABEL_BASE + 7), "");

    assert_eq!(skin_timer_elapsed_ms(Some(SKIN_TIMER_BMZ_FRONT_ENTER), &state), Some(1200));
    assert_eq!(skin_timer_elapsed_ms(Some(SKIN_TIMER_BMZ_FRONT_CURSOR_MOVED), &state), Some(300));
    assert_eq!(skin_timer_elapsed_ms(Some(SKIN_TIMER_BMZ_FRONT_DECIDED), &state), None);
}

#[test]
fn front_values_are_empty_on_other_screens() {
    let state = SkinDrawState::default();
    assert_eq!(skin_state_number(SKIN_REF_BMZ_FRONT_ITEM_COUNT, &state), Some(0));
    assert!(!test_skin_op(SKIN_OPTION_BMZ_FRONT_MODE_SELECT, &[], &state));
    assert_eq!(skin_timer_elapsed_ms(Some(SKIN_TIMER_BMZ_FRONT_ENTER), &state), None);
}

#[test]
fn front_names_resolve_for_json_and_lua() {
    let resolve = |family, name: &str| resolve_property_name(family, name);
    assert_eq!(resolve(PropertyFamily::Integer, "bmz_front_cursor"), Some(21_000));
    assert_eq!(resolve(PropertyFamily::String, "bmz_front_item_1_label"), Some(21_010));
    assert_eq!(resolve(PropertyFamily::String, "bmz_front_item_8_status"), Some(21_037));
    assert_eq!(resolve(PropertyFamily::Boolean, "bmz_front_item_3_selected"), Some(21_022));
    assert_eq!(resolve(PropertyFamily::Boolean, "bmz_front_item_2_available"), Some(21_011));
    // Out of range, wrong family or unknown property do not resolve.
    assert_eq!(resolve(PropertyFamily::String, "bmz_front_item_9_label"), None);
    assert_eq!(resolve(PropertyFamily::String, "bmz_front_item_0_label"), None);
    assert_eq!(resolve(PropertyFamily::Integer, "bmz_front_item_1_label"), None);
    assert_eq!(resolve(PropertyFamily::Boolean, "bmz_front_item_1_color"), None);
}

fn front_skin(skin_type: i32) -> SkinContext {
    let mut document: SkinDocument = serde_json::from_str(
        r#"
        {
            "type": 31,
            "w": 100,
            "h": 100,
            "text": [
                { "id": "version", "size": 12, "ref": 21000 },
                { "id": "label2", "size": 12, "ref": 21011 }
            ],
            "destination": [
                { "id": "version", "dst": [{ "x": 0, "y": 0, "w": 50, "h": 12 }] },
                { "id": "label2", "op": [21011], "dst": [{ "x": 0, "y": 20, "w": 50, "h": 12 }] }
            ]
        }
        "#,
    )
    .unwrap();
    document.skin_type = skin_type;
    SkinContext::from_manifest_and_document(SkinManifest::default(), document, [])
}

fn texts(plan: &DrawPlan) -> Vec<&str> {
    plan.commands
        .iter()
        .filter_map(|command| match command {
            crate::plan::DrawCommand::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn snapshot(screen: FrontScreenState) -> AppSceneSnapshot {
    AppSceneSnapshot::Front(FrontSnapshot { screen, ..Default::default() })
}

#[test]
fn mode_select_skin_draws_the_screen_values() {
    let plan = DrawPlan::from_scene_with_skin(
        &snapshot(mode_select_screen()),
        &front_skin(SKIN_TYPE_BMZ_MODE_SELECT),
        &mut DynamicTimerRuntime::default(),
    );
    // Item 2 (index 1) is not available, so its op-gated text stays hidden.
    assert_eq!(texts(&plan), ["v9.9.9"]);
}

#[test]
fn a_skin_of_the_other_type_draws_nothing_so_the_built_in_screen_is_used() {
    // The mode select skin installed in the title slot (or the reverse) is ignored.
    let title_screen = FrontScreenState { mode_select: false, ..mode_select_screen() };
    for (screen, skin_type) in [
        (title_screen, SKIN_TYPE_BMZ_MODE_SELECT),
        (mode_select_screen(), SKIN_TYPE_BMZ_TITLE),
        (mode_select_screen(), 6),
    ] {
        let plan = DrawPlan::from_scene_with_skin(
            &snapshot(screen),
            &front_skin(skin_type),
            &mut DynamicTimerRuntime::default(),
        );
        assert!(plan.commands.is_empty());
    }
    // A screen the app draws itself (the plugin select) is not skinned.
    let plan = DrawPlan::from_scene_with_skin(
        &snapshot(FrontScreenState { skinned: false, ..mode_select_screen() }),
        &front_skin(SKIN_TYPE_BMZ_MODE_SELECT),
        &mut DynamicTimerRuntime::default(),
    );
    assert!(plan.commands.is_empty());
    // No skin at all.
    let plan = DrawPlan::from_scene_with_skin(
        &snapshot(mode_select_screen()),
        &SkinContext::default(),
        &mut DynamicTimerRuntime::default(),
    );
    assert!(plan.commands.is_empty());
}

#[test]
fn front_images_click_the_item_events() {
    let document: SkinDocument = serde_json::from_str(
        r#"
        {
            "type": 31,
            "w": 100,
            "h": 100,
            "image": [
                { "id": "item1", "src": 1, "x": 0, "y": 0, "w": 10, "h": 10, "act": 21100 },
                { "id": "item2", "src": 1, "x": 0, "y": 0, "w": 10, "h": 10, "act": 21101 },
                { "id": "confirm", "src": 1, "x": 0, "y": 0, "w": 10, "h": 10, "act": 21110 }
            ],
            "destination": [
                { "id": "item1", "dst": [{ "x": 10, "y": 60, "w": 30, "h": 10 }] },
                { "id": "item2", "op": [21011], "dst": [{ "x": 10, "y": 40, "w": 30, "h": 10 }] },
                { "id": "confirm", "dst": [{ "x": 60, "y": 40, "w": 30, "h": 10 }] }
            ]
        }
        "#,
    )
    .unwrap();
    let state = state(mode_select_screen());
    let hit = |x, y| document.result_click_hit(&state, x, y).map(|hit| hit.target);
    assert_eq!(
        hit(0.2, 0.35),
        Some(SkinClickTarget::Event { event_id: SKIN_EVENT_BMZ_FRONT_ITEM_BASE, click: 0 })
    );
    // Item 2 is not available, so its `op` hides it and it cannot be clicked.
    assert_eq!(hit(0.2, 0.55), None);
    assert_eq!(
        hit(0.7, 0.55),
        Some(SkinClickTarget::Event { event_id: SKIN_EVENT_BMZ_FRONT_CONFIRM, click: 0 })
    );
}
