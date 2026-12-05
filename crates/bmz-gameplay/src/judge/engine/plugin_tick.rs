//! 判定プラグインの「一定間隔の処理」（Tick）と、HCN の押し直し（Issue #105）。
//!
//! 間隔・基準・押している間 / 離している間はプロファイルで決まる。Tick の時刻は
//! 呼び出しのまとめ方（フレームの長さ）に依存しないよう、前に処理した時刻から今までの
//! 範囲を、時刻の順（同時刻はレーン順）に 1 つずつ処理する。押しているかどうかは、
//! その Tick の時刻の状態（物理的な押下の履歴）で決める。

use bmz_chart::model::{LongNoteMode, PlayableChart};
use bmz_core::input::{InputEvent, InputKind};
use bmz_core::judge::TimingSide;
use bmz_core::lane::Lane;
use bmz_core::time::TimeUs;
use bmz_judge_plugin::{Candidate, Event, EventKind, NoteKind, NoteState};

use super::{JudgeEngine, JudgeOutcome};
use crate::judge::model::{HoldGaugeEvent, JudgementEvent};
use crate::plugin_rule::{PluginRule, overrides_of};

/// 押下・離しの履歴の長さの上限（レーンごと）。古いものから捨てる。
const KEY_LOG_LIMIT: usize = 64;

impl JudgeEngine {
    /// 物理的な押下・離しを覚える（Tick の「押している間」の判定に使う）。
    pub(super) fn note_plugin_key(&mut self, input: InputEvent) {
        if self.plugin.is_none() {
            return;
        }
        let log = &mut self.plugin_key_log[input.lane.index()];
        log.push((input.time.0, input.kind == InputKind::Press));
        if log.len() > KEY_LOG_LIMIT {
            log.remove(0);
        }
    }

    fn plugin_key_held_at(&self, lane: Lane, time: i64) -> bool {
        self.plugin_key_log[lane.index()]
            .iter()
            .rev()
            .find(|(at, _)| *at <= time)
            .is_some_and(|(_, held)| *held)
    }

    /// プラグインの Tick がゲージ（HCN の 200ms ごとの増減）の代わりになっているか。
    pub fn plugin_ticks_replace_hcn(&self) -> bool {
        self.plugin
            .as_ref()
            .is_some_and(|rule| rule.wants(EventKind::Tick) && rule.profile().tick_interval_us > 0)
    }

    /// 前に処理した時刻から `now` までの Tick を、時刻の順に渡す。
    pub(super) fn run_plugin_ticks(&mut self, chart: &PlayableChart, now: TimeUs) -> JudgeOutcome {
        let mut outcome = JudgeOutcome::default();
        if self.plugin_failure.is_some() || !self.plugin_ticks_replace_hcn() {
            return outcome;
        }
        let Some(rule) = self.plugin.clone() else { return outcome };
        let previous = self.plugin_tick_through.unwrap_or(now.0);
        self.plugin_tick_through = Some(now.0.max(previous));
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
            if (!self.judged_notes.contains_key(&pair.start_note_id)
                && !self.attempted_notes.contains(&pair.start_note_id))
                || self.plugin_unheld_starts.contains(&pair.start_note_id)
            {
                continue;
            }
            let origin = if profile.tick_origin_absolute { 0 } else { pair.start_time.0 };
            let first = (previous - origin).div_euclid(interval) + 1;
            let last = (now.0.min(pair.end_time.0 - 1) - origin).div_euclid(interval);
            for k in first..=last {
                let at = origin + k * interval;
                // 始点から数えるときは、始点そのもの（0 番目）は Tick にしない。
                if at < pair.start_time.0 || (!profile.tick_origin_absolute && at == origin) {
                    continue;
                }
                let nth = (at - pair.start_time.0).div_euclid(interval);
                due.push((at, pair.lane.index(), index, nth));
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
                    self.plugin_failure.get_or_insert_with(|| error.to_string());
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
                            lane,
                            time: TimeUs(at),
                            increase: delta >= 0,
                            gauge_delta: Some(delta),
                        });
                    }
                }
            }
        }
        outcome
    }

    /// 次の Tick の時刻（gameplay スレッドの起床に使う）。
    pub fn plugin_next_tick(&self, chart: &PlayableChart) -> Option<TimeUs> {
        if self.plugin_failure.is_some() || !self.plugin_ticks_replace_hcn() {
            return None;
        }
        let interval = i64::from(self.plugin.as_ref()?.profile().tick_interval_us);
        let absolute = self.plugin.as_ref()?.profile().tick_origin_absolute;
        let through = self.plugin_tick_through?;
        chart
            .long_notes
            .iter()
            .filter(|pair| {
                pair.end_time.0 > through
                    && !self.plugin_unheld_starts.contains(&pair.start_note_id)
                    && (self.judged_notes.contains_key(&pair.start_note_id)
                        || self.attempted_notes.contains(&pair.start_note_id))
            })
            .map(|pair| {
                let origin = if absolute { 0 } else { pair.start_time.0 };
                let k = (through - origin).div_euclid(interval) + 1;
                TimeUs((origin + k * interval).max(pair.start_time.0))
            })
            .min()
    }

    /// HCN の押し直し：離したあと、HCN の途中で押し直した入力を Press として渡す
    /// （候補は押している途中の HCN 1 つ）。押し直しの対象があれば `Some` を返し、通常のノーツの選び方は行わない。
    pub(super) fn plugin_hcn_repress(
        &mut self,
        chart: &PlayableChart,
        input: InputEvent,
    ) -> Option<JudgeOutcome> {
        let rule = self.plugin.clone()?;
        if self.plugin_failure.is_some()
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
                && self.judged_notes.contains_key(&pair.start_note_id)
                && !self.plugin_unheld_starts.contains(&pair.start_note_id)
        })?;
        let mut event = Event::new(EventKind::Press, input.lane, input.time.0);
        event.aux_time_us = pair.start_time.0;
        event.holding = true;
        event.candidates = vec![tick_candidate(chart, index, &rule, input.time.0, true)];
        let response = match rule.call(&event) {
            Ok(response) => response,
            Err(error) => {
                self.plugin_failure.get_or_insert_with(|| error.to_string());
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
                lane: input.lane,
                time: input.time,
                increase: delta >= 0,
                gauge_delta: Some(delta),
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
