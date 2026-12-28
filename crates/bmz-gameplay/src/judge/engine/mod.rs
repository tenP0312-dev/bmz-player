use std::collections::{BTreeSet, HashMap, HashSet};

use bmz_chart::model::{LongNoteMode, NoteEvent, NoteKind, PlayableChart};
use bmz_core::ids::NoteId;
use bmz_core::input::{InputEvent, InputKind, InputSource, ScratchDirection};
use bmz_core::judge::{Judge, TimingSide};
use bmz_core::lane::{KeyMode, LANE_COUNT, Lane};
use bmz_core::time::TimeUs;
use bmz_judge_plugin::EventKind;

use super::model::{
    ActiveLongNote, JudgeAlgorithm, JudgeOutcome, JudgeWindow, JudgeWindows, JudgementEvent,
    JudgementOverrides, KeySoundEvent, KeySoundTrigger, LaneJudgeState, LongNoteEndRef,
    MineHitEvent, PendingLongRelease, ScratchPressSuppression,
};
use crate::rule::RuleMode;

mod chart_index;
mod plugin;
mod plugin_tick;
pub use chart_index::ChartIndex;

const BSS_REVERSE_PRESS_SUPPRESSION_US: i64 = 30_000;

fn press_window(window_set: JudgeWindows, scratch: bool) -> JudgeWindow {
    if scratch { window_set.scratch } else { window_set.note }
}

/// LN 終端の離し時刻差 `delta_us`（負が早離し）に使う窓。
fn long_end_window(window_set: JudgeWindows, scratch: bool, delta_us: i64) -> JudgeWindow {
    let (window, fast) = if scratch {
        (window_set.long_scratch_end, window_set.long_scratch_end_fast)
    } else {
        (window_set.long_note_end, window_set.long_note_end_fast)
    };
    if delta_us < 0 { fast.unwrap_or(window) } else { window }
}

fn long_release_margin_us(window_set: JudgeWindows, scratch: bool) -> i64 {
    if scratch {
        window_set.long_scratch_release_margin_us
    } else {
        window_set.long_note_release_margin_us
    }
}

#[derive(Debug, Clone)]
pub struct JudgeEngine {
    pub windows: JudgeWindow,
    pub window_set: JudgeWindows,
    pub rule_mode: RuleMode,
    pub algorithm: JudgeAlgorithm,
    pub window_rates: super::window::JudgeWindowRates,
    pub lanes: [LaneJudgeState; LANE_COUNT],
    pub judged_notes: HashMap<NoteId, Judge>,
    scratch_lane_mask: [bool; LANE_COUNT],
    attempted_notes: HashSet<NoteId>,
    bad_judge_vanish: bool,
    orphan_charge_ends: [BTreeSet<(TimeUs, NoteId)>; LANE_COUNT],
    hln: hln::HlnState,
    free_zone_scratched: HashSet<NoteId>,
    pub free_zone_autoplay: [bool; LANE_COUNT],
    chart_index: Option<std::sync::Arc<ChartIndex>>,
    /// Inputs and result of the last ranked window calculation. Replay and seek
    /// apply the same windows on every 1 ms tick, so most calls reuse it.
    ranked_windows: Option<(RankedWindowInputs, JudgeWindows)>,
    /// 判定プラグイン。あるときは判定窓が `#RANK` で変わらない（`install_plugin`）。
    plugin: Option<std::sync::Arc<crate::plugin_rule::PluginRule>>,
    plugin_fixed_windows: bool,
    plugin_failure: Option<String>,
    /// 物理的な押下（true）・離し（false）の履歴（時刻 µs）。Tick の「押している間」に使う。
    plugin_key_log: [Vec<(i64, bool)>; LANE_COUNT],
    /// Tick を処理し終えた時刻。
    plugin_tick_through: Option<i64>,
    /// プラグインが `ConsumeNoHold` で消した LN 系の始点。保持を始めないので Tick の対象にしない。
    plugin_unheld_starts: HashSet<NoteId>,
    /// RawInput の答えのうち、まだ時刻に達していない辺（frame の時間で、刻みの終わりまで遅らせたもの）。
    /// 時刻の順（同じ時刻は受け取った順）。
    plugin_pending_edges: Vec<plugin::PendingEdge>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RankedWindowInputs {
    base: JudgeWindows,
    rates: super::window::JudgeWindowRates,
    percent: i32,
    rule_mode: RuleMode,
    key_mode: KeyMode,
    playback_rate_percent: u16,
}

impl JudgeEngine {
    pub fn rebind_chart(&mut self, old: &PlayableChart, new: &PlayableChart) {
        for &lane in new.metadata.key_mode.active_lanes() {
            let state = &mut self.lanes[lane.index()];
            state.next_note_index = 0;
            state.next_mine_index = 0;
            state.active_long = state.active_long.and_then(|mut active| {
                let index =
                    new.long_notes.iter().position(|p| p.start_note_id == active.start_note_id)?;
                active.pair_index = index;
                Some(active)
            });
        }
        self.hln.rebind(old, new);
    }

    pub fn is_note_started(&self, id: NoteId) -> bool {
        self.judged_notes.contains_key(&id)
            || self.attempted_notes.contains(&id)
            || self
                .lanes
                .iter()
                .any(|lane| lane.active_long.as_ref().is_some_and(|p| p.start_note_id == id))
    }
    pub fn new(windows: JudgeWindow) -> Self {
        Self::new_with_rule_mode(windows, RuleMode::Beatoraja)
    }

