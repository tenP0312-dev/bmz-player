//! BMZ extension: IR ranking and ghost 2 / ghost 3 on the Play screen.

use super::*;
use crate::snapshot::{
    PlayGhostTarget, PlayIrError, PlayIrRanking, PlayIrRankingEntry, PlayIrState, PlayIrStatus,
};
use bmz_core::time::TimeUs;
use std::sync::Arc;

fn entry(rank: u32, name: &str, ex_score: u32, is_self: bool) -> PlayIrRankingEntry {
    PlayIrRankingEntry { rank, name: name.to_string(), ex_score, is_self }
}

/// A chart of 100 notes (max EX 200) with fictional players.
fn ranking() -> Arc<PlayIrRanking> {
    Arc::new(PlayIrRanking::new(
        vec![
            entry(1, "Alpha", 190, false),
            entry(2, "Bravo", 160, false),
            entry(3, "Me", 150, true),
            entry(4, "Charlie", 100, false),
        ],
        4,
        true,
    ))
}

fn play_state(ex_score: u32, past_notes: u32) -> SkinDrawState {
    SkinDrawState {
        play_screen: true,
        total_notes: 100,
        past_notes,
        ex_score,
        play_ir_ranking: Some(ranking()),
        ..SkinDrawState::default()
    }
}

fn number(id: i32, state: &SkinDrawState) -> Option<i64> {
    skin_state_number(id, state)
}

#[test]
fn estimated_rank_compares_the_same_progress_and_skips_the_own_record() {
    // Half way: the others are worth 95, 80, 50. My own old record (150) is not counted.
    let state = play_state(90, 50);
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_RANK, &state), Some(2));
    // Participants: the 3 others + me (the reported total of 4 already includes my record).
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_TOTAL, &state), Some(4));
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_RANK, &play_state(96, 50)), Some(1));
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_RANK, &play_state(40, 50)), Some(4));
    // A tie ranks the player above the other participant.
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_RANK, &play_state(95, 50)), Some(1));
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_RANK, &play_state(80, 50)), Some(2));
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_RANK, &play_state(79, 50)), Some(3));
    // Before the first note everyone is worth 0, so the player is first.
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_RANK, &play_state(0, 0)), Some(1));
    // At the end the final scores are compared.
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_RANK, &play_state(170, 100)), Some(2));
}

#[test]
fn participants_count_a_player_without_an_ir_record_and_a_truncated_list() {
    let mut state = play_state(10, 50);
    state.play_ir_ranking = Some(Arc::new(PlayIrRanking::new(
        vec![entry(1, "Alpha", 190, false), entry(2, "Bravo", 160, false)],
        10,
        false,
    )));
    // 10 others + me. Only 2 rows are known, so the rank stops at "rows in hand + 1".
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_TOTAL, &state), Some(11));
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_RANK, &state), Some(3));
    // An empty list that did load: the player is the only participant.
    state.play_ir_ranking = Some(Arc::new(PlayIrRanking::default()));
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_TOTAL, &state), Some(1));
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_RANK, &state), Some(1));
}

#[test]
fn without_a_list_the_numbers_are_zero_and_off_play_they_have_no_value() {
    let mut state = play_state(90, 50);
    state.play_ir_ranking = None;
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_RANK, &state), Some(0));
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_TOTAL, &state), Some(0));
    assert!(!test_skin_op(SKIN_OPTION_BMZ_PLAY_IR_AVAILABLE, &[], &state));
    assert!(test_skin_op(SKIN_OPTION_BMZ_PLAY_IR_AVAILABLE, &[], &play_state(0, 0)));
    let off_play = SkinDrawState { play_ir_ranking: Some(ranking()), ..SkinDrawState::default() };
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_RANK, &off_play), None);
    assert!(!test_skin_op(SKIN_OPTION_BMZ_PLAY_IR_AVAILABLE, &[], &off_play));
}

