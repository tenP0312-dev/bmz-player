//! 判定プラグインの「一定間隔の処理」（Tick）と、HCN の押し直し（Issue #105）。
//!
//! 間隔・基準・押している間 / 離している間はプロファイルで決まる。Tick の時刻は
//! 呼び出しのまとめ方（フレームの長さ）に依存しないよう、前に処理した時刻から今までの
//! 範囲を、時刻の順（同時刻はレーン順）に 1 つずつ処理する。押しているかどうかは、
//! その Tick の時刻の状態（物理的な押下の履歴）で決める。

use bmz_chart::model::LongNotePair;
use bmz_chart::model::{LongNoteMode, PlayableChart};
use bmz_core::input::{InputEvent, InputKind};
use bmz_core::judge::TimingSide;
use bmz_core::lane::Lane;
use bmz_core::time::TimeUs;
use bmz_judge_plugin::{
    Candidate, Event, EventKind, NoteKind, NoteState, Rounding, RuleProfile, TimeMode,
};

use super::{JudgeEngine, JudgeOutcome};
use crate::judge::model::{HoldGaugeEvent, JudgementEvent};
use crate::plugin_rule::{PluginRule, frame_time_us, overrides_of};

/// 押下・離しの履歴の長さの上限（レーンごと）。古いものから捨てる。
const KEY_LOG_LIMIT: usize = 64;

/// k 番目の Tick の基準の時刻（丸める前）。基準 + 位相 + 間隔 × k。
fn tick_nominal(profile: &RuleProfile, pair: &LongNotePair, k: i64) -> i64 {
    let origin = if profile.tick_origin_absolute { 0 } else { pair.start_time.0 };
    origin + i64::from(profile.tick_phase_us) + k * i64::from(profile.tick_interval_us)
}

/// Tick の時刻。`tick_origin = 2`（frame の格子）では、次の刻みの境目に切り上げる。
fn tick_at(rule: &PluginRule, nominal: i64) -> i64 {
    match rule.profile().time_mode {
        TimeMode::Frame { fps_num, fps_den } if rule.profile().tick_frame_grid => {
            frame_time_us(nominal, fps_num, fps_den, Rounding::Ceil)
        }
        _ => nominal,
    }
}