    pub fn new_with_rule_mode(windows: JudgeWindow, rule_mode: RuleMode) -> Self {
        Self::new_with_window_set(JudgeWindows::uniform(windows), rule_mode)
    }

    pub fn new_with_window_set(window_set: JudgeWindows, rule_mode: RuleMode) -> Self {
        Self::new_with_window_set_and_algorithm(window_set, rule_mode, JudgeAlgorithm::Combo)
    }

    pub fn new_with_window_set_and_algorithm(
        window_set: JudgeWindows,
        rule_mode: RuleMode,
        algorithm: JudgeAlgorithm,
    ) -> Self {
        Self::new_with_window_set_algorithm_and_keymode(
            window_set,
            rule_mode,
            algorithm,
            KeyMode::K7,
        )
    }

    pub fn new_with_window_set_algorithm_and_keymode(
        window_set: JudgeWindows,
        rule_mode: RuleMode,
        algorithm: JudgeAlgorithm,
        key_mode: KeyMode,
    ) -> Self {
        let mut scratch_lane_mask = [false; LANE_COUNT];
        scratch_lane_mask[Lane::Scratch.index()] = true;
        scratch_lane_mask[Lane::Scratch2.index()] = true;
        Self {
            windows: window_set.note,
            window_set,
            rule_mode,
            algorithm,
            window_rates: Default::default(),
            lanes: [LaneJudgeState::default(); LANE_COUNT],
            judged_notes: HashMap::new(),
            scratch_lane_mask,
            attempted_notes: HashSet::new(),
            bad_judge_vanish: bad_judge_vanish_for_keymode_and_rule_mode(key_mode, rule_mode),
            orphan_charge_ends: std::array::from_fn(|_| BTreeSet::new()),
            hln: Default::default(),
            free_zone_scratched: HashSet::new(),
            free_zone_autoplay: [false; LANE_COUNT],
            chart_index: None,
            ranked_windows: None,
            plugin: None,
            plugin_fixed_windows: false,
            plugin_failure: None,
            plugin_key_log: std::array::from_fn(|_| Vec::new()),
            plugin_tick_through: None,
            plugin_unheld_starts: HashSet::new(),
            plugin_pending_edges: Vec::new(),
        }
    }

    /// Applies `base` ranked by `percent` and scaled for the playback rate.
    pub fn set_ranked_window_set(
        &mut self,
        base: JudgeWindows,
        percent: i32,
        rule_mode: RuleMode,
        key_mode: KeyMode,
        playback_rate_percent: u16,
    ) {
        let inputs = RankedWindowInputs {
            base,
            rates: self.window_rates,
            percent,
            rule_mode,
            key_mode,
            playback_rate_percent,
        };
        let windows = match self.ranked_windows {
            Some((cached, windows)) if cached == inputs => windows,
            _ => {
                // 判定プラグインの窓は表のとおり。`#RANK` の倍率は掛けない。
                let ranked = if self.plugin_fixed_windows {
                    base
                } else {
                    self.window_rates.for_rank(base, percent, rule_mode, key_mode)
                };
                let windows = super::window::scale_judge_windows_for_playback_rate(
                    ranked,
                    playback_rate_percent,
                );
                self.ranked_windows = Some((inputs, windows));
                windows
            }
        };
        self.set_window_set(windows);
    }

    pub fn set_window_set(&mut self, window_set: JudgeWindows) {
        self.windows = window_set.note;
        self.window_set = window_set;
    }

    /// Overrides which chart lanes use the scratch press/LN windows. This is
    /// used when a source scratch is projected onto key lanes for 7K-to-9K.
    pub fn set_scratch_lane_mask(&mut self, scratch_lane_mask: [bool; LANE_COUNT]) {
        self.scratch_lane_mask = scratch_lane_mask;
    }

    /// Viewer の開始位置より前のノートを読み飛ばし、境界時刻のノートは残す。
    /// 開始位置をまたぐLN/CN/HCNはPGREAT始端として復元し、将来の終端入力を
    /// 通常どおり処理できる状態にする。
    pub fn skip_before(&mut self, chart: &PlayableChart, start_time: TimeUs) {
        self.judged_notes.clear();
        self.attempted_notes.clear();
        self.orphan_charge_ends.iter_mut().for_each(BTreeSet::clear);
        self.plugin_unheld_starts.clear();
        self.plugin_pending_edges.clear();
        self.hln = Default::default();
        self.free_zone_scratched.clear();
        for &lane in chart.metadata.key_mode.active_lanes() {
            let next = chart.notes_for_lane(lane).partition_point(|note| note.time < start_time);
            self.lanes[lane.index()] = LaneJudgeState {
                next_note_index: next,
                next_mine_index: next,
                ..Default::default()
            };
        }
        for pair in &chart.long_notes {
            if pair.start_time >= start_time
                || pair.end_time < start_time
                || chart.is_dummy_long(pair)
            {
                continue;
            }
            let Some(active) =
                make_active_long(chart, pair.start_note_id, Judge::PGreat, TimeUs(0), start_time)
            else {
                continue;
            };
            self.judged_notes.insert(pair.start_note_id, Judge::PGreat);
            self.lanes[pair.lane.index()].active_long = Some(active);
        }
        self.restore_hln_seek(chart, start_time);
    }

