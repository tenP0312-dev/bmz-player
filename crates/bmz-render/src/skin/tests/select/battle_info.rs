use super::*;

#[test]
fn battle_info_refs_use_only_the_open_lists_opponent_and_clear_on_close() {
    let document: SkinDocument = serde_json::from_str(r#"{"type":5}"#).unwrap();
    let mut snapshot = SelectSnapshot {
        arrange: "S-RANDOM".into(),
        assist: "G-BATTLE".into(),
        ..Default::default()
    };
    let (closed, _) = document.select_draw_state(&snapshot, None);
    assert!(!test_skin_op(SKIN_OPTION_BMZ_SELECT_BATTLE_ACTIVE, &[], &closed));
    let mut pattern: Vec<u8> = (0..16).collect();
    pattern[1..8].copy_from_slice(&[2, 5, 3, 7, 1, 4, 6]);
    snapshot.battle = Some(Arc::new(crate::scene::SelectBattleSnapshot {
        name: "PLAYER".into(),
        arrange: Some("RANDOM".into()),
        lane_shuffle_pattern: pattern,
        ..Default::default()
    }));
    let (open, _) = document.select_draw_state(&snapshot, None);
    assert!(test_skin_op(SKIN_OPTION_BMZ_SELECT_BATTLE_ACTIVE, &[], &open));
    assert!(test_skin_op(SKIN_OPTION_BMZ_SELECT_BATTLE_OPTIONS, &[], &open));
    assert!(test_skin_op(SKIN_OPTION_BMZ_SELECT_BATTLE_PATTERN, &[], &open));
    assert_eq!(skin_state_number(SKIN_REF_BMZ_SELECT_BATTLE_LANE_BASE, &open), Some(2));
    assert_eq!(skin_state_number(450, &open), Some(0));
    let values = lua_main_state_text_values(&open, &SkinTextState::default());
    assert_eq!(values[&SKIN_TEXT_BMZ_SELECT_BATTLE_ARRANGE], "RANDOM");
    assert_eq!(values[&SKIN_TEXT_BMZ_SELECT_BATTLE_NAME], "PLAYER");
    snapshot.battle = None;
    let (closed, _) = document.select_draw_state(&snapshot, None);
    assert_eq!(skin_state_number(SKIN_REF_BMZ_SELECT_BATTLE_LANE_BASE, &closed), Some(0));
    assert_eq!(
        lua_main_state_text_values(&closed, &SkinTextState::default())
            [&SKIN_TEXT_BMZ_SELECT_BATTLE_ARRANGE],
        ""
    );
}

#[test]
fn battle_info_dp_flip_tiles_keep_the_source_sides_key_numbers() {
    let mut pattern: Vec<u8> = (0..16).collect();
    pattern[1] = 14;
    pattern[8] = 7;
    let battle = Arc::new(crate::scene::SelectBattleSnapshot {
        key_mode: bmz_core::key_mode::SourceKeyMode::K14,
        double_option: Some("FLIP".into()),
        lane_shuffle_pattern: pattern,
        ..Default::default()
    });
    let refs = select_battle_lane_refs(&battle);
    assert_eq!(refs[0], 7);
    assert_eq!(refs[10], 7);
}

#[test]
fn skin_profiles_reach_numbers_and_texts_only_when_present() {
    let mut state = SkinDrawState { select_screen: true, ..Default::default() };
    let text_state = SkinTextState::default();
    assert_eq!(skin_state_number(SKIN_REF_BMZ_SKIN_PROFILE_COUNT, &state), None);
    state.select_skin_profiles =
        Some(std::sync::Arc::new(crate::scene::SelectSkinProfilesSnapshot {
            names: vec!["SCORE".into(), "CLEAR".into()],
            active: Some(1),
            contents: vec![0, crate::scene::SKIN_PROFILE_JUDGE | crate::scene::SKIN_PROFILE_IR],
            last_switch: None,
        }));
    assert_eq!(skin_state_number(SKIN_REF_BMZ_SKIN_PROFILE_COUNT, &state), Some(2));
    assert_eq!(skin_state_number(SKIN_REF_BMZ_SKIN_PROFILE_INDEX, &state), Some(2));
    let text = |id| skin_main_state_text(id, Some(&state), &text_state);
    assert_eq!(text(SKIN_TEXT_BMZ_SKIN_PROFILE), "CLEAR");
    assert_eq!(text(SKIN_TEXT_BMZ_SKIN_PROFILE_1), "SCORE");
    assert_eq!(text(SKIN_TEXT_BMZ_SKIN_PROFILE_6), "");
    let number = |state: &SkinDrawState, id| skin_state_number(id, state);
    let timer =
        |state: &SkinDrawState| skin_timer_elapsed_ms(Some(SKIN_TIMER_BMZ_SKIN_PROFILE), state);
    assert_eq!(number(&state, SKIN_REF_BMZ_SKIN_PROFILE_CONTENTS), Some(5));
    assert_eq!(number(&state, SKIN_REF_BMZ_SKIN_PROFILE_CONTENTS_1), Some(0));
    assert_eq!(number(&state, SKIN_REF_BMZ_SKIN_PROFILE_CONTENTS_1 + 1), Some(5));
    assert_eq!(number(&state, SKIN_REF_BMZ_SKIN_PROFILE_CONTENTS_6), Some(0));
    assert_eq!(number(&state, SKIN_REF_BMZ_SKIN_PROFILE_CHANGED), Some(0));
    assert_eq!(number(&state, SKIN_REF_BMZ_SKIN_PROFILE_IR), Some(0));
    assert_eq!(timer(&state), None);
    std::sync::Arc::make_mut(state.select_skin_profiles.as_mut().unwrap()).last_switch =
        Some(crate::scene::SkinProfileSwitchSnapshot {
            changed: crate::scene::SKIN_PROFILE_JUDGE,
            ir: crate::scene::SkinProfileIrResult::Unusable,
            elapsed_ms: 120,
        });
    assert_eq!(number(&state, SKIN_REF_BMZ_SKIN_PROFILE_CHANGED), Some(1));
    assert_eq!(number(&state, SKIN_REF_BMZ_SKIN_PROFILE_IR), Some(2));
    assert_eq!(timer(&state), Some(120));
    state.select_skin_profiles = None;
    for id in SKIN_REF_BMZ_SKIN_PROFILE_CONTENTS..=SKIN_REF_BMZ_SKIN_PROFILE_IR {
        assert_eq!(number(&state, id), None);
    }
    assert_eq!(timer(&state), None);
}

#[test]
fn target_list_goes_on_with_the_rivals_only_when_present() {
    let text_state = SkinTextState { target: "RANK_AAA", ..Default::default() };
    let mut state = SkinDrawState {
        select_screen: true,
        select_target_row: target_list_row("RANK_AAA"),
        ..Default::default()
    };
    assert_eq!(skin_state_number(SKIN_REF_BMZ_TARGET_LIST_INDEX, &state), None);
    assert_eq!(skin_main_state_text(3, Some(&state), &text_state), "RANK AAA");
    let rivals = |active| {
        Some(std::sync::Arc::new(crate::scene::SelectTargetRivalsSnapshot {
            names: vec!["ALPHA".into(), "BETA".into()],
            active,
        }))
    };
    state.select_target_rivals = rivals(None);
    assert_eq!(skin_state_number(SKIN_REF_BMZ_TARGET_LIST_INDEX, &state), Some(5));
    assert_eq!(skin_state_number(SKIN_REF_BMZ_TARGET_LIST_COUNT, &state), Some(15));
    assert_eq!(skin_main_state_text(210, Some(&state), &text_state), "RANK MAX-");
    state.select_target_rivals = rivals(Some(1));
    assert_eq!(skin_state_number(SKIN_REF_BMZ_TARGET_LIST_INDEX, &state), Some(14));
    let text = |id| skin_main_state_text(id, Some(&state), &text_state);
    assert_eq!([text(3), text(209), text(210)], ["BETA", "ALPHA", "NO TARGET"]);
}

#[test]
fn setting_menu_rows_and_selected_choices_reach_numbers_and_texts() {
    use crate::scene::{SettingMenuRow, SettingMenuSnapshot};
    let text_state = SkinTextState::default();
    let mut state = SkinDrawState { select_screen: true, ..Default::default() };
    assert_eq!(skin_state_number(SKIN_REF_BMZ_SETTING_MENU_COUNT, &state), None);
    let ghost = SettingMenuRow {
        label: "AAA".into(),
        value: 1,
        choices: vec!["OFF".into(), "AAA".into()],
        editable: true,
    };
    let green = SettingMenuRow { label: "300".into(), value: 300, editable: true, ..ghost.clone() };
    let green = SettingMenuRow { choices: Vec::new(), ..green };
    state.select_setting_menu =
        Some(std::sync::Arc::new(SettingMenuSnapshot { index: 0, rows: vec![ghost, green] }));
    let number = |id| skin_state_number(id, &state);
    assert_eq!(
        [20_780, 20_781, 20_782, 20_783, 20_784, 20_801].map(number),
        [Some(0), Some(2), Some(1), Some(2), Some(1), Some(300)]
    );
    assert_eq!(number(20_802), None);
    let text = |id| skin_main_state_text(id, Some(&state), &text_state);
    assert_eq!(
        [20_800, 20_801, 20_870, 20_871, 20_872].map(text),
        ["AAA", "300", "OFF", "AAA", ""]
    );
}