/// `after` より後ろの、最初の Tick（k と時刻）。始点から数えるときは始点そのものを含めず、
/// 絶対時刻の基準では始点より前の Tick を含めない。丸めは単調なので二分探索で求める。
fn first_tick_after(rule: &PluginRule, pair: &LongNotePair, after: i64) -> (i64, i64) {
    let profile = rule.profile();
    let interval = i64::from(profile.tick_interval_us);
    let start = pair.start_time.0;
    let threshold = after.max(if profile.tick_origin_absolute { start - 1 } else { start });
    let slack = match profile.time_mode {
        TimeMode::Frame { fps_num, fps_den } if profile.tick_frame_grid => {
            1_000_000 * i64::from(fps_den) / i64::from(fps_num) + 2
        }
        _ => 0,
    };
    let base = tick_nominal(profile, pair, 0);
    let mut lo = (threshold - base - slack).div_euclid(interval) - 1; // ここは threshold 以下
    let mut hi = (threshold - base).div_euclid(interval) + 1; // ここは threshold より後ろ
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if tick_at(rule, tick_nominal(profile, pair, mid)) > threshold {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    (hi, tick_at(rule, tick_nominal(profile, pair, hi)))
}

impl JudgeEngine {
    /// 物理的な押下・離しを覚える（Tick の「押している間」の判定に使う）。
    pub(super) fn note_plugin_key(&mut self, input: InputEvent) {
        if self.core.plugin.rule.is_none() {
            return;
        }
        let log = &mut self.core.plugin.key_log[input.lane.index()];
        log.push((input.time.0, input.kind == InputKind::Press));
        if log.len() > KEY_LOG_LIMIT {
            log.remove(0);
        }
    }

    fn plugin_key_held_at(&self, lane: Lane, time: i64) -> bool {
        self.core.plugin.key_log[lane.index()]
            .iter()
            .rev()
            .find(|(at, _)| *at <= time)
            .is_some_and(|(_, held)| *held)
    }

    /// プラグインの Tick がゲージ（HCN の 200ms ごとの増減）の代わりになっているか。
    pub fn plugin_ticks_replace_hcn(&self) -> bool {
        self.core
            .plugin
            .rule
            .as_ref()
            .is_some_and(|rule| rule.wants(EventKind::Tick) && rule.profile().tick_interval_us > 0)
    }

    /// 前に処理した時刻から `now` までの Tick を、時刻の順に渡す。
    pub(super) fn run_plugin_ticks(&mut self, chart: &PlayableChart, now: TimeUs) -> JudgeOutcome {
        let mut outcome = JudgeOutcome::default();
        if self.core.plugin.failure.is_some() || !self.plugin_ticks_replace_hcn() {
            return outcome;
        }
        let Some(rule) = self.core.plugin.rule.clone() else { return outcome };
        let previous = self.core.plugin.tick_through.unwrap_or(now.0);
        self.core.plugin.tick_through = Some(now.0.max(previous));
        if now.0 <= previous {
            return outcome;
        }
        let profile = rule.profile();
        let interval = i64::from(profile.tick_interval_us);
        let mut due: Vec<(i64, usize, usize, i64)> = Vec::new(); // (時刻, レーン, ペア, 何番目か)
        for (index, pair) in chart.long_notes.iter().enumerate() {
            if pair.end_time.0 <= previous || pair.start_time.0 > now.0 {
                continue;
            }
            if (!self.core.judged_notes.contains_key(&pair.start_note_id)
                && !self.core.attempted_notes.contains(&pair.start_note_id))
                || self.core.plugin.unheld_starts.contains(&pair.start_note_id)
            {
                continue;
            }
            let last = now.0.min(pair.end_time.0 - 1);
            let (mut k, mut at) = first_tick_after(&rule, pair, previous);
            while at <= last {
                let nominal = tick_nominal(profile, pair, k);
                let nth = (nominal - pair.start_time.0).div_euclid(interval);
                due.push((at, pair.lane.index(), index, nth));
                k += 1;
                at = tick_at(&rule, nominal + interval);
            }
        }
        due.sort_unstable();
        for (at, lane_index, index, nth) in due {
            let pair = &chart.long_notes[index];
            let lane = Lane::ALL[lane_index];
            let holding = self.plugin_key_held_at(lane, at);
            let mask = profile.tick_hold_mask;
            if (holding && mask & 1 == 0) || (!holding && mask & 2 == 0) {
                continue;
            }
            let mut event = Event::new(EventKind::Tick, lane, at);
            event.aux_time_us = pair.start_time.0;
            event.value = nth.clamp(0, i64::from(i32::MAX)) as i32;
            event.holding = holding;
            event.candidates = vec![tick_candidate(chart, index, &rule, at, holding)];
            let response = match rule.call(&event) {
                Ok(response) => response,
                Err(error) => {
                    super::plugin::record_failure(
                        &mut self.core.plugin.failure,
                        rule.id(),
                        "tick",
                        error,
                    );
                    return outcome;
                }
            };
            match response.verdict {
                Some(verdict) => {
                    let side = verdict.timing.unwrap_or(TimingSide::Slow);
                    outcome.events.push(
                        JudgementEvent::new(None, lane, verdict.judge, side, TimeUs(0), TimeUs(at))
                            .advancing(false)
                            .with_overrides(overrides_of(&response)),
                    );
                }
                None => {
                    if let Some(delta) = response.gauge_delta {
                        outcome.hold_ticks.push(HoldGaugeEvent {
                            start_note_id: pair.start_note_id,
                            lane,
                            time: TimeUs(at),
                            increase: delta >= 0,
                            judge: None,
                            gauge_delta: Some(delta),
                            gauge_basis: response.gauge_basis,
                        });
                    }
                }
            }
        }
        outcome
    }

    /// 次の Tick の時刻（gameplay スレッドの起床に使う）。
    pub fn plugin_next_tick(&self, chart: &PlayableChart) -> Option<TimeUs> {
        if self.core.plugin.failure.is_some() || !self.plugin_ticks_replace_hcn() {
            return None;
        }
        let rule = self.core.plugin.rule.as_ref()?;
        let through = self.core.plugin.tick_through?;
        chart
            .long_notes
            .iter()
            .filter(|pair| {
                pair.end_time.0 > through
                    && !self.core.plugin.unheld_starts.contains(&pair.start_note_id)
                    && (self.core.judged_notes.contains_key(&pair.start_note_id)
                        || self.core.attempted_notes.contains(&pair.start_note_id))
            })
            .map(|pair| TimeUs(first_tick_after(rule, pair, through).1))
            .min()
    }

    /// HCN の押し直し：離したあと、HCN の途中で押し直した入力を Press として渡す
    /// （候補は押している途中の HCN 1 つ）。押し直しの対象があれば `Some` を返し、通常のノーツの選び方は行わない。
    pub(super) fn plugin_hcn_repress(
        &mut self,
        chart: &PlayableChart,
        input: InputEvent,
    ) -> Option<JudgeOutcome> {
        let rule = self.core.plugin.rule.clone()?;
        if self.core.plugin.failure.is_some()
            || !rule.profile().hcn_repress_event
            || !rule.wants(EventKind::Press)
        {
            return None;
        }
        let (index, pair) = chart.long_notes.iter().enumerate().find(|(_, pair)| {
            pair.lane == input.lane
                && pair.mode.unwrap_or(chart.metadata.long_note_mode) == LongNoteMode::Hcn
                && pair.start_time <= input.time
                && input.time < pair.end_time
                && self.core.judged_notes.contains_key(&pair.start_note_id)
                && !self.core.plugin.unheld_starts.contains(&pair.start_note_id)
        })?;
        let mut event = Event::new(EventKind::Press, input.lane, input.time.0);
        event.aux_time_us = pair.start_time.0;
        event.holding = true;
        event.candidates = vec![tick_candidate(chart, index, &rule, input.time.0, true)];
        let response = match rule.call(&event) {
            Ok(response) => response,
            Err(error) => {
                super::plugin::record_failure(
                    &mut self.core.plugin.failure,
                    rule.id(),
                    "hcn_repress",
                    error,
                );
                return Some(JudgeOutcome::default());
            }
        };
        let mut outcome = JudgeOutcome { consumed_input: true, ..Default::default() };
        if let Some(verdict) = response.verdict {
            let side = verdict.timing.unwrap_or(TimingSide::Slow);
            outcome.events.push(
                JudgementEvent::new(None, input.lane, verdict.judge, side, TimeUs(0), input.time)
                    .advancing(false)
                    .with_overrides(overrides_of(&response)),
            );
        } else if let Some(delta) = response.gauge_delta {
            outcome.hold_ticks.push(HoldGaugeEvent {
                start_note_id: pair.start_note_id,
                lane: input.lane,
                time: input.time,
                increase: delta >= 0,
                judge: None,
                gauge_delta: Some(delta),
                gauge_basis: response.gauge_basis,
            });
        }
        Some(outcome)
    }
}

fn tick_candidate(
    chart: &PlayableChart,
    index: usize,
    rule: &PluginRule,
    at: i64,
    _holding: bool,
) -> Candidate {
    let pair = &chart.long_notes[index];
    Candidate {
        kind: match pair.mode.unwrap_or(chart.metadata.long_note_mode) {
            LongNoteMode::Ln | LongNoteMode::Hln => NoteKind::Ln,
            LongNoteMode::Cn => NoteKind::Cn,
            LongNoteMode::Hcn => NoteKind::Hcn,
        },
        state: NoteState::Holding,
        note_time_us: pair.start_time.0,
        end_time_us: pair.end_time.0,
        delta_us: rule
            .rounded_delta_us(at, pair.end_time.0)
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    }
}
