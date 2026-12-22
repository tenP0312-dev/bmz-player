//! マウスで皿（`[input] mouse_scratch`、既定 OFF）。
//!
//! プレイ中のカーソル移動を、皿の Up / Down の押下・解放にする。判定とチャタリング除去では
//! アナログ皿と同じ扱い（除去を通さない）。記録上のデバイス種別はキーボードにする。

use bmz_core::input::ScratchDirection;
use bmz_gameplay::input::backend::{
    DeviceInputEvent, DeviceTimestamp, InputBouncePolicy, PhysicalControl, monotonic_timestamp_ns,
};
use winit::dpi::PhysicalPosition;
use winit::window::CursorGrabMode;

use super::*;
use crate::config::profile_config::MouseScratchMode;
use crate::input::winit::{MOUSE_SCRATCH_DEVICE_ID, mouse_scratch_control_name};

/// カーソルを中央へ戻したあと、戻る前の位置のイベントを捨てる回数の上限。
const WARP_SKIP_LIMIT: u8 = 8;

/// 皿の押下・解放。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct MouseScratchEdge {
    pub(super) direction: ScratchDirection,
    pub(super) pressed: bool,
    pub(super) timestamp_ns: u128,
}

/// 移動量から押下・解放を作る。移動量は Up を正とする。
#[derive(Debug, Default)]
pub(super) struct MouseScratchState {
    held: Option<ScratchDirection>,
    /// 押し始め・折り返しまでに貯めた移動量。
    travel: f64,
    last_motion_ns: u128,
}

impl MouseScratchState {
    pub(super) fn motion(
        &mut self,
        delta: f64,
        now_ns: u128,
        distance: f64,
        stop_ns: u128,
    ) -> Vec<MouseScratchEdge> {
        let mut edges: Vec<_> = self.poll(now_ns, stop_ns).into_iter().collect();
        if delta == 0.0 || !delta.is_finite() {
            return edges;
        }
        if self.held.is_none() && now_ns.saturating_sub(self.last_motion_ns) >= stop_ns {
            self.travel = 0.0;
        }
        let direction = if delta > 0.0 { ScratchDirection::Up } else { ScratchDirection::Down };
        if self.held == Some(direction) {
            self.travel = 0.0;
            self.last_motion_ns = now_ns;
            return edges;
        }
        if self.travel * delta < 0.0 {
            self.travel = 0.0;
        }
        self.travel += delta;
        if self.held.is_none() {
            self.last_motion_ns = now_ns;
        }
        if self.travel.abs() >= distance {
            edges.extend(self.release(now_ns));
            self.held = Some(direction);
            self.last_motion_ns = now_ns;
            edges.push(MouseScratchEdge { direction, pressed: true, timestamp_ns: now_ns });
        }
        edges
    }

    /// 押している向きへの移動が `stop_ns` の間無ければ解放する。
    pub(super) fn poll(&mut self, now_ns: u128, stop_ns: u128) -> Option<MouseScratchEdge> {
        let released_at = self.last_motion_ns.saturating_add(stop_ns);
        if self.held.is_none() || now_ns < released_at {
            return None;
        }
        self.release(released_at)
    }

    pub(super) fn release(&mut self, timestamp_ns: u128) -> Option<MouseScratchEdge> {
        self.travel = 0.0;
        let direction = self.held.take()?;
        Some(MouseScratchEdge { direction, pressed: false, timestamp_ns })
    }
}

#[derive(Debug, Default)]
pub(super) struct MouseScratchRuntime {
    state: MouseScratchState,
    /// カーソルを取り込んでいる（隠して中央付近に保つ）。
    capturing: bool,
    last_position: Option<PhysicalPosition<f64>>,
    warp_skip: u8,
}

impl MouseScratchRuntime {
    pub(super) fn capturing(&self) -> bool {
        self.capturing
    }
}

impl WinitApp {
    /// フォーカスがあり、メニューもダイアログも出ていない、人が操作するプレイ中だけ効かせる。
    fn mouse_scratch_active(&self) -> bool {
        self.boot.profile_config.input.mouse_scratch != MouseScratchMode::Off
            && self.ui.focused
            && !self.ui.text_input.is_open()
            && !self.ui.egui.as_ref().is_some_and(|egui| egui.uses_system_cursor())
            && self.jobs.profile_change.is_none()
            && self.play_input_backend().is_some()
            && (self.play.active_play.is_some() || self.play.pending_play_start.is_some())
            && self.play.play_ending.is_none()
            && !self.active_play_uses_playback_rate_keys()
            && !self
                .play
                .practice_session
                .as_ref()
                .is_some_and(|session| session.phase == PracticePhase::Config)
    }