    pub fn process_input(&mut self, chart: &PlayableChart, input: InputEvent) -> JudgeOutcome {
        self.process_input_at(chart, input, input.time)
    }

    pub(crate) fn process_input_at(
        &mut self,
        chart: &PlayableChart,
        input: InputEvent,
        judge_time: TimeUs,
    ) -> JudgeOutcome {
        if self.plugin_failure.is_none() && self.plugin_wants(EventKind::RawInput) {
            // 刻みの終わりまで待たせた辺のうち、この入力の時刻までに達したものを先に処理する
            // （時刻の順を守る。待ちの辺が、あとから届いた入力の辺より後に処理されないように）。
            let mut outcome = JudgeOutcome::default();
            self.drain_pending_edges(chart, input.time, None, &mut outcome);
            if self.plugin_failure.is_some() {
                return outcome;
            }
            // プラグインが生の入力を押下・離しの辺に直す。辺は順に通常の入力として処理する。
            let Some(edges) = self.plugin_raw_edges(input) else {
                return outcome;
            };
            for edge in edges {
                let edge_input = InputEvent {
                    lane: edge.lane,
                    kind: if edge.press { InputKind::Press } else { InputKind::Release },
                    time: TimeUs(edge.time_us),
                    scratch_direction: (edge.lane == input.lane)
                        .then_some(input.scratch_direction)
                        .flatten(),
                    ..input
                };
                let edge_judge_time = TimeUs(judge_time.0 - input.time.0 + edge.time_us);
                if edge.time_us > input.time.0 {
                    // 刻みの終わりまで遅らせた辺。その時刻に達してから処理する。
                    self.queue_plugin_edge(edge_input, edge_judge_time.0 - edge.time_us);
                    continue;
                }
                let edge_outcome = self.process_edge_at(chart, edge_input, edge_judge_time);
                append_outcome(&mut outcome, edge_outcome);
            }
            return outcome;
        }
        self.process_edge_at(chart, input, judge_time)
    }

    pub(super) fn process_edge_at(
        &mut self,
        chart: &PlayableChart,
        input: InputEvent,
        judge_time: TimeUs,
    ) -> JudgeOutcome {
        self.mark_free_zone_input(chart, input);
        self.note_plugin_key(input);
        let mut outcome = self.advance_hln(chart, input.time);
        // HLN の保持中にも他ノートを捕捉できる。保留取消の Press だけは既存の
        // active-long 経路で消費し、Mine も通常どおり判定する。
        if input.kind == InputKind::Press
            && self.lanes[input.lane.index()].active_long.is_some_and(|active| {
                active.mode == LongNoteMode::Hln && active.pending_release.is_none()
            })
        {
            self.lanes[input.lane.index()].active_long = None;
        }
        let timed_input = InputEvent { time: judge_time, ..input };
        let mut input_outcome = match input.kind {
            InputKind::Press => self.process_press(chart, timed_input, input.time),
            InputKind::Release => self.process_release(chart, timed_input, input.time),
        };
        if judge_time != input.time {
            input_outcome.stamp_judgement_time(input.time);
        }
        self.update_hln_input(chart, input, &mut input_outcome);
        append_outcome(&mut outcome, input_outcome);
        self.filter_free_zone_outcome(chart, &mut outcome);
        self.settle_free_zones(chart, input.time, &mut outcome);
        outcome
    }

    pub fn process_misses(&mut self, chart: &PlayableChart, now: TimeUs) -> JudgeOutcome {
        self.process_misses_with_keysounds(chart, now, false)
    }

    /// Optionally plays only notes missed without input, rather than every POOR
    /// score event (a missed CN head also scores its tail immediately).
    pub fn process_misses_with_keysounds(
        &mut self,
        chart: &PlayableChart,
        now: TimeUs,
        play_keysound: bool,
    ) -> JudgeOutcome {
        self.process_misses_at(chart, now, |_| now, play_keysound)
    }

