//! 表示されるまでの遅れ（present 遅延）の推定と、描画時刻への加算。
//!
//! 譜面位置は描画を組み立てる前に 1 回読んだ音声時計で決まる。画面に出るのはその後で、
//! Fifo（VSync ON）では `get_current_texture` の待ちと、drawable の数ぶんの vblank が加わる。
//! この遅れを推定して描画の時刻に足し、ユーザーの表示オフセットとは別に自動で補正する。
//! 判定・音の時計には触れない（表示専用）。仕様は docs/frame-pacing.md の
//! 「表示遅延の自動補正」を参照する。

use std::time::Duration;

use bmz_core::time::TimeUs;

/// 補正量の上限。Fifo で drawable が 3 枚・60Hz のときの遅れ（約 50ms）に余裕を足した値。
pub const MAX_COMPENSATION_US: i64 = 80_000;
/// 1 回の `get_current_texture` の待ちとして受け入れる上限。resize や復旧の停止で平均が跳ねないようにする。
const MAX_ACQUIRE_SAMPLE_US: u64 = 50_000;
/// 待ち時間の移動平均の係数（新しい値の重み）。約 16 フレームで追従する。
const ACQUIRE_EWMA_ALPHA: f64 = 1.0 / 16.0;
/// 1 回の更新で補正量が動く上限（µs）。120FPS では 1 秒で約 24ms。
/// 時刻は単調化されるため、減らす向きでも映像が止まって見えない小さな値にする。
const MAX_STEP_US: i64 = 200;
/// 表示 Hz として受け入れる範囲。これ以外は取得失敗として扱う。
const MIN_REFRESH_HZ: f64 = 24.0;
const MAX_REFRESH_HZ: f64 = 540.0;

/// 補正の入力。present mode と drawable 数は設定済みの surface の実効値を渡す。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresentLatencyInputs {
    /// 実効の present mode が Fifo / FifoRelaxed のとき true。Immediate・Mailbox は補正しない。
    pub vsync_queued: bool,
    /// surface の `desired_maximum_frame_latency`。
    pub frame_latency: u32,
    /// 表示 Hz。取得できないときは `None`。
    pub refresh_hz: Option<f64>,
}

/// present 遅延の推定器。描画 1 フレームごとに `observe` を呼び、`compensation_us` を時刻へ足す。
#[derive(Debug, Clone, Default)]
pub struct PresentLatencyEstimator {
    acquire_ewma_us: Option<f64>,
    applied_us: i64,
}

impl PresentLatencyEstimator {
    /// 1 フレームの `get_current_texture` の待ち（`RenderFrameTimings::surface_us`）と現在の表示条件を渡す。
    /// 戻り値は新しい補正量（µs）。
    pub fn observe(&mut self, acquire_us: u128, inputs: PresentLatencyInputs) -> i64 {
        let sample = acquire_us.min(u128::from(MAX_ACQUIRE_SAMPLE_US)) as f64;
        self.acquire_ewma_us = Some(match self.acquire_ewma_us {
            Some(previous) => previous + (sample - previous) * ACQUIRE_EWMA_ALPHA,
            None => sample,
        });
        let target = self.target_us(inputs);
        let step = (target - self.applied_us).clamp(-MAX_STEP_US, MAX_STEP_US);
        self.applied_us += step;
        self.applied_us
    }

    /// 平滑化前の目標値（µs）。
    pub fn target_us(&self, inputs: PresentLatencyInputs) -> i64 {
        if !inputs.vsync_queued {
            return 0;
        }
        let acquire = self.acquire_ewma_us.unwrap_or(0.0);
        // 表示 Hz が取れないときは drawable 数ぶんの項を足さず、測定できた待ちだけを補正する。
        // 補正が足りない側に倒す（多すぎると譜面が早く見えるため）。
        let queued = vblank_us(inputs.refresh_hz)
            .map_or(0.0, |vblank| f64::from(inputs.frame_latency) * vblank);
        ((acquire + queued).round() as i64).clamp(0, MAX_COMPENSATION_US)
    }

    /// 現在適用中の補正量（µs）。
    pub fn compensation_us(&self) -> i64 {
        self.applied_us
    }

    /// 移動平均した待ち時間（µs）。ログ用。
    pub fn acquire_ewma_us(&self) -> Option<i64> {
        self.acquire_ewma_us.map(|value| value.round() as i64)
    }