    /// 取り込みの開始・終了と、止まった皿の解放。毎フレーム呼ぶ。
    pub(super) fn advance_mouse_scratch(&mut self) {
        let active = self.mouse_scratch_active();
        if active != self.mouse_scratch.capturing {
            self.mouse_scratch.capturing = active;
            self.mouse_scratch.last_position = None;
            self.mouse_scratch.warp_skip = 0;
            if let Some(window) = &self.window {
                // 対応しない OS では何もしない（ウィンドウの端で止まる）。
                let grab = if active { CursorGrabMode::Confined } else { CursorGrabMode::None };
                let _ = window.set_cursor_grab(grab);
            }
        }
        let edge = if active {
            let stop_ns = self.mouse_scratch_stop_ns();
            self.mouse_scratch.state.poll(monotonic_timestamp_ns(), stop_ns)
        } else {
            self.mouse_scratch.state.release(monotonic_timestamp_ns())
        };
        if let Some(edge) = edge {
            self.apply_mouse_scratch_edge(edge);
        }
    }

    fn mouse_scratch_stop_ns(&self) -> u128 {
        u128::from(self.boot.profile_config.input.mouse_scratch_stop_ms) * 1_000_000
    }

    pub(super) fn route_mouse_scratch_motion(&mut self, position: PhysicalPosition<f64>) {
        self.advance_mouse_scratch();
        if !self.mouse_scratch.capturing {
            return;
        }
        let Some(window) = self.window.clone() else { return };
        let size = window.inner_size();
        let center =
            PhysicalPosition::new(f64::from(size.width) / 2.0, f64::from(size.height) / 2.0);
        let limit = f64::from(size.width.min(size.height)) / 4.0;
        let off_center =
            (position.x - center.x).abs() > limit || (position.y - center.y).abs() > limit;
        if self.mouse_scratch.warp_skip > 0 {
            // 中央へ戻す前に積まれたイベントは、移動量にしない。
            self.mouse_scratch.warp_skip -= 1;
            if off_center {
                return;
            }
            self.mouse_scratch.warp_skip = 0;
            self.mouse_scratch.last_position = Some(center);
        }
        let previous = self.mouse_scratch.last_position.replace(position);
        if off_center && window.set_cursor_position(center).is_ok() {
            self.mouse_scratch.last_position = None;
            self.mouse_scratch.warp_skip = WARP_SKIP_LIMIT;
        }
        let Some(previous) = previous else { return };
        let scale = window.scale_factor().max(f64::EPSILON);
        let delta = match self.boot.profile_config.input.mouse_scratch {
            MouseScratchMode::Off => return,
            // 画面の下向きが正なので、上への移動を Up にする。
            MouseScratchMode::Vertical => (previous.y - position.y) / scale,
            MouseScratchMode::Horizontal => (position.x - previous.x) / scale,
        };
        let distance = f64::from(self.boot.profile_config.input.mouse_scratch_distance.max(1));
        let stop_ns = self.mouse_scratch_stop_ns();
        for edge in
            self.mouse_scratch.state.motion(delta, monotonic_timestamp_ns(), distance, stop_ns)
        {
            self.apply_mouse_scratch_edge(edge);
        }
    }

    fn apply_mouse_scratch_edge(&mut self, edge: MouseScratchEdge) {
        let control =
            PhysicalControl::KeyboardKey(mouse_scratch_control_name(edge.direction).to_string());
        let timestamp = DeviceTimestamp::MonotonicNs(edge.timestamp_ns);
        let control_event = ControlInputEvent {
            device: MOUSE_SCRATCH_DEVICE_ID,
            physical: Some(control.clone()),
            pressed: edge.pressed,
            repeat: false,
            timestamp,
            synthesized_analog_axis: false,
        };
        self.input.track_control(&control_event);
        let input = self.resolve_control_event(control_event);
        self.route_play_device_input(DeviceInputEvent {
            device: MOUSE_SCRATCH_DEVICE_ID,
            control,
            kind: if edge.pressed { InputKind::Press } else { InputKind::Release },
            timestamp,
            bounce_policy: InputBouncePolicy::AnalogScratch,
        });
        // E1 / E2 と合わせた操作（レーンカバー等）は、皿のボタンと同じ経路。
        self.route_gamepad_button(&input);
    }
}

#[cfg(test)]
#[path = "mouse_scratch/tests.rs"]
mod tests;