    pub(crate) fn process_misses_at(
        &mut self,
        chart: &PlayableChart,
        now: TimeUs,
        lane_judge_time: impl Fn(Lane) -> TimeUs,
        play_keysound: bool,
    ) -> JudgeOutcome {
        let mut outcome = self.advance_hln(chart, now);
        let deadline_outcome = self.run_plugin_deadline(chart, now, 0);
        append_outcome(&mut outcome, deadline_outcome);
        let tick_outcome = self.run_plugin_ticks(chart, now);
        append_outcome(&mut outcome, tick_outcome);

        for &lane in chart.metadata.key_mode.active_lanes() {
            let judge_time = lane_judge_time(lane);
            let lane_state = &mut self.lanes[lane.index()];

            while let Some((idx, note)) = next_unjudged_press_reference_note(
                chart,
                lane,
                lane_state.next_note_index,
                &self.judged_notes,
            ) {
                let windows = press_window(self.window_set, self.scratch_lane_mask[lane.index()]);
                let miss_at = plugin::miss_time(&self.plugin, note.time, windows.bad_slow_us);
                if judge_time.0 < miss_at.0 {
                    break;
                }

                lane_state.next_note_index = idx + 1;
                let miss_was_already_scored = self.attempted_notes.remove(&note.id);
                let (miss_judge, miss_overrides, skip_tail) = plugin::miss_judge(
                    &self.plugin,
                    &mut self.plugin_failure,
                    chart,
                    lane,
                    note.id,
                    note.time,
                    plugin::miss_event_time(&self.plugin, judge_time, miss_at),
                );
                self.judged_notes.insert(note.id, miss_judge);
                let miss_delta = TimeUs(judge_time.0 - note.time.0);
                if !miss_was_already_scored && play_keysound {
                    outcome.keysounds.push(KeySoundEvent {
                        note_id: note.id,
                        time: now,
                        trigger: KeySoundTrigger::Miss,
                    });
                }
                outcome.events.push(
                    JudgementEvent::new(
                        Some(note.id),
                        lane,
                        miss_judge,
                        TimingSide::Slow,
                        miss_delta,
                        now,
                    )
                    .scored(!miss_was_already_scored)
                    .with_overrides(miss_overrides),
                );
                // beatoraja treats a missed CN/HCN head as two misses: both the
                // head and its paired tail become POOR immediately. If the head
                // had already produced a non-vanishing BAD, only the tail adds
                // another score event (MissCondition.ONE).
                if let Some(end_note_id) =
                    missed_charge_end_for_start(chart, note.id).filter(|_| !skip_tail)
                {
                    self.judged_notes.insert(end_note_id, Judge::Poor);
                    outcome.events.push(JudgementEvent::new(
                        Some(end_note_id),
                        lane,
                        Judge::Poor,
                        TimingSide::Slow,
                        miss_delta,
                        now,
                    ));
                }
            }
            advance_press_cursor(chart, lane, &mut lane_state.next_note_index, &self.judged_notes);

            let windows = press_window(self.window_set, self.scratch_lane_mask[lane.index()]);
            let orphan_ends = &mut self.orphan_charge_ends[lane.index()];
            while let Some(&(time, id)) = orphan_ends.first() {
                if judge_time.0 < plugin::miss_time(&self.plugin, time, windows.bad_slow_us).0 {
                    break;
                }
                orphan_ends.pop_first();
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    self.judged_notes.entry(id)
                {
                    entry.insert(Judge::Poor);
                    outcome.events.push(JudgementEvent::new(
                        Some(id),
                        lane,
                        Judge::Poor,
                        TimingSide::Slow,
                        TimeUs(judge_time.0 - time.0),
                        now,
                    ));
                }
            }

            if let Some(active) = lane_state.active_long {
                let release_margin_us =
                    long_release_margin_us(self.window_set, self.scratch_lane_mask[lane.index()]);
                if let Some(pending) = active.pending_release
                    && ((matches!(pending.judge, Judge::Bad | Judge::Poor)
                        && now.0 >= pending.released_at.0 + release_margin_us)
                        || (self.rule_mode.profile().defer_early_ln_release
                            && active.mode == LongNoteMode::Ln
                            && judge_time > active.end.end_time))
                {
                    lane_state.active_long = None;
                    let judged_note_id = active_scored_note_id(active);
                    self.judged_notes.insert(judged_note_id, pending.judge);
                    append_outcome(
                        &mut outcome,
                        with_release_overrides(
                            finalize_long_release(
                                chart,
                                lane,
                                active,
                                pending.judge,
                                pending.delta,
                                now,
                            ),
                            active,
                            pending.overrides,
                        ),
                    );
                    continue;
                }

                match active.mode {
                    LongNoteMode::Ln | LongNoteMode::Hln => {
                        if judge_time.0 > active.end.end_time.0 {
                            lane_state.active_long = None;
                            let (end_judge, overrides) = plugin::long_end_judge(
                                &self.plugin,
                                &mut self.plugin_failure,
                                chart,
                                lane,
                                &active,
                                judge_time,
                                active.start_judge,
                            );
                            self.judged_notes.insert(active.start_note_id, end_judge);
                            outcome.events.push(
                                ln_final_event(lane, active, end_judge, active.start_delta, now)
                                    .with_overrides(overrides),
                            );
                            outcome.keysounds.push(KeySoundEvent {
                                note_id: active.end.end_note_id,
                                time: now,
                                trigger: KeySoundTrigger::NoteJudged,
                            });
                        }
                    }
                    LongNoteMode::Cn | LongNoteMode::Hcn => {
                        // beatoraja uses the normal note BAD-late boundary for
                        // an unreleased CN/HCN tail. The long-end window is only
                        // used when an actual Release input occurs.
                        let windows =
                            press_window(self.window_set, self.scratch_lane_mask[lane.index()]);
                        if judge_time.0
                            >= plugin::miss_time(
                                &self.plugin,
                                active.end.end_time,
                                windows.bad_slow_us,
                            )
                            .0
                        {
                            lane_state.active_long = None;
                            let (end_judge, overrides) = plugin::long_end_judge(
                                &self.plugin,
                                &mut self.plugin_failure,
                                chart,
                                lane,
                                &active,
                                judge_time,
                                Judge::Poor,
                            );
                            self.judged_notes.insert(active.end.end_note_id, end_judge);
                            if play_keysound {
                                outcome.keysounds.push(KeySoundEvent {
                                    note_id: active.end.end_note_id,
                                    time: now,
                                    trigger: KeySoundTrigger::Miss,
                                });
                            }
                            outcome.events.push(
                                JudgementEvent::new(
                                    Some(active.end.end_note_id),
                                    lane,
                                    end_judge,
                                    TimingSide::Slow,
                                    TimeUs(judge_time.0 - active.end.end_time.0),
                                    now,
                                )
                                .with_overrides(overrides),
                            );
                        }
                    }
                }
            }
        }

        self.filter_free_zone_outcome(chart, &mut outcome);
        self.settle_free_zones(chart, now, &mut outcome);
        outcome
    }

