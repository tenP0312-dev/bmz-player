use super::*;
use crate::config::play::lane_binding_for_chart;
use crate::config::profile_config::ProfileConfig;
use bmz_core::key_mode::InputKeyMode;
use bmz_core::lane::Lane;

const MS: u128 = 1_000_000;
const STOP: u128 = 150 * MS;

fn edge(direction: ScratchDirection, pressed: bool, ms: u128) -> MouseScratchEdge {
    MouseScratchEdge { direction, pressed, timestamp_ns: ms * MS }
}

#[test]
fn mouse_scratch_presses_after_distance_and_releases_when_stopped() {
    use ScratchDirection::Up;
    let mut state = MouseScratchState::default();
    assert!(state.motion(5.0, 1000 * MS, 12.0, STOP).is_empty());
    assert_eq!(state.motion(7.0, 1010 * MS, 12.0, STOP), [edge(Up, true, 1010)]);
    // 同じ向きに動いている間は押したまま。
    assert!(state.motion(1.0, 1100 * MS, 12.0, STOP).is_empty());
    assert_eq!(state.poll(1249 * MS, STOP), None);
    assert_eq!(state.poll(1300 * MS, STOP), Some(edge(Up, false, 1250)));
    assert_eq!(state.poll(1400 * MS, STOP), None);
}

#[test]
fn mouse_scratch_reverses_only_after_the_distance_the_other_way() {
    use ScratchDirection::{Down, Up};
    let mut state = MouseScratchState::default();
    state.motion(20.0, 1000 * MS, 12.0, STOP);
    assert!(state.motion(-6.0, 1010 * MS, 12.0, STOP).is_empty());
    assert_eq!(
        state.motion(-6.0, 1020 * MS, 12.0, STOP),
        [edge(Up, false, 1020), edge(Down, true, 1020)]
    );
    assert_eq!(state.release(1030 * MS), Some(edge(Down, false, 1030)));
    assert_eq!(state.release(1040 * MS), None);
}

#[test]
fn mouse_scratch_forgets_small_movements_after_a_pause() {
    let mut state = MouseScratchState::default();
    assert!(state.motion(8.0, 1000 * MS, 12.0, STOP).is_empty());
    assert!(state.motion(8.0, 1200 * MS, 12.0, STOP).is_empty());
}

#[test]
fn mouse_scratch_bindings_exist_only_when_enabled_and_for_scratch_modes() {
    let mut input = ProfileConfig::new_default("default", "Default", 0).input;
    let up =
        PhysicalControl::KeyboardKey(mouse_scratch_control_name(ScratchDirection::Up).to_string());
    let resolve = |input: &crate::config::profile_config::ProfileInputConfig, mode| {
        lane_binding_for_chart(input, mode).resolve_entry(MOUSE_SCRATCH_DEVICE_ID, &up)
    };
    assert_eq!(resolve(&input, InputKeyMode::K7), None);

    input.mouse_scratch = MouseScratchMode::Vertical;
    let entry = resolve(&input, InputKeyMode::K7).unwrap();
    assert_eq!(entry.lane, Lane::Scratch);
    assert_eq!(entry.scratch_direction, Some(ScratchDirection::Up));
    assert_eq!(resolve(&input, InputKeyMode::K14).map(|entry| entry.lane), Some(Lane::Scratch));
    assert_eq!(resolve(&input, InputKeyMode::K9), None);
}
