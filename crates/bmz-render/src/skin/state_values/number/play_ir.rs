//! BMZ extension values for the Play screen: the IR list fetched before the play
//! (estimated rank, participants) and the ghost 2 / ghost 3 targets.

use super::*;
use crate::snapshot::project_ex_at_progress;
use bmz_skin_document::{
    SKIN_OPTION_BMZ_GHOST2_ACTIVE, SKIN_OPTION_BMZ_GHOST3_ACTIVE,
    SKIN_OPTION_BMZ_PLAY_IR_AVAILABLE, SKIN_REF_BMZ_GHOST2_EX, SKIN_REF_BMZ_GHOST2_TARGET_EX,
    SKIN_REF_BMZ_GHOST3_EX, SKIN_REF_BMZ_GHOST3_TARGET_EX, SKIN_REF_BMZ_PLAY_IR_RANK,
    SKIN_REF_BMZ_PLAY_IR_TOTAL, SKIN_TEXT_BMZ_GHOST2_NAME, SKIN_TEXT_BMZ_GHOST3_NAME,
};

/// True for the numbers of this block. Outside Play they have no value.
pub(in crate::skin) fn is_play_ir_number(ref_id: i32) -> bool {
    matches!(
        ref_id,
        SKIN_REF_BMZ_PLAY_IR_RANK
            | SKIN_REF_BMZ_PLAY_IR_TOTAL
            | SKIN_REF_BMZ_GHOST2_EX..=SKIN_REF_BMZ_GHOST2_TARGET_EX
            | SKIN_REF_BMZ_GHOST3_EX..=SKIN_REF_BMZ_GHOST3_TARGET_EX
    )
}

/// Without a list or a target the numbers are 0, not hidden.
pub(in crate::skin) fn play_ir_number(ref_id: i32, state: &SkinDrawState) -> Option<i64> {
    if !state.play_screen {
        return None;
    }
    let (ghost, offset) = match ref_id {
        SKIN_REF_BMZ_PLAY_IR_RANK => {
            return Some(state.play_ir_ranking.as_ref().map_or(0, |ranking| {
                i64::from(ranking.estimated_rank(
                    state.ex_score,
                    state.past_notes,
                    state.total_notes,
                ))
            }));
        }
        SKIN_REF_BMZ_PLAY_IR_TOTAL => {
            return Some(
                state
                    .play_ir_ranking
                    .as_ref()
                    .map_or(0, |ranking| i64::from(ranking.participants())),
            );
        }
        SKIN_REF_BMZ_GHOST2_EX..=SKIN_REF_BMZ_GHOST2_TARGET_EX => {
            (0, ref_id - SKIN_REF_BMZ_GHOST2_EX)
        }
        _ => (1, ref_id - SKIN_REF_BMZ_GHOST3_EX),
    };
    let Some(target) = state.play_ghost_targets[ghost].as_ref() else {
        return Some(0);
    };
    let at_progress = project_ex_at_progress(target.ex_score, state.past_notes, state.total_notes);
    Some(match offset {
        0 => i64::from(at_progress),
        1 => i64::from(state.ex_score) - i64::from(at_progress),
        _ => i64::from(target.ex_score),
    })
}

pub(in crate::skin) fn play_ir_text(ref_id: i32, state: &SkinDrawState) -> String {
    let ghost = usize::from(ref_id == SKIN_TEXT_BMZ_GHOST3_NAME);
    debug_assert!(matches!(ref_id, SKIN_TEXT_BMZ_GHOST2_NAME | SKIN_TEXT_BMZ_GHOST3_NAME));
    state.play_ghost_targets[ghost].as_ref().map(|target| target.name.clone()).unwrap_or_default()
}

pub(in crate::skin) fn play_ir_option(op: i32, state: &SkinDrawState) -> bool {
    if !state.play_screen {
        return false;
    }
    match op {
        SKIN_OPTION_BMZ_PLAY_IR_AVAILABLE => state.play_ir_ranking.is_some(),
        SKIN_OPTION_BMZ_GHOST2_ACTIVE => state.play_ghost_targets[0].is_some(),
        SKIN_OPTION_BMZ_GHOST3_ACTIVE => state.play_ghost_targets[1].is_some(),
        _ => false,
    }
}