    /// The earliest judgement time at which [`Self::process_misses_at`] misses a press
    /// note or an orphaned charge end with the current windows. Holds, HLN and free
    /// zones have their own deadlines, so callers check those separately.
    pub(crate) fn next_miss_due(&self, chart: &PlayableChart) -> Option<TimeUs> {
        let mut due = None;
        for &lane in chart.metadata.key_mode.active_lanes() {
            let bad_slow =
                press_window(self.window_set, self.scratch_lane_mask[lane.index()]).bad_slow_us;
            let state = &self.lanes[lane.index()];
            let note = next_unjudged_press_reference_note(
                chart,
                lane,
                state.next_note_index,
                &self.judged_notes,
            )
            .map(|(_, note)| note.time);
            let orphan = self.orphan_charge_ends[lane.index()].first().map(|&(time, _)| time);
            for time in note.into_iter().chain(orphan) {
                let at = plugin::miss_time(&self.plugin, time, bad_slow);
                due = Some(due.map_or(at, |due: TimeUs| due.min(at)));
            }
        }
        due
    }

    /// The earliest time at which [`Self::process_mine_passes_at`] passes a Mine or
    /// Potion on a held lane. Other passes only advance the lane's cursor.
    pub(crate) fn next_held_mine_due(
        &self,
        chart: &PlayableChart,
        lane_keyon_started_at: &[Option<TimeUs>; LANE_COUNT],
    ) -> Option<TimeUs> {
        // Bound the scan. Without a Mine or Potion nearby, stop at the last note scanned.
        const SCAN: usize = 64;
        let mut due = None;
        for &lane in chart.metadata.key_mode.active_lanes() {
            if lane_keyon_started_at[lane.index()].is_none() {
                continue;
            }
            let ahead = chart.notes_for_lane(lane).get(self.lanes[lane.index()].next_mine_index..);
            let ahead = ahead.unwrap_or_default();
            let at = ahead
                .iter()
                .take(SCAN)
                .find(|note| matches!(note.kind, NoteKind::Mine | NoteKind::Potion))
                .or_else(|| ahead.get(SCAN - 1))
                .map(|note| note.time);
            if let Some(at) = at {
                due = Some(due.map_or(at, |due: TimeUs| due.min(at)));
            }
        }
        due
    }

    pub fn process_mine_passes(
        &mut self,
        chart: &PlayableChart,
        now: TimeUs,
        lane_keyon_started_at: &[Option<TimeUs>; LANE_COUNT],
    ) -> JudgeOutcome {
        self.process_mine_passes_at(chart, now, None, lane_keyon_started_at)
    }

    pub(crate) fn process_mine_passes_at(
        &mut self,
        chart: &PlayableChart,
        now: TimeUs,
        reflected_time: Option<TimeUs>,
        lane_keyon_started_at: &[Option<TimeUs>; LANE_COUNT],
    ) -> JudgeOutcome {
        let mut outcome = JudgeOutcome::default();

        for &lane in chart.metadata.key_mode.active_lanes() {
            let lane_index = lane.index();
            let lane_state = &mut self.lanes[lane.index()];
            let notes = chart.notes_for_lane(lane);
            while let Some(note) = notes.get(lane_state.next_mine_index) {
                let mine_time = reflected_time.filter(|_| note.kind == NoteKind::Mine);
                let evaluation_time = mine_time.unwrap_or(now);
                if note.time > evaluation_time {
                    break;
                }
                lane_state.next_mine_index += 1;
                let Some(keyon_started_at) = lane_keyon_started_at[lane_index] else {
                    continue;
                };
                if note.kind == NoteKind::Potion && keyon_started_at <= note.time {
                    outcome.potion_hits.push(crate::judge::model::PotionHitEvent {
                        note_id: note.id,
                        lane,
                        time: note.time,
                        recovery: note.damage.unwrap_or_default(),
                    });
                    continue;
                }
                if note.kind != NoteKind::Mine
                    || keyon_started_at > if mine_time.is_some() { now } else { note.time }
                    || (lane_state.scratch_press_absorbed_at == Some(keyon_started_at)
                        && keyon_started_at == if mine_time.is_some() { now } else { note.time })
                {
                    continue;
                }

                let hit_time = if mine_time.is_some() { now } else { note.time };
                let mine_gauge = plugin::mine_gauge_delta(
                    &self.plugin,
                    &mut self.plugin_failure,
                    lane,
                    note.time,
                    hit_time,
                );
                outcome.mine_hits.push(MineHitEvent {
                    note_id: note.id,
                    lane,
                    damage: note.damage.unwrap_or(0.0),
                    gauge_delta: mine_gauge.map(|(delta, _)| delta),
                    gauge_basis: mine_gauge.map(|(_, basis)| basis).unwrap_or_default(),
                    sound: note.sound,
                    time: if mine_time.is_some() { now } else { note.time },
                });
            }
        }

        outcome
    }

