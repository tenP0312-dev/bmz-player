//! キーコンフィグが見る、機器の入力状態。押しているボタンを光らせ、
//! 回り続けている軸を入力待ちが拾わないようにする。

use std::collections::HashMap;
use std::time::{Duration, Instant};

use bmz_gameplay::input::backend::{DeviceId, PhysicalControl};

use crate::config::play_input::{gamepad_player_index, is_gamepad_device};

/// 軸がこの時間止まってから動いたら、新しい操作として扱う。
const AXIS_IDLE: Duration = Duration::from_millis(300);

#[derive(Debug, Default)]
pub(in crate::ui) struct KeyConfigInputMonitor {
    /// 押している入力と、その機器の 1P / 2P。
    held: HashMap<(DeviceId, PhysicalControl), Option<u32>>,
    axis_moved_at: HashMap<(DeviceId, String), Instant>,
}

impl KeyConfigInputMonitor {
    pub(in crate::ui) fn observe(
        &mut self,
        device: DeviceId,
        control: PhysicalControl,
        pressed: bool,
        player: Option<u32>,
    ) {
        if pressed {
            self.held.insert((device, control), player);
        } else {
            self.held.remove(&(device, control));
        }
    }

    pub(in crate::ui) fn release_all(&mut self) {
        self.held.clear();
    }

    /// 軸の動きが新しい操作なら true。動き続けている間や逆回転への折り返しは false。
    /// 軸でない入力は常に true。
    pub(in crate::ui) fn is_new_movement(
        &mut self,
        device: DeviceId,
        control: &str,
        now: Instant,
    ) -> bool {
        if !control.starts_with("Axis") {
            return true;
        }
        let axis = control.trim_end_matches(['+', '-']).to_string();
        let previous = self.axis_moved_at.insert((device, axis), now);
        previous.is_none_or(|at| now.saturating_duration_since(at) > AXIS_IDLE)
    }

    /// 割り当ての `device` / `control` を、いま押しているか。
    pub(in crate::ui) fn is_held(&self, device: &str, control: &str) -> bool {
        self.held.iter().any(|((_, physical), player)| match physical {
            PhysicalControl::KeyboardKey(name) => device == "keyboard" && name == control,
            PhysicalControl::Midi(name) => device == "midi" && name == control,
            PhysicalControl::GamepadButton(name) => {
                is_gamepad_device(device)
                    && name == control
                    && gamepad_player_index(device).is_none_or(|index| *player == Some(index))
            }
            PhysicalControl::HidButton(_) => false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spinning_axis_counts_once_until_it_stops() {
        let mut monitor = KeyConfigInputMonitor::default();
        let start = Instant::now();
        let device = DeviceId(16);
        assert!(monitor.is_new_movement(device, "Axis1+", start));
        for step in 1..10u64 {
            let at = start + Duration::from_millis(step * 100);
            let control = if step % 2 == 0 { "Axis1+" } else { "Axis1-" };
            assert!(!monitor.is_new_movement(device, control, at), "step {step}");
        }
        assert!(monitor.is_new_movement(device, "Axis1-", start + Duration::from_secs(2)));
        assert!(monitor.is_new_movement(device, "Button1", start));
        assert!(monitor.is_new_movement(device, "Button1", start));
    }

    #[test]
    fn held_controller_buttons_follow_the_player_of_the_binding() {
        let mut monitor = KeyConfigInputMonitor::default();
        let button = PhysicalControl::GamepadButton("Button1".into());
        monitor.observe(DeviceId(17), button.clone(), true, Some(2));
        assert!(monitor.is_held("gamepad", "Button1"));
        assert!(monitor.is_held("gamepad2", "Button1"));
        assert!(!monitor.is_held("gamepad1", "Button1"));
        assert!(!monitor.is_held("keyboard", "Button1"));
        monitor.observe(DeviceId(17), button, false, Some(2));
        assert!(!monitor.is_held("gamepad", "Button1"));
    }
}