    /// 補正を止める（設定 OFF、シーン離脱、Immediate への切り替え）。平均も捨てる。
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// vblank 間隔（µs）。範囲外の Hz は取得失敗として `None`。
pub fn vblank_us(refresh_hz: Option<f64>) -> Option<f64> {
    refresh_hz
        .filter(|hz| hz.is_finite() && (MIN_REFRESH_HZ..=MAX_REFRESH_HZ).contains(hz))
        .map(|hz| Duration::from_secs(1).as_micros() as f64 / hz)
}

/// 描画に使う時刻へ補正量を足す。表示専用で、gameplay の時計は変えない。
pub fn compensated_time(now: TimeUs, compensation_us: i64) -> TimeUs {
    TimeUs(now.0.saturating_add(compensation_us.clamp(0, MAX_COMPENSATION_US)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HZ60: Option<f64> = Some(60.0);

    fn fifo(frame_latency: u32, refresh_hz: Option<f64>) -> PresentLatencyInputs {
        PresentLatencyInputs { vsync_queued: true, frame_latency, refresh_hz }
    }

    fn settle(
        estimator: &mut PresentLatencyEstimator,
        acquire_us: u128,
        inputs: PresentLatencyInputs,
    ) {
        for _ in 0..2_000 {
            estimator.observe(acquire_us, inputs);
        }
    }

    #[test]
    fn fifo_target_is_acquire_wait_plus_latency_times_vblank() {
        let mut estimator = PresentLatencyEstimator::default();
        let inputs = fifo(1, HZ60);
        settle(&mut estimator, 8_000, inputs);
        // 8ms + 1 * 16.667ms
        let target = estimator.target_us(inputs);
        assert!((target - 24_667).abs() <= 1, "{target}");
        assert_eq!(estimator.compensation_us(), target);

        let inputs = fifo(2, HZ60);
        settle(&mut estimator, 8_000, inputs);
        assert!((estimator.compensation_us() - 41_333).abs() <= 1);
    }

    #[test]
    fn immediate_and_mailbox_are_not_compensated() {
        let mut estimator = PresentLatencyEstimator::default();
        let inputs =
            PresentLatencyInputs { vsync_queued: false, frame_latency: 2, refresh_hz: HZ60 };
        settle(&mut estimator, 8_000, inputs);
        assert_eq!(estimator.compensation_us(), 0);
    }

    #[test]
    fn unknown_refresh_rate_uses_only_the_measured_wait() {
        let mut estimator = PresentLatencyEstimator::default();
        let inputs = fifo(2, None);
        settle(&mut estimator, 9_000, inputs);
        assert_eq!(estimator.compensation_us(), 9_000);
        for hz in [0.0, -1.0, f64::NAN, f64::INFINITY, 10.0, 10_000.0] {
            assert_eq!(vblank_us(Some(hz)), None, "{hz}");
        }
    }

    #[test]
    fn changes_are_slew_limited_and_capped() {
        let mut estimator = PresentLatencyEstimator::default();
        let inputs = fifo(2, HZ60);
        let first = estimator.observe(8_000, inputs);
        assert_eq!(first, MAX_STEP_US, "starts from 0 and ramps instead of jumping");
        let mut previous = first;
        for _ in 0..50 {
            let next = estimator.observe(8_000, inputs);
            assert!((next - previous).abs() <= MAX_STEP_US);
            previous = next;
        }
        // Huge stalls are clamped per sample and the output never exceeds the cap.
        let inputs = fifo(8, Some(24.0));
        settle(&mut estimator, 10_000_000, inputs);
        assert_eq!(estimator.compensation_us(), MAX_COMPENSATION_US);
    }

    #[test]
    fn a_single_stall_barely_moves_the_average() {
        let mut estimator = PresentLatencyEstimator::default();
        let inputs = fifo(1, HZ60);
        settle(&mut estimator, 8_000, inputs);
        let before = estimator.acquire_ewma_us().unwrap();
        estimator.observe(5_000_000, inputs);
        let after = estimator.acquire_ewma_us().unwrap();
        assert!(after - before <= (MAX_ACQUIRE_SAMPLE_US as f64 * ACQUIRE_EWMA_ALPHA) as i64 + 1);
    }

    #[test]
    fn reset_drops_the_average_and_the_applied_value() {
        let mut estimator = PresentLatencyEstimator::default();
        settle(&mut estimator, 8_000, fifo(1, HZ60));
        estimator.reset();
        assert_eq!(estimator.compensation_us(), 0);
        assert_eq!(estimator.acquire_ewma_us(), None);
    }

    #[test]
    fn compensated_time_adds_to_the_render_time_and_saturates() {
        assert_eq!(compensated_time(TimeUs(1_000_000), 25_000), TimeUs(1_025_000));
        assert_eq!(compensated_time(TimeUs(-3_000_000), 25_000), TimeUs(-2_975_000));
        assert_eq!(compensated_time(TimeUs(1_000_000), 0), TimeUs(1_000_000));
        assert_eq!(compensated_time(TimeUs(1_000_000), -5_000), TimeUs(1_000_000));
        assert_eq!(compensated_time(TimeUs(i64::MAX), 25_000), TimeUs(i64::MAX));
        assert_eq!(
            compensated_time(TimeUs(0), i64::MAX),
            TimeUs(MAX_COMPENSATION_US),
            "an out-of-range value is capped"
        );
    }
}
