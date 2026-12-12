use super::*;

use crate::scene::FrontSnapshot;

/// The skin type that draws this snapshot's screen.
pub(crate) fn front_skin_type(snapshot: &FrontSnapshot) -> i32 {
    if !snapshot.screen.skinned {
        // どのスキンtypeにも一致しない: 背景だけを描く。
        i32::MIN
    } else if snapshot.screen.mode_select {
        crate::skin::SKIN_TYPE_BMZ_MODE_SELECT
    } else {
        crate::skin::SKIN_TYPE_BMZ_TITLE
    }
}

pub(crate) fn front_skin_draw_state(snapshot: &FrontSnapshot) -> crate::skin::SkinDrawState {
    crate::skin::SkinDrawState {
        screen_size: snapshot.screen_size,
        elapsed_ms: snapshot.screen.enter_ms,
        system_message_visible: !snapshot.overlay.system_message.is_empty(),
        front: Some(Arc::new(snapshot.screen.clone())),
        ..crate::skin::SkinDrawState::default()
    }
}

/// Draws the title / mode select skin. An empty plan means "no usable skin": the app
/// then draws the built-in screen over the background.
pub(super) fn plan_front(
    snapshot: &FrontSnapshot,
    skin: &SkinContext,
    dynamic_timers: &mut crate::skin::DynamicTimerRuntime,
) -> DrawPlan {
    let Some(input) = skin
        .document()
        .filter(|document| document.skin_type == front_skin_type(snapshot))
        .map(|document| document.input)
    else {
        return DrawPlan { clear: Color::rgb(0.04, 0.05, 0.09), commands: Vec::new() };
    };
    let mut commands = Vec::new();
    let mut state = front_skin_draw_state(snapshot);
    let elapsed_ms = state.elapsed_ms;
    state.start_input_ms = dynamic_timers.start_input_elapsed_ms(elapsed_ms, input);
    advance_skin_dynamic_timers(skin, dynamic_timers, &mut state, elapsed_ms);
    let text = SkinTextState {
        system_message: &snapshot.overlay.system_message,
        ..SkinTextState::default()
    };
    let items = skin.static_document_items_for_state_and_text(&state, &text);
    crate::skin::append_skin_render_items(&mut commands, &items);
    DrawPlan { clear: Color::rgb(0.0, 0.0, 0.0), commands }
}