    pub fn is_exhausted(&self, chart: &PlayableChart) -> bool {
        self.hln.is_exhausted()
            && self.orphan_charge_ends.iter().all(BTreeSet::is_empty)
            && chart.metadata.free_zones.iter().all(|z| self.judged_notes.contains_key(&z.note_id))
            && chart.metadata.key_mode.active_lanes().iter().copied().all(|lane| {
                let state = &self.lanes[lane.index()];
                state.active_long.is_none()
                    && next_unjudged_press_reference_note(
                        chart,
                        lane,
                        state.next_note_index,
                        &self.judged_notes,
                    )
                    .is_none()
            })
    }

    /// A release-judged BSS still produces the reverse Press used by physical scratch
    /// controllers. Consumes only that first matching edge, and disarms the one-shot
    /// suppression on any other Press of the lane, exactly as the scored path does.
    ///
    /// The unscored path after the result settles uses this too, so the reverse edge
    /// stays silent instead of falling through to a fallback keysound.
    pub fn consume_scratch_press_suppression(&mut self, input: InputEvent) -> bool {
        self.lanes[input.lane.index()].scratch_press_suppression.take().is_some_and(|suppression| {
            input.time.0 >= suppression.started_at.0
                && input.time.0 <= suppression.expires_at.0
                && input.scratch_direction == Some(suppression.direction)
        })
    }

