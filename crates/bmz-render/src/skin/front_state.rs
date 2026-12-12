//! Values the title / mode select skins read (BMZ extension, skin types 30 / 31).
//!
//! Every function takes the screen's values as `Option`: on any other screen the
//! numbers are 0, the options are false, the texts are empty and the timers are off.

use super::*;
use crate::scene::FrontScreenState;

pub(super) fn front_number(ref_id: i32, front: Option<&FrontScreenState>) -> i32 {
    let Some(front) = front else { return 0 };
    match ref_id {
        SKIN_REF_BMZ_FRONT_CURSOR => i32::try_from(front.cursor).unwrap_or(i32::MAX),
        SKIN_REF_BMZ_FRONT_ITEM_COUNT => i32::try_from(front.items.len()).unwrap_or(i32::MAX),
        SKIN_REF_BMZ_FRONT_STAGE => i32::from(front.mode_select),
        _ => 0,
    }
}

pub(super) fn front_option(op: i32, front: Option<&FrontScreenState>) -> bool {
    let Some(front) = front else { return false };
    match op {
        SKIN_OPTION_BMZ_FRONT_TITLE => !front.mode_select,
        SKIN_OPTION_BMZ_FRONT_MODE_SELECT => front.mode_select,
        SKIN_OPTION_BMZ_FRONT_NOTICE_VISIBLE => front.notice.is_some(),
        SKIN_OPTION_BMZ_FRONT_ITEM_AVAILABLE_BASE..=SKIN_OPTION_BMZ_FRONT_ITEM_AVAILABLE_LAST => {
            front
                .items
                .get((op - SKIN_OPTION_BMZ_FRONT_ITEM_AVAILABLE_BASE) as usize)
                .is_some_and(|item| item.available)
        }
        SKIN_OPTION_BMZ_FRONT_ITEM_SELECTED_BASE..=SKIN_OPTION_BMZ_FRONT_ITEM_SELECTED_LAST => {
            let index = (op - SKIN_OPTION_BMZ_FRONT_ITEM_SELECTED_BASE) as usize;
            // A refused item never holds the cursor, but the built-in screen draws it the same way.
            front.mode_select
                && front.cursor == index
                && front.items.get(index).is_some_and(|item| item.available)
        }
        _ => false,
    }
}

pub(super) fn front_text(ref_id: i32, front: Option<&FrontScreenState>) -> String {
    let Some(front) = front else { return String::new() };
    let item = |base: i32| front.items.get((ref_id - base) as usize);
    match ref_id {
        SKIN_TEXT_BMZ_FRONT_VERSION => front.version.clone(),
        SKIN_TEXT_BMZ_FRONT_NOTICE => front.notice.clone().unwrap_or_default(),
        SKIN_TEXT_BMZ_FRONT_PRESS_ANY => front.press_any.clone(),
        SKIN_TEXT_BMZ_FRONT_HINT => front.hint.clone(),
        SKIN_TEXT_BMZ_FRONT_HEADING => front.heading.clone(),
        r if (SKIN_TEXT_BMZ_FRONT_ITEM_LABEL_BASE..SKIN_TEXT_BMZ_FRONT_ITEM_LABEL_BASE + 8)
            .contains(&r) =>
        {
            { item(SKIN_TEXT_BMZ_FRONT_ITEM_LABEL_BASE).map(|item| item.label.clone()) }
                .unwrap_or_default()
        }
        r if (SKIN_TEXT_BMZ_FRONT_ITEM_DESCRIPTION_BASE
            ..SKIN_TEXT_BMZ_FRONT_ITEM_DESCRIPTION_BASE + 8)
            .contains(&r) =>
        {
            item(SKIN_TEXT_BMZ_FRONT_ITEM_DESCRIPTION_BASE)
                .map(|item| item.description.clone())
                .unwrap_or_default()
        }
        r if (SKIN_TEXT_BMZ_FRONT_ITEM_STATUS_BASE..=SKIN_TEXT_BMZ_FRONT_ITEM_STATUS_LAST)
            .contains(&r) =>
        {
            item(SKIN_TEXT_BMZ_FRONT_ITEM_STATUS_BASE)
                .and_then(|item| item.status.clone())
                .unwrap_or_default()
        }
        _ => String::new(),
    }
}

pub(super) fn front_timer(timer: i32, front: Option<&FrontScreenState>) -> Option<i32> {
    let front = front?;
    match timer {
        SKIN_TIMER_BMZ_FRONT_ENTER => Some(front.enter_ms),
        SKIN_TIMER_BMZ_FRONT_CURSOR_MOVED => front.cursor_moved_ms,
        SKIN_TIMER_BMZ_FRONT_DECIDED => front.decided_ms,
        _ => None,
    }
}
