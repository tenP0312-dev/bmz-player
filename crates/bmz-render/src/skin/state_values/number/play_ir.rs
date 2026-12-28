//! BMZ extension values for the Play screen: the IR list fetched before the play
//! (estimated rank, participants) and the ghost 2 / ghost 3 targets.

use super::*;
use crate::snapshot::PlayIrState;
use crate::snapshot::project_ex_at_progress;
use bmz_skin_document::{
    SKIN_OPTION_BMZ_GHOST2_ACTIVE, SKIN_OPTION_BMZ_GHOST3_ACTIVE,
    SKIN_OPTION_BMZ_PLAY_IR_AVAILABLE, SKIN_OPTION_BMZ_PLAY_IR_EMPTY,
    SKIN_OPTION_BMZ_PLAY_IR_PROVISIONAL, SKIN_OPTION_BMZ_PLAY_IR_STATE_FAILED,
    SKIN_OPTION_BMZ_PLAY_IR_STATE_LOADING, SKIN_OPTION_BMZ_PLAY_IR_STATE_OFF,
    SKIN_OPTION_BMZ_PLAY_IR_STATE_READY, SKIN_OPTION_BMZ_PLAY_IR_TRUNCATED, SKIN_REF_BMZ_GHOST2_EX,
    SKIN_REF_BMZ_GHOST2_TARGET_EX, SKIN_REF_BMZ_GHOST3_EX, SKIN_REF_BMZ_GHOST3_TARGET_EX,
    SKIN_REF_BMZ_PLAY_IR_ERROR, SKIN_REF_BMZ_PLAY_IR_RANK, SKIN_REF_BMZ_PLAY_IR_ROWS,
    SKIN_REF_BMZ_PLAY_IR_STATE, SKIN_REF_BMZ_PLAY_IR_TOTAL, SKIN_TEXT_BMZ_GHOST2_NAME,
    SKIN_TEXT_BMZ_GHOST3_NAME, SKIN_TEXT_BMZ_PLAY_IR_MESSAGE,
};

/// True for the numbers of this block. Outside Play and the single-song Result they have no value.
pub(in crate::skin) fn is_play_ir_number(ref_id: i32) -> bool {
    matches!(
        ref_id,
        SKIN_REF_BMZ_PLAY_IR_RANK..=SKIN_REF_BMZ_PLAY_IR_ROWS
            | SKIN_REF_BMZ_GHOST2_EX..=SKIN_REF_BMZ_GHOST2_TARGET_EX
            | SKIN_REF_BMZ_GHOST3_EX..=SKIN_REF_BMZ_GHOST3_TARGET_EX
    )
}

impl SkinDrawState {
    /// Play, or the Result of the play whose IR list it keeps.
    pub fn has_play_ir(&self) -> bool {
        self.play_screen || self.result_play_ir
    }
}

/// Without a list or a target the numbers are 0, not hidden.
pub(in crate::skin) fn play_ir_number(ref_id: i32, state: &SkinDrawState) -> Option<i64> {
    if !state.has_play_ir() {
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
        SKIN_REF_BMZ_PLAY_IR_STATE => return Some(state.play_ir_status.state as i64),
        SKIN_REF_BMZ_PLAY_IR_ERROR => return Some(state.play_ir_status.error as i64),
        SKIN_REF_BMZ_PLAY_IR_ROWS => {
            return Some(
                state.play_ir_ranking.as_ref().map_or(0, |ranking| ranking.entries.len() as i64),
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
    if ref_id == SKIN_TEXT_BMZ_PLAY_IR_MESSAGE {
        return state.play_ir_status.message.as_deref().unwrap_or_default().to_string();
    }
    let ghost = usize::from(ref_id == SKIN_TEXT_BMZ_GHOST3_NAME);
    debug_assert!(matches!(ref_id, SKIN_TEXT_BMZ_GHOST2_NAME | SKIN_TEXT_BMZ_GHOST3_NAME));
    state.play_ghost_targets[ghost].as_ref().map(|target| target.name.clone()).unwrap_or_default()
}

pub(in crate::skin) fn play_ir_option(op: i32, state: &SkinDrawState) -> bool {
    if !state.has_play_ir() {
        return false;
    }
    let status = state.play_ir_status.state;
    match op {
        SKIN_OPTION_BMZ_PLAY_IR_AVAILABLE => state.play_ir_ranking.is_some(),
        SKIN_OPTION_BMZ_GHOST2_ACTIVE => state.play_ghost_targets[0].is_some(),
        SKIN_OPTION_BMZ_GHOST3_ACTIVE => state.play_ghost_targets[1].is_some(),
        SKIN_OPTION_BMZ_PLAY_IR_STATE_OFF => status == PlayIrState::Off,
        SKIN_OPTION_BMZ_PLAY_IR_STATE_LOADING => status == PlayIrState::Loading,
        SKIN_OPTION_BMZ_PLAY_IR_STATE_READY => status == PlayIrState::Ready,
        SKIN_OPTION_BMZ_PLAY_IR_STATE_FAILED => status == PlayIrState::Failed,
        SKIN_OPTION_BMZ_PLAY_IR_PROVISIONAL => {
            matches!(status, PlayIrState::Loading | PlayIrState::Failed)
                && state.play_ir_ranking.is_some()
        }
        SKIN_OPTION_BMZ_PLAY_IR_TRUNCATED => state
            .play_ir_ranking
            .as_ref()
            .is_some_and(|ranking| ranking.entries.len() < ranking.total as usize),
        SKIN_OPTION_BMZ_PLAY_IR_EMPTY => {
            status == PlayIrState::Ready
                && state
                    .play_ir_ranking
                    .as_ref()
                    .is_some_and(|ranking| ranking.entries.is_empty() && ranking.total == 0)
        }
        _ => false,
    }
}