    fn process_press(
        &mut self,
        chart: &PlayableChart,
        input: InputEvent,
        event_time: TimeUs,
    ) -> JudgeOutcome {
        // Consume the BSS reverse edge before it can reach a note or Mine.
        if self.consume_scratch_press_suppression(InputEvent { time: event_time, ..input }) {
            self.lanes[input.lane.index()].scratch_press_absorbed_at = Some(event_time);
            return JudgeOutcome { consumed_input: true, ..Default::default() };
        }
        self.lanes[input.lane.index()].scratch_press_absorbed_at = None;

        if let Some(mut active) = self.lanes[input.lane.index()].active_long {
            if matches!(input.lane, Lane::Scratch | Lane::Scratch2)
                && matches!(active.mode, LongNoteMode::Cn | LongNoteMode::Hcn)
                && input.scratch_direction.is_some()
                && active.scratch_direction.is_some()
                && input.scratch_direction != active.scratch_direction
            {
                let delta = input.time.0 - active.end.end_time.0;
                let windows = long_end_window(
                    self.window_set,
                    self.scratch_lane_mask[input.lane.index()],
                    delta,
                );
                let judge = classify_normal_delta(delta, windows).unwrap_or(Judge::Poor);
                self.lanes[input.lane.index()].active_long = None;
                self.judged_notes.insert(active.end.end_note_id, judge);
                let mut outcome = finalize_long_release(
                    chart,
                    input.lane,
                    active,
                    judge,
                    TimeUs(delta),
                    input.time,
                );
                outcome.consumed_input = true;
                return outcome;
            }
            if active.pending_release.take().is_some() {
                self.lanes[input.lane.index()].active_long = Some(active);
                return JudgeOutcome { consumed_input: true, ..Default::default() };
            }
            return JudgeOutcome::default();
        }

        if let Some(outcome) = self.plugin_hcn_repress(chart, input) {
            return outcome;
        }
        let rule_mode = self.rule_mode;
        let windows = press_window(self.window_set, self.scratch_lane_mask[input.lane.index()]);
        if self.plugin_failure.is_some() {
            // プラグインが失敗したプレイは止まる。表で判定を続けない。
            return JudgeOutcome::default();
        }
        let mut plugin_consume = None;
        let mut plugin_no_hold = false;
        let mut plugin_keep_ticks = false;
        let mut plugin_overrides = JudgementOverrides::default();
        let candidate = if self.plugin_wants(EventKind::Press) {
            match self.plugin_press(chart, input.lane, input.time) {
                plugin::PluginPress::Candidate {
                    candidate,
                    consume,
                    no_hold,
                    keep_ticks,
                    overrides,
                } => {
                    plugin_consume = Some(consume);
                    plugin_no_hold = no_hold;
                    plugin_keep_ticks = keep_ticks;
                    plugin_overrides = overrides;
                    Some(candidate)
                }
                plugin::PluginPress::EmptyPoor { overrides } => {
                    return JudgeOutcome {
                        events: vec![
                            JudgementEvent::new(
                                None,
                                input.lane,
                                Judge::EmptyPoor,
                                TimingSide::Fast,
                                TimeUs(0),
                                input.time,
                            )
                            .advancing(false)
                            .with_overrides(overrides),
                        ],
                        ..Default::default()
                    };
                }
                plugin::PluginPress::Nothing => None,
            }
        } else {
            select_press_candidate(self, chart, input.lane, input.time, windows)
        };
        let Some(candidate) = candidate else {
            return JudgeOutcome::default();
        };

        let note_id = candidate.note_id;
        let side = side_from_delta(candidate.delta.0);
        // A regrab can restore the HCN body after its tail has already failed.
        if candidate.judge == Judge::EmptyPoor
            && self.hcn_pairs_at(chart, input.time).any(|(_, pair)| {
                pair.lane == input.lane
                    && pair.mode.unwrap_or(chart.metadata.long_note_mode) == LongNoteMode::Hcn
                    && pair.start_time <= input.time
                    && input.time < pair.end_time
                    && !chart.is_dummy_long(pair)
            })
        {
            return JudgeOutcome { consumed_input: true, ..Default::default() };
        }
        let Some(note) = self.note_by_id(chart, note_id) else {
            debug_assert!(false, "candidate note {note_id:?} must exist in chart");
            return JudgeOutcome::default();
        };
        let mut events = Vec::new();
        if rule_mode.profile().multi_bad {
            for extra in lr2oraja_multi_bad_candidates(
                chart,
                input.lane,
                input.time,
                windows,
                note,
                candidate,
                &self.judged_notes,
            ) {
                let hln = hln::is_hln_head(chart, extra.note_id);
                if hln
                    && !chart.long_notes.iter().any(|pair| {
                        pair.start_note_id == extra.note_id && input.time >= pair.end_time
                    })
                {
                    continue;
                }
                if self.bad_judge_vanish || hln {
                    self.judged_notes.insert(extra.note_id, Judge::Bad);
                    if let Some(pair) = charge_pair_for_start(chart, extra.note_id) {
                        self.orphan_charge_ends[input.lane.index()]
                            .insert((pair.end_time, pair.end_note_id));
                    }
                } else {
                    self.attempted_notes.insert(extra.note_id);
                }
                events.push(
                    JudgementEvent::new(
                        Some(extra.note_id),
                        input.lane,
                        Judge::Bad,
                        side_from_delta(extra.delta.0),
                        extra.delta,
                        input.time,
                    )
                    .scored(!hln)
                    .advancing(self.bad_judge_vanish && !hln),
                );
            }
        }
        if candidate.judge == Judge::EmptyPoor {
            if !self.bad_judge_vanish && candidate.delta.0 != 0 {
                self.attempted_notes.insert(note_id);
            }
            let mut outcome =
                empty_poor(input.lane, side, candidate.delta, input.time, note_id, events);
            if let Some(last) = outcome.events.last_mut() {
                last.overrides = plugin_overrides;
            }
            return outcome;
        }
        let note_vanishes = plugin_consume.unwrap_or_else(|| {
            candidate.judge != Judge::Bad
                || self.bad_judge_vanish
                || hln::is_hln_head(chart, note.id)
        });
        let lane_state = &mut self.lanes[input.lane.index()];
        lane_state.last_press_time = Some(note.time);
        if note_vanishes {
            self.attempted_notes.remove(&note.id);
            self.judged_notes.insert(note.id, candidate.judge);
        } else {
            self.attempted_notes.insert(note.id);
        }

        // 保持を始めない LN 系の始点：始点の判定だけで終わる（終端の判定なし）。
        let unheld_long_start = plugin_no_hold && note_vanishes && note.kind == NoteKind::LongStart;
        if unheld_long_start && !plugin_keep_ticks {
            // 押している途中にならず、Tick も押し直しも来ない。keep_ticks のときは Tick と押し直しを続ける。
            self.plugin_unheld_starts.insert(note.id);
        }
        if note_vanishes
            && note.kind == NoteKind::LongStart
            && !unheld_long_start
            && let Some(mut active) =
                make_active_long(chart, note.id, candidate.judge, candidate.delta, event_time)
        {
            if matches!(input.lane, Lane::Scratch | Lane::Scratch2) {
                active.scratch_direction = input.scratch_direction;
            }
            lane_state.active_long = Some(active);
        }
        advance_press_cursor(
            chart,
            input.lane,
            &mut lane_state.next_note_index,
            &self.judged_notes,
        );
        // LN / HLN の始点は終端で確定する。
        let pending_long_start = note_vanishes
            && note.kind == NoteKind::LongStart
            && !unheld_long_start
            && !active_long_scores_on_start(chart, note.id);
        events.push(
            JudgementEvent::new(
                Some(note_id),
                input.lane,
                candidate.judge,
                side,
                candidate.delta,
                input.time,
            )
            .scored(!pending_long_start)
            .pending_long_start(pending_long_start)
            .advancing(
                note_vanishes
                    && (note.kind != NoteKind::LongStart
                        || unheld_long_start
                        || active_long_scores_on_start(chart, note.id)),
            )
            .with_overrides(plugin_overrides),
        );

        JudgeOutcome {
            events,
            keysounds: vec![KeySoundEvent {
                note_id,
                time: input.time,
                trigger: KeySoundTrigger::NoteJudged,
            }],
            consumed_input: true,
            ..Default::default()
        }
    }

