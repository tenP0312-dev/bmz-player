//! E4 hold + 皿のページ移動に使う、回転量の判定。

use std::time::{Duration, Instant};

/// アナログ皿の1回の回転（途切れるまで）を、1回の操作へ変える。
#[derive(Debug, Default)]
pub(in crate::app) struct FlickDetector {
    buffer: i32,
    last_tick_at: Option<Instant>,
    fired: bool,
}

impl FlickDetector {
    /// 回転量がしきい値に届いた最初のtickだけ、方向（+1 / -1）を返す。
    /// 回転が `idle_after` 以上途切れたら、次の回転として数え直す。
    pub(in crate::app) fn push(
        &mut self,
        delta: i32,
        now: Instant,
        threshold: i32,
        idle_after: Duration,
    ) -> Option<i32> {
        let idle =
            self.last_tick_at.is_none_or(|last| now.saturating_duration_since(last) > idle_after);
        self.last_tick_at = Some(now);
        if idle {
            self.buffer = 0;
            self.fired = false;
        }
        if self.fired {
            return None;
        }
        self.buffer += delta;
        if self.buffer.abs() < threshold.max(1) {
            return None;
        }
        self.fired = true;
        Some(self.buffer.signum())
    }

    pub(in crate::app) fn reset(&mut self) {
        *self = Self::default();
    }
}
