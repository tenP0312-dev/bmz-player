use std::collections::HashMap;

use bmz_core::input::InputKind;

use super::backend::{
    DeviceId, DeviceInputEvent, DeviceTimestamp, InputBouncePolicy, PhysicalControl,
};

/// チャタリング抑制のデバイス種別ごとの閾値。
///
/// 値が 0 のデバイス種別は、重複状態を含めて入力をそのまま通す。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputBounceConfig {
    pub keyboard_threshold_us: u64,
    pub controller_threshold_us: u64,
}

impl InputBounceConfig {
    pub const fn threshold_for(self, control: &PhysicalControl) -> u64 {
        match control {
            PhysicalControl::KeyboardKey(_) => self.keyboard_threshold_us,
            PhysicalControl::Midi(_) => 0,
            PhysicalControl::GamepadButton(_) | PhysicalControl::HidButton(_) => {
                self.controller_threshold_us
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct AcceptedState {
    kind: InputKind,
    timestamp_ns: Option<u128>,
}

/// 1 つの操作子で捨てた入力の件数と、判定に使った間隔の範囲。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct BounceStats {
    suppressed: u64,
    merged: u64,
    min_elapsed_us: u64,
    max_elapsed_us: u64,
}

impl BounceStats {
    fn observe(&mut self, elapsed_us: u64) {
        if self.suppressed + self.merged == 0 {
            self.min_elapsed_us = elapsed_us;
        }
        self.min_elapsed_us = self.min_elapsed_us.min(elapsed_us);
        self.max_elapsed_us = self.max_elapsed_us.max(elapsed_us);
    }
}

/// `(DeviceId, PhysicalControl)` ごとに受理済み状態を追跡するチャタリングフィルタ。
///
/// 捨てた入力は 1 件ずつでは DEBUG にだけ出し、破棄するとき（プレイ終了時など）に
/// 操作子ごとの件数と間隔を INFO の 1 行にまとめる。
#[derive(Debug, Default)]
pub struct InputBounceFilter {
    config: InputBounceConfig,
    accepted: HashMap<(DeviceId, PhysicalControl), AcceptedState>,
    merge_release: bool,
    pending_release: HashMap<(DeviceId, PhysicalControl), DeviceInputEvent>,
    stats: HashMap<(DeviceId, PhysicalControl), BounceStats>,
}

impl InputBounceFilter {
    pub fn new(config: InputBounceConfig) -> Self {
        Self {
            config,
            accepted: HashMap::new(),
            merge_release: false,
            pending_release: HashMap::new(),
            stats: HashMap::new(),
        }
    }

    pub fn config(&self) -> InputBounceConfig {
        self.config
    }

    pub fn set_config(&mut self, config: InputBounceConfig) {
        if self.config != config {
            self.config = config;
            self.accepted.clear();
        }
    }

    pub fn merge_release(&self) -> bool {
        self.merge_release
    }

    pub fn clear(&mut self) {
        self.accepted.clear();
        self.pending_release.clear();
    }

    /// 離しを閾値の間だけ待たせ、押し直しが来たら押下・離しの両方を捨てる（Issue #248）。
    pub fn set_merge_release(&mut self, merge: bool) {
        if self.merge_release != merge {
            self.merge_release = merge;
            self.clear();
        }
    }

    /// 1 回分の入力をまとめて通す。`now_ns` は入力を集めた時刻（monotonic ns）。
    ///
    /// `set_merge_release(true)` のとき、離しは閾値の間だけ待たせる。その間に同じ操作子の押下が来たら
    /// （押下→離し→押下のチャタリング）、離しも押し直しも捨てて、1 回の押下が続いているものにする。
    /// 待った離しは、閾値が過ぎたら元の時刻のまま出す。時刻が無い入力は、待たせず今までどおり通す。
    pub fn accept_batch(
        &mut self,
        events: Vec<DeviceInputEvent>,
        now_ns: u128,
    ) -> Vec<DeviceInputEvent> {
        if !self.merge_release {
            return events.into_iter().filter_map(|event| self.accept(event)).collect();
        }
        let mut out = Vec::new();
        for event in events {
            self.accept_merging(event, &mut out);
        }
        self.flush_pending_release(now_ns, &mut out);
        out
    }

    fn accept_merging(&mut self, event: DeviceInputEvent, out: &mut Vec<DeviceInputEvent>) {
        let bypass = matches!(
            event.bounce_policy,
            InputBouncePolicy::Bypass | InputBouncePolicy::AnalogScratch
        );
        let threshold_us = self.config.threshold_for(&event.control);
        let timestamp_ns = monotonic_timestamp(&event.timestamp);
        if bypass || threshold_us == 0 || timestamp_ns.is_none() {
            out.extend(self.accept(event));
            return;
        }
        let key = (event.device, event.control.clone());
        let Some(now_ns) = timestamp_ns else { return };
        if event.kind == InputKind::Press
            && let Some(pending) = self.pending_release.get(&key)
        {
            let pending_ns = monotonic_timestamp(&pending.timestamp).unwrap_or(now_ns);
            if let Some(elapsed_us) = elapsed_us(Some(pending_ns), Some(now_ns))
                && elapsed_us <= threshold_us
            {
                // 離しの前に押し直し：離しも押下も捨て、押している状態が続いているものにする。
                self.pending_release.remove(&key);
                self.accepted
                    .insert(key.clone(), AcceptedState { kind: InputKind::Press, timestamp_ns });
                tracing::debug!(
                    device = ?event.device,
                    control = ?event.control,
                    elapsed_us,
                    threshold_us,
                    "merged input bounce into a held press"
                );
                let stats = self.stats.entry(key).or_default();
                stats.observe(elapsed_us);
                stats.merged += 1;
                return;
            }
            // 閾値を過ぎた押し直し：待たせた離しを先に出す。
            if let Some(release) = self.pending_release.remove(&key) {
                out.push(release);
            }
        }
        let Some(accepted) = self.accept(event.clone()) else { return };
        if accepted.kind == InputKind::Release {
            self.pending_release.insert(key, accepted);
        } else {
            out.push(accepted);
        }
    }

    fn flush_pending_release(&mut self, now_ns: u128, out: &mut Vec<DeviceInputEvent>) {
        let due: Vec<_> = self
            .pending_release
            .iter()
            .filter(|(key, pending)| {
                let threshold_us = self.config.threshold_for(&key.1);
                elapsed_us(monotonic_timestamp(&pending.timestamp), Some(now_ns))
                    .is_none_or(|us| us > threshold_us)
            })
            .map(|(key, _)| key.clone())
            .collect();
        let mut released: Vec<_> =
            due.into_iter().filter_map(|key| self.pending_release.remove(&key)).collect();
        released.sort_by_key(|event| monotonic_timestamp(&event.timestamp));
        out.extend(released);
    }

    /// イベントを受理するべき場合に返す。
    ///
    /// monotonic timestamp が双方にある場合だけ、Release 直後の Press を閾値で
    /// 抑制する。時刻が欠落または逆行している場合は、状態重複の除外だけを行う。
    pub fn accept(&mut self, event: DeviceInputEvent) -> Option<DeviceInputEvent> {
        if matches!(
            event.bounce_policy,
            InputBouncePolicy::Bypass | InputBouncePolicy::AnalogScratch
        ) {
            return Some(event);
        }
        let threshold_us = self.config.threshold_for(&event.control);
        if threshold_us == 0 {
            return Some(event);
        }
        let key = (event.device, event.control.clone());
        let timestamp_ns = monotonic_timestamp(&event.timestamp);
        if let Some(previous) = self.accepted.get(&key).copied() {
            if previous.kind == event.kind {
                return None;
            }
            if previous.kind == InputKind::Release
                && event.kind == InputKind::Press
                && let Some(elapsed_us) = elapsed_us(previous.timestamp_ns, timestamp_ns)
                && elapsed_us <= threshold_us
            {
                let device_kind = match &event.control {
                    PhysicalControl::KeyboardKey(_) => "keyboard",
                    PhysicalControl::Midi(_) => "midi",
                    PhysicalControl::GamepadButton(_) | PhysicalControl::HidButton(_) => {
                        "controller"
                    }
                };
                tracing::debug!(
                    device = ?event.device,
                    control = ?event.control,
                    device_kind,
                    elapsed_us,
                    threshold_us,
                    "suppressed input bounce candidate"
                );
                let stats = self.stats.entry(key).or_default();
                stats.observe(elapsed_us);
                stats.suppressed += 1;
                return None;
            }
        }

        self.accepted.insert(key, AcceptedState { kind: event.kind, timestamp_ns });
        Some(event)
    }

    /// 捨てた入力の合計（抑制・合流）と、操作子ごとの内訳を 1 行の文字列にする。
    fn summary(&self) -> Option<(u64, u64, String)> {
        if self.stats.is_empty() {
            return None;
        }
        let mut entries: Vec<_> = self.stats.iter().collect();
        // 件数の多い順。同数はログを比べやすいように操作子の順にする。
        entries.sort_by_cached_key(|((device, control), stats)| {
            (std::cmp::Reverse(stats.suppressed + stats.merged), device.0, format!("{control:?}"))
        });
        let suppressed = entries.iter().map(|(_, stats)| stats.suppressed).sum();
        let merged = entries.iter().map(|(_, stats)| stats.merged).sum();
        let controls = entries
            .iter()
            .map(|((device, control), stats)| {
                format!(
                    "device={} {control:?} suppressed={} merged={} min_us={} max_us={}",
                    device.0,
                    stats.suppressed,
                    stats.merged,
                    stats.min_elapsed_us,
                    stats.max_elapsed_us,
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        Some((suppressed, merged, controls))
    }
}

impl Drop for InputBounceFilter {
    fn drop(&mut self) {
        if let Some((suppressed, merged, controls)) = self.summary() {
            tracing::info!(suppressed, merged, %controls, "input bounce summary");
        }
    }
}

fn monotonic_timestamp(timestamp: &DeviceTimestamp) -> Option<u128> {
    match timestamp {
        DeviceTimestamp::MonotonicNs(timestamp) => Some(*timestamp),
        DeviceTimestamp::Unknown | DeviceTimestamp::BackendTicks(_) => None,
    }
}

fn elapsed_us(previous_ns: Option<u128>, current_ns: Option<u128>) -> Option<u64> {
    let (previous_ns, current_ns) = (previous_ns?, current_ns?);
    let elapsed_ns = current_ns.checked_sub(previous_ns)?;
    Some((elapsed_ns / 1_000).min(u128::from(u64::MAX)) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(
        device: u32,
        control: PhysicalControl,
        kind: InputKind,
        timestamp_ns: u128,
    ) -> DeviceInputEvent {
        DeviceInputEvent {
            device: DeviceId(device),
            control,
            kind,
            timestamp: DeviceTimestamp::MonotonicNs(timestamp_ns),
            bounce_policy: InputBouncePolicy::Apply,
        }
    }

    fn keyboard() -> PhysicalControl {
        PhysicalControl::KeyboardKey("Z".to_string())
    }

    fn controller() -> PhysicalControl {
        PhysicalControl::GamepadButton("Button1".to_string())
    }

    #[test]
    fn suppresses_press_after_release_within_keyboard_threshold() {
        let mut filter = InputBounceFilter::new(InputBounceConfig {
            keyboard_threshold_us: 5_000,
            controller_threshold_us: 0,
        });

        assert!(filter.accept(event(0, keyboard(), InputKind::Press, 1_000_000)).is_some());
        assert!(filter.accept(event(0, keyboard(), InputKind::Release, 2_000_000)).is_some());
        assert!(filter.accept(event(0, keyboard(), InputKind::Press, 6_000_000)).is_none());
    }

    #[test]
    fn accepts_press_after_release_outside_threshold() {
        let mut filter = InputBounceFilter::new(InputBounceConfig {
            keyboard_threshold_us: 5_000,
            controller_threshold_us: 0,
        });

        assert!(filter.accept(event(0, keyboard(), InputKind::Press, 1_000_000)).is_some());
        assert!(filter.accept(event(0, keyboard(), InputKind::Release, 2_000_000)).is_some());
        assert!(filter.accept(event(0, keyboard(), InputKind::Press, 8_000_000)).is_some());
    }

    #[test]
    fn applies_thresholds_per_device_kind() {
        let mut filter = InputBounceFilter::new(InputBounceConfig {
            keyboard_threshold_us: 0,
            controller_threshold_us: 5_000,
        });

        for kind in [InputKind::Press, InputKind::Release] {
            assert!(filter.accept(event(0, controller(), kind, 1_000_000)).is_some());
        }
        assert!(filter.accept(event(0, controller(), InputKind::Press, 5_000_000)).is_none());
        assert!(filter.accept(event(0, keyboard(), InputKind::Press, 5_000_000)).is_some());
    }

    #[test]
    fn bypass_policy_passes_controller_event_without_tracking_state() {
        let config =
            InputBounceConfig { keyboard_threshold_us: 0, controller_threshold_us: 20_000 };
        let mut filter = InputBounceFilter::new(config);
        let mut release = event(0, controller(), InputKind::Release, 1_000_000);
        release.bounce_policy = InputBouncePolicy::Bypass;
        let mut press = event(0, controller(), InputKind::Press, 1_001_000);
        press.bounce_policy = InputBouncePolicy::Bypass;

        assert!(filter.accept(release).is_some());
        assert!(filter.accept(press).is_some());
        assert!(filter.accept(event(0, controller(), InputKind::Release, 2_000_000)).is_some());
        assert!(filter.accept(event(0, controller(), InputKind::Press, 2_001_000)).is_none());
    }

    #[test]
    fn does_not_cross_device_or_control_boundaries() {
        let mut filter = InputBounceFilter::new(InputBounceConfig {
            keyboard_threshold_us: 5_000,
            controller_threshold_us: 5_000,
        });

        assert!(filter.accept(event(0, keyboard(), InputKind::Release, 1_000_000)).is_some());
        assert!(filter.accept(event(1, keyboard(), InputKind::Press, 2_000_000)).is_some());
        assert!(filter.accept(event(0, controller(), InputKind::Press, 2_000_000)).is_some());
    }

    #[test]
    fn zero_threshold_disables_time_based_suppression() {
        let mut filter = InputBounceFilter::new(InputBounceConfig::default());

        assert!(filter.accept(event(0, keyboard(), InputKind::Release, 1_000_000)).is_some());
        assert!(filter.accept(event(0, keyboard(), InputKind::Press, 1_001_000)).is_some());
    }

    #[test]
    fn zero_threshold_passes_through_duplicate_states() {
        let mut filter = InputBounceFilter::new(InputBounceConfig::default());

        assert!(filter.accept(event(0, keyboard(), InputKind::Press, 1_000_000)).is_some());
        assert!(filter.accept(event(0, keyboard(), InputKind::Press, 1_001_000)).is_some());
        assert!(filter.accept(event(0, keyboard(), InputKind::Release, 1_002_000)).is_some());
        assert!(filter.accept(event(0, keyboard(), InputKind::Release, 1_003_000)).is_some());
    }

    #[test]
    fn drops_extra_release_after_suppressed_bounce_press() {
        let mut filter = InputBounceFilter::new(InputBounceConfig {
            keyboard_threshold_us: 5_000,
            controller_threshold_us: 0,
        });

        assert!(filter.accept(event(0, keyboard(), InputKind::Press, 1_000_000)).is_some());
        assert!(filter.accept(event(0, keyboard(), InputKind::Release, 2_000_000)).is_some());
        assert!(filter.accept(event(0, keyboard(), InputKind::Press, 6_000_000)).is_none());
        assert!(filter.accept(event(0, keyboard(), InputKind::Release, 7_000_000)).is_none());
    }

    #[test]
    fn unknown_timestamps_only_filter_duplicate_states() {
        let mut filter = InputBounceFilter::new(InputBounceConfig {
            keyboard_threshold_us: 5_000,
            controller_threshold_us: 0,
        });
        let mut release = event(0, keyboard(), InputKind::Release, 0);
        release.timestamp = DeviceTimestamp::Unknown;
        let mut press = event(0, keyboard(), InputKind::Press, 0);
        press.timestamp = DeviceTimestamp::Unknown;

        assert!(filter.accept(release).is_some());
        assert!(filter.accept(press).is_some());
        let mut duplicate_press = event(0, keyboard(), InputKind::Press, 0);
        duplicate_press.timestamp = DeviceTimestamp::Unknown;
        assert!(filter.accept(duplicate_press).is_none());
    }
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    fn ev(kind: InputKind, ms: u128) -> DeviceInputEvent {
        DeviceInputEvent {
            device: DeviceId(1),
            control: PhysicalControl::GamepadButton("Button1".to_string()),
            kind,
            timestamp: DeviceTimestamp::MonotonicNs(ms * 1_000_000),
            bounce_policy: InputBouncePolicy::Apply,
        }
    }

    fn merging() -> InputBounceFilter {
        let mut filter = InputBounceFilter::new(InputBounceConfig {
            keyboard_threshold_us: 30_000,
            controller_threshold_us: 30_000,
        });
        filter.set_merge_release(true);
        filter
    }

    fn summary(events: &[DeviceInputEvent]) -> Vec<(InputKind, u128)> {
        events
            .iter()
            .map(|e| match e.timestamp {
                DeviceTimestamp::MonotonicNs(ns) => (e.kind, ns / 1_000_000),
                _ => unreachable!(),
            })
            .collect()
    }

    /// 押下 → 2ms で離し → 押下（押しっぱなし）は、離しを通さず 1 回の押下が続く。
    #[test]
    fn chatter_in_one_batch_keeps_a_single_press() {
        let mut filter = merging();
        let out = filter.accept_batch(
            vec![ev(InputKind::Press, 100), ev(InputKind::Release, 102), ev(InputKind::Press, 104)],
            105_000_000,
        );
        assert_eq!(summary(&out), vec![(InputKind::Press, 100)]);
        // 本当の離しは、閾値が過ぎてから、元の時刻で出る。
        let out = filter.accept_batch(vec![ev(InputKind::Release, 200)], 201_000_000);
        assert!(out.is_empty());
        let out = filter.accept_batch(vec![], 231_000_000);
        assert_eq!(summary(&out), vec![(InputKind::Release, 200)]);
    }

    /// 刻み（収集）をまたぐチャタリングも同じ。
    #[test]
    fn chatter_across_batches_keeps_a_single_press() {
        let mut filter = merging();
        let mut out = filter.accept_batch(vec![ev(InputKind::Press, 100)], 101_000_000);
        out.extend(filter.accept_batch(vec![ev(InputKind::Release, 102)], 103_000_000));
        out.extend(filter.accept_batch(vec![], 120_000_000));
        out.extend(filter.accept_batch(vec![ev(InputKind::Press, 104)], 125_000_000));
        out.extend(filter.accept_batch(vec![], 300_000_000));
        assert_eq!(summary(&out), vec![(InputKind::Press, 100)]);
    }

    /// 離しが閾値を超えてから押し直したら、離しも押下も通る。
    #[test]
    fn a_real_release_and_press_still_pass() {
        let mut filter = merging();
        let out = filter.accept_batch(
            vec![ev(InputKind::Press, 100), ev(InputKind::Release, 150), ev(InputKind::Press, 200)],
            201_000_000,
        );
        assert_eq!(
            summary(&out),
            vec![(InputKind::Press, 100), (InputKind::Release, 150), (InputKind::Press, 200)]
        );
    }

    /// 連続したチャタリング（離しにも）を最後まで 1 回にまとめる。
    #[test]
    fn repeated_chatter_collapses() {
        let mut filter = merging();
        let out = filter.accept_batch(
            vec![
                ev(InputKind::Press, 100),
                ev(InputKind::Release, 102),
                ev(InputKind::Press, 104),
                ev(InputKind::Release, 200),
                ev(InputKind::Press, 202),
                ev(InputKind::Release, 204),
            ],
            300_000_000,
        );
        assert_eq!(summary(&out), vec![(InputKind::Press, 100), (InputKind::Release, 204)]);
    }

    /// 合流しない（merge を切る）と今までどおり。
    #[test]
    fn without_merge_the_old_behavior_is_unchanged() {
        let mut filter = merging();
        filter.set_merge_release(false);
        let out = filter.accept_batch(
            vec![ev(InputKind::Press, 100), ev(InputKind::Release, 102), ev(InputKind::Press, 104)],
            105_000_000,
        );
        assert_eq!(summary(&out), vec![(InputKind::Press, 100), (InputKind::Release, 102)]);
    }

    /// 捨てた件数と間隔の範囲を操作子ごとに数える。`clear` をまたいでも残る。
    #[test]
    fn summary_counts_dropped_inputs_per_control() {
        let mut filter = merging();
        assert_eq!(filter.summary(), None);
        filter.accept_batch(
            vec![ev(InputKind::Press, 100), ev(InputKind::Release, 102), ev(InputKind::Press, 104)],
            105_000_000,
        );
        filter.set_merge_release(false);
        filter.accept_batch(
            vec![ev(InputKind::Press, 200), ev(InputKind::Release, 210), ev(InputKind::Press, 219)],
            220_000_000,
        );
        assert_eq!(
            filter.summary(),
            Some((
                1,
                1,
                "device=1 GamepadButton(\"Button1\") suppressed=1 merged=1 min_us=2000 max_us=9000"
                    .to_string()
            ))
        );
    }
}