    fn process_release(
        &mut self,
        chart: &PlayableChart,
        input: InputEvent,
        event_time: TimeUs,
    ) -> JudgeOutcome {
        let lane_state = &mut self.lanes[input.lane.index()];
        let Some(mut active) = lane_state.active_long else {
            return JudgeOutcome::default();
        };
        if active.mode == LongNoteMode::Hln {
            return JudgeOutcome::default(); // pair ごとの LN 合成を update_hln_input で行う。
        }
        if matches!(input.lane, Lane::Scratch | Lane::Scratch2)
            && input.scratch_direction.is_some()
            && active.scratch_direction.is_some()
            && input.scratch_direction != active.scratch_direction
        {
            lane_state.active_long = Some(active);
            return JudgeOutcome::default();
        }
        // Autoplay emits one edge per chart object, never a physical reverse
        // edge. Its next press must remain eligible even inside the 30 ms window.
        if input.source != InputSource::Auto
            && matches!(input.lane, Lane::Scratch | Lane::Scratch2)
            && matches!(active.mode, LongNoteMode::Cn | LongNoteMode::Hcn)
            && let Some(start_direction) = active.scratch_direction
            && input.scratch_direction == Some(start_direction)
        {
            // BMZ accepts stopping the scratch as a BSS tail input. Arm a short one-shot
            // suppression so the customary reverse edge cannot BAD a following scratch note.
            let delta = input.time.0 - active.end.end_time.0;
            let windows =
                long_end_window(self.window_set, self.scratch_lane_mask[input.lane.index()], delta);
            if let Some(judge) = classify_normal_delta(delta, windows) {
                let reverse_direction = match start_direction {
                    ScratchDirection::Up => ScratchDirection::Down,
                    ScratchDirection::Down => ScratchDirection::Up,
                };
                lane_state.active_long = None;
                lane_state.scratch_press_suppression = Some(ScratchPressSuppression {
                    direction: reverse_direction,
                    started_at: event_time,
                    expires_at: TimeUs(
                        event_time.0.saturating_add(BSS_REVERSE_PRESS_SUPPRESSION_US),
                    ),
                });
                self.judged_notes.insert(active.end.end_note_id, judge);
                return finalize_long_release(
                    chart,
                    input.lane,
                    active,
                    judge,
                    TimeUs(delta),
                    input.time,
                );
            }
        }
        let release_margin_us =
            long_release_margin_us(self.window_set, self.scratch_lane_mask[input.lane.index()]);

        let mut release_overrides = JudgementOverrides::default();
        match active.mode {
            LongNoteMode::Ln | LongNoteMode::Hln => {
                let end_delta = TimeUs(input.time.0 - active.end.end_time.0);
                let (judge, delta) = if end_delta.0 >= 0 {
                    (active.start_judge, active.start_delta)
                } else {
                    let windows = long_end_window(
                        self.window_set,
                        self.scratch_lane_mask[input.lane.index()],
                        end_delta.0,
                    );
                    let end_judge =
                        classify_normal_delta(end_delta.0, windows).unwrap_or(Judge::Poor);
                    let (end_judge, overrides) = plugin::release_judge(
                        &self.plugin,
                        &mut self.plugin_failure,
                        chart,
                        input.lane,
                        &active,
                        input.time,
                        end_judge,
                    );
                    release_overrides = overrides;
                    combine_ln_judgement(active, end_judge, end_delta)
                };
                // beatoraja defers an early LN release until the tail, so a regrab
                // before the tail restores the start judgement.
                let beatoraja_defer = self.rule_mode.profile().defer_early_ln_release
                    && active.mode == LongNoteMode::Ln
                    && end_delta.0 < 0
                    && delta.0 < 0
                    && !matches!(judge, Judge::Bad | Judge::Poor);
                if beatoraja_defer {
                    active.pending_release = Some(PendingLongRelease {
                        released_at: event_time,
                        judge,
                        delta: end_delta,
                        overrides: release_overrides,
                    });
                    lane_state.active_long = Some(active);
                    return JudgeOutcome { consumed_input: true, ..Default::default() };
                }
                if release_margin_us > 0
                    && end_delta.0 < 0
                    && matches!(judge, Judge::Bad | Judge::Poor)
                {
                    active.pending_release = Some(PendingLongRelease {
                        released_at: event_time,
                        judge,
                        delta,
                        overrides: release_overrides,
                    });
                    lane_state.active_long = Some(active);
                    return JudgeOutcome { consumed_input: true, ..Default::default() };
                }
                lane_state.active_long = None;
                self.judged_notes.insert(active.start_note_id, judge);
                with_release_overrides(
                    finalize_long_release(chart, input.lane, active, judge, delta, input.time),
                    active,
                    release_overrides,
                )
            }
            LongNoteMode::Cn | LongNoteMode::Hcn => {
                let delta = input.time.0 - active.end.end_time.0;
                let windows = long_end_window(
                    self.window_set,
                    self.scratch_lane_mask[input.lane.index()],
                    delta,
                );
                let judge = classify_normal_delta(delta, windows).unwrap_or(Judge::Poor);
                let (judge, release_overrides) = plugin::release_judge(
                    &self.plugin,
                    &mut self.plugin_failure,
                    chart,
                    input.lane,
                    &active,
                    input.time,
                    judge,
                );
                if release_margin_us > 0 && delta < 0 && matches!(judge, Judge::Bad | Judge::Poor) {
                    active.pending_release = Some(PendingLongRelease {
                        released_at: event_time,
                        judge,
                        delta: TimeUs(delta),
                        overrides: release_overrides,
                    });
                    lane_state.active_long = Some(active);
                    return JudgeOutcome { consumed_input: true, ..Default::default() };
                }
                lane_state.active_long = None;
                self.judged_notes.insert(active.end.end_note_id, judge);
                with_release_overrides(
                    finalize_long_release(
                        chart,
                        input.lane,
                        active,
                        judge,
                        TimeUs(delta),
                        input.time,
                    ),
                    active,
                    release_overrides,
                )
            }
        }
    }
}

mod helpers;
mod hln;
mod kaleid;

use helpers::*;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
#[cfg(test)]
pub(crate) mod tests_support {
    pub(crate) use super::tests::plugin_rule::{load_wat, override_wat};
}
