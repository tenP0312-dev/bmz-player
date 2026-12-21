//! BMZ extension: IR ranking and ghost 2 / ghost 3 on the Play screen.

use super::*;
use crate::snapshot::{PlayGhostTarget, PlayIrRanking, PlayIrRankingEntry};
use std::sync::Arc;

fn entry(rank: u32, name: &str, ex_score: u32, is_self: bool) -> PlayIrRankingEntry {
    PlayIrRankingEntry { rank, name: name.to_string(), ex_score, is_self }
}

/// A chart of 100 notes (max EX 200) with fictional players.
fn ranking() -> Arc<PlayIrRanking> {
    Arc::new(PlayIrRanking {
        entries: vec![
            entry(1, "Alpha", 190, false),
            entry(2, "Bravo", 160, false),
            entry(3, "Me", 150, true),
            entry(4, "Charlie", 100, false),
        ],
        total: 4,
        self_registered: true,
    })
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
    state.play_ir_ranking = Some(Arc::new(PlayIrRanking {
        entries: vec![entry(1, "Alpha", 190, false), entry(2, "Bravo", 160, false)],
        total: 10,
        self_registered: false,
    }));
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