#[test]
fn ghost_numbers_give_the_pace_difference_and_the_target() {
    let mut state = play_state(90, 50);
    state.play_ghost_targets = [
        Some(PlayGhostTarget { name: "RANK AAA".to_string(), ex_score: 178 }),
        Some(PlayGhostTarget { name: "Alpha".to_string(), ex_score: 190 }),
    ];
    // Ghost 2 at half way is 89; ghost 3 is 95.
    assert_eq!(number(SKIN_REF_BMZ_GHOST2_EX, &state), Some(89));
    assert_eq!(number(SKIN_REF_BMZ_GHOST2_DIFF, &state), Some(1));
    assert_eq!(number(SKIN_REF_BMZ_GHOST2_TARGET_EX, &state), Some(178));
    assert_eq!(number(SKIN_REF_BMZ_GHOST3_EX, &state), Some(95));
    assert_eq!(number(SKIN_REF_BMZ_GHOST3_DIFF, &state), Some(-5));
    assert_eq!(number(SKIN_REF_BMZ_GHOST3_TARGET_EX, &state), Some(190));
    assert!(test_skin_op(SKIN_OPTION_BMZ_GHOST2_ACTIVE, &[], &state));
    assert!(test_skin_op(SKIN_OPTION_BMZ_GHOST3_ACTIVE, &[], &state));

    // The same pace formula as the target's pace difference (number 153); 151 stays the
    // target's final EX.
    state.target_ex_score = Some(178);
    assert_eq!(number(153, &state), number(SKIN_REF_BMZ_GHOST2_DIFF, &state));
    assert_eq!(number(151, &state), number(SKIN_REF_BMZ_GHOST2_TARGET_EX, &state));

    let text_state = SkinTextState::default();
    assert_eq!(
        skin_main_state_text(SKIN_TEXT_BMZ_GHOST2_NAME, Some(&state), &text_state),
        "RANK AAA"
    );
    assert_eq!(skin_main_state_text(SKIN_TEXT_BMZ_GHOST3_NAME, Some(&state), &text_state), "Alpha");
}

#[test]
fn a_ghost_without_a_target_is_zero_and_empty() {
    let mut state = play_state(90, 50);
    state.play_ghost_targets = [None, Some(PlayGhostTarget { name: "X".into(), ex_score: 100 })];
    assert_eq!(number(SKIN_REF_BMZ_GHOST2_EX, &state), Some(0));
    assert_eq!(number(SKIN_REF_BMZ_GHOST2_DIFF, &state), Some(0));
    assert_eq!(number(SKIN_REF_BMZ_GHOST2_TARGET_EX, &state), Some(0));
    assert!(!test_skin_op(SKIN_OPTION_BMZ_GHOST2_ACTIVE, &[], &state));
    assert!(test_skin_op(SKIN_OPTION_BMZ_GHOST3_ACTIVE, &[], &state));
    assert_eq!(
        skin_main_state_text(SKIN_TEXT_BMZ_GHOST2_NAME, Some(&state), &SkinTextState::default()),
        ""
    );
}

#[test]
fn the_ids_do_not_overlap_beatoraja_numbers() {
    // beatoraja's IR rank / total player stay as they were: no value on Play.
    let state = play_state(90, 50);
    assert_eq!(number(179, &state), None);
    assert_eq!(number(180, &state), None);
}

/// The state options and numbers for one fetch state.
fn status_state(
    state: PlayIrState,
    error: PlayIrError,
    list: Option<Arc<PlayIrRanking>>,
) -> SkinDrawState {
    let mut draw = play_state(0, 0);
    draw.play_ir_ranking = list;
    draw.play_ir_status = PlayIrStatus { state, error, message: None, resolved_at: None };
    draw
}

#[test]
fn exactly_one_fetch_state_option_is_on_during_play() {
    const STATES: [i32; 4] = [
        SKIN_OPTION_BMZ_PLAY_IR_STATE_OFF,
        SKIN_OPTION_BMZ_PLAY_IR_STATE_LOADING,
        SKIN_OPTION_BMZ_PLAY_IR_STATE_READY,
        SKIN_OPTION_BMZ_PLAY_IR_STATE_FAILED,
    ];
    for (index, state) in
        [PlayIrState::Off, PlayIrState::Loading, PlayIrState::Ready, PlayIrState::Failed]
            .into_iter()
            .enumerate()
    {
        let draw = status_state(state, PlayIrError::None, None);
        let on: Vec<bool> = STATES.iter().map(|&op| test_skin_op(op, &[], &draw)).collect();
        assert_eq!(on, (0..4).map(|i| i == index).collect::<Vec<_>>(), "{state:?}");
        assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_STATE, &draw), Some(index as i64));
        let off_play = SkinDrawState { play_screen: false, ..draw };
        assert!(STATES.iter().all(|&op| !test_skin_op(op, &[], &off_play)));
        assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_STATE, &off_play), None);
        let result = SkinDrawState { result_play_ir: true, ..off_play };
        let on: Vec<bool> = STATES.iter().map(|&op| test_skin_op(op, &[], &result)).collect();
        assert_eq!(on, (0..4).map(|i| i == index).collect::<Vec<_>>(), "{state:?}");
    }
}

#[test]
fn the_result_keeps_the_list_and_ranks_the_final_score() {
    let crate::scene::AppSceneSnapshot::Result(mut snapshot) = crate::sample::sample_result_scene()
    else {
        panic!("sample result scene");
    };
    (snapshot.ex_score, snapshot.total_notes) = (185, 100);
    let state = |snapshot: &_| crate::plan::result_skin_draw_state(snapshot, 0);
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_RANK, &state(&snapshot)), None);
    snapshot.play_ir = Some(crate::scene::ResultPlayIr {
        ranking: Some(Arc::new(PlayIrRanking::new(
            vec![entry(1, "Alpha", 190, false), entry(2, "Me", 180, true)],
            2,
            true,
        ))),
        status: Default::default(),
    });
    let draw = state(&snapshot);
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_RANK, &draw), Some(2));
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_TOTAL, &draw), Some(2));
}

#[test]
fn provisional_truncated_and_empty_describe_the_list_in_hand() {
    let flags = |draw: &SkinDrawState| {
        [
            SKIN_OPTION_BMZ_PLAY_IR_PROVISIONAL,
            SKIN_OPTION_BMZ_PLAY_IR_TRUNCATED,
            SKIN_OPTION_BMZ_PLAY_IR_EMPTY,
        ]
        .map(|op| test_skin_op(op, &[], draw))
    };
    let cut = Arc::new(PlayIrRanking::new(vec![entry(1, "Alpha", 190, false)], 10, false));
    let none = Arc::new(PlayIrRanking::default());
    for state in [PlayIrState::Loading, PlayIrState::Failed] {
        let draw = status_state(state, PlayIrError::None, Some(cut.clone()));
        assert_eq!(flags(&draw), [true, true, false]);
        assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_ROWS, &draw), Some(1));
        assert_eq!(flags(&status_state(state, PlayIrError::None, None)), [false, false, false]);
    }
    let ready = status_state(PlayIrState::Ready, PlayIrError::None, Some(ranking()));
    assert_eq!(flags(&ready), [false, false, false]);
    let empty = status_state(PlayIrState::Ready, PlayIrError::None, Some(none));
    assert_eq!(flags(&empty), [false, false, true]);
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_ROWS, &empty), Some(0));
    let failed = status_state(PlayIrState::Failed, PlayIrError::Busy, None);
    assert_eq!(number(SKIN_REF_BMZ_PLAY_IR_ERROR, &failed), Some(3));
}

#[test]
fn fetch_timers_start_when_the_state_was_settled() {
    let mut draw = status_state(PlayIrState::Ready, PlayIrError::None, Some(ranking()));
    draw.elapsed_ms = 5_000;
    // Still loading screen: no start time, no timer.
    assert_eq!(lua_main_state_timer(SKIN_TIMER_BMZ_PLAY_IR_READY, &draw), None);
    draw.play_ir_status.resolved_at = Some(TimeUs(3_000_000));
    assert_eq!(lua_main_state_timer(SKIN_TIMER_BMZ_PLAY_IR_READY, &draw), Some(2_000));
    assert_eq!(lua_main_state_timer(SKIN_TIMER_BMZ_PLAY_IR_FAILED, &draw), None);
    draw.play_ir_status.state = PlayIrState::Failed;
    assert_eq!(lua_main_state_timer(SKIN_TIMER_BMZ_PLAY_IR_READY, &draw), None);
    assert_eq!(lua_main_state_timer(SKIN_TIMER_BMZ_PLAY_IR_FAILED, &draw), Some(2_000));
}
