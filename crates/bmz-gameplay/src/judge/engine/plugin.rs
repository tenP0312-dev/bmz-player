//! 判定プラグインを呼ぶ所（Issue #90）。
//!
//! ノーツの管理（カーソル・判定済み・LN の状態）はこのエンジンに残し、プラグインには
//! 「候補の中のどれを、どの判定にするか」だけを聞く。プラグインが失敗したら、その
//! プレイの判定は止まる（`plugin_failure`）。本体は落ちない。

use std::collections::HashSet;
use std::sync::Arc;

use bmz_chart::model::{LongNoteMode, NoteKind as ChartNoteKind, PlayableChart};
use bmz_core::ids::NoteId;
use bmz_core::input::{InputEvent, InputKind, ScratchDirection};
use bmz_core::judge::{Judge, TimingSide};
use bmz_core::lane::{LANE_COUNT, Lane};
use bmz_core::time::TimeUs;
use bmz_judge_plugin::{
    Candidate, CandidateOrder, Event, EventKind, GaugeBasis, InputEdge, NoteEffect, NoteKind,
    NoteState, RawInputKind,
};

use super::helpers::{PressCandidate, append_outcome, is_press_reference_note, press_window};
use super::{JudgeEngine, RuleJudge};
use crate::judge::model::{
    ActiveLongNote, JudgeOutcome, JudgeWindow, JudgementEvent, JudgementOverrides,
};
use crate::plugin_rule::{PluginRule, overrides_of};

/// RawInput の答えのうち、時刻に達するまで待つ辺。
#[derive(Debug, Clone)]
pub(super) struct PendingEdge {
    input: InputEvent,
    /// 判定の時刻 − 辺の時刻（入力の遅れの補正）。
    judge_offset: i64,
}

/// 判定プラグインと、その途中の状態。内蔵ルールでは空のまま。
#[derive(Debug, Clone)]
pub(super) struct PluginState {
    /// 判定プラグイン。あるときは判定窓が `#RANK` で変わらない（`install_plugin`）。
    pub(super) rule: Option<Arc<PluginRule>>,
    pub(super) failure: Option<String>,
    /// 物理的な押下（true）・離し（false）の履歴（時刻 µs）。Tick の「押している間」に使う。
    pub(super) key_log: [Vec<(i64, bool)>; LANE_COUNT],
    /// Tick を処理し終えた時刻。
    pub(super) tick_through: Option<i64>,
    /// プラグインが `ConsumeNoHold` で消した LN 系の始点。保持を始めないので Tick の対象にしない。
    pub(super) unheld_starts: HashSet<NoteId>,
    /// RawInput の答えのうち、まだ時刻に達していない辺（frame の時間で、刻みの終わりまで遅らせたもの）。
    /// 時刻の順（同じ時刻は受け取った順）。
    pub(super) pending_edges: Vec<PendingEdge>,
}

impl Default for PluginState {
    fn default() -> Self {
        Self {
            rule: None,
            failure: None,
            key_log: std::array::from_fn(|_| Vec::new()),
            tick_through: None,
            unheld_starts: HashSet::new(),
            pending_edges: Vec::new(),
        }
    }
}

impl PluginState {
    /// ノーツを見逃しにする最初の時刻。プラグインが無いときは内蔵ルールの期限。
    pub(super) fn miss_due(&self, note_time: TimeUs, windows: JudgeWindow) -> Option<TimeUs> {
        match &self.rule {
            Some(rule) => Some(TimeUs(rule.miss_time_us(note_time.0, windows.bad_slow_us))),
            None => super::helpers::miss_due(note_time, windows),
        }
    }

    pub(super) fn expired(&self, now: TimeUs, note_time: TimeUs, windows: JudgeWindow) -> bool {
        self.miss_due(note_time, windows).is_some_and(|due| now >= due)
    }
}

/// 押下の答えのうち、ノーツの扱いに関わる部分。内蔵ルールでは既定のまま。
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PressAnswer {
    /// ノーツを判定済みにして消すか。`None` は内蔵ルールのとおり。
    pub(super) consume: Option<bool>,
    /// 消すが、LN 系の始点でも保持を始めない（`NoteEffect::ConsumeNoHold`）。
    pub(super) no_hold: bool,
    /// `no_hold` のまま、Tick と HCN の押し直しは続ける（`NoteEffect::ConsumeUnheld`）。
    pub(super) keep_ticks: bool,
    pub(super) overrides: JudgementOverrides,
}

/// 押下に対するプラグインの答えを、エンジンの形に直したもの。
pub(super) enum PluginPress {
    /// 候補を選んだ。
    Candidate { candidate: PressCandidate, answer: PressAnswer },
    /// ノーツに結びつかない空 POOR。
    EmptyPoor { overrides: JudgementOverrides },
    /// 何もしない（候補が無い、プラグインが見送った、プラグインが失敗した）。
    Nothing,
}

impl JudgeEngine {
    /// 判定プラグインを使う。表（判定窓）は呼び出し側が `set_window_set` で入れる。
    pub fn install_plugin(&mut self, rule: Arc<PluginRule>) {
        self.core.bad_judge_vanish = rule.profile().early_bad_consumes;
        self.core.plugin.rule = Some(rule);
    }

    pub fn plugin(&self) -> Option<&Arc<PluginRule>> {
        self.core.plugin.rule.as_ref()
    }

    /// プラグインが失敗したときの理由。あれば、そのプレイは止める。
    pub fn plugin_failure(&self) -> Option<&str> {
        self.core.plugin.failure.as_deref()
    }

    pub(super) fn plugin_wants(&self, kind: EventKind) -> bool {
        self.core.plugin.failure.is_none()
            && self.core.plugin.rule.as_ref().is_some_and(|p| p.wants(kind))
    }

    fn fail_plugin(&mut self, event: &'static str, error: impl std::fmt::Display) {
        let id = self.core.plugin.rule.as_ref().map_or("", |rule| rule.id());
        record_failure(&mut self.core.plugin.failure, id, event, error);
    }

    /// 生の入力（鍵盤・皿）を RawInput としてプラグインに渡し、押下・離しの辺を受け取る。
    ///
    /// 皿の向きつきの入力は `Analog`（`value` = 上 +1 / 下 -1）、ほかは押した・離した。
    /// 失敗したとき（辺が出来事の時刻より後ろのときも含む）は `None`。
    pub(super) fn plugin_raw_edges(&mut self, input: InputEvent) -> Option<Vec<InputEdge>> {
        let rule = self.core.plugin.rule.clone()?;
        let mut event = Event::new(EventKind::RawInput, input.lane, input.time.0);
        match (input.scratch_direction, input.kind) {
            (Some(direction), InputKind::Press) => {
                event.raw_kind = RawInputKind::Analog;
                event.value = match direction {
                    ScratchDirection::Up => 1,
                    ScratchDirection::Down => -1,
                };
            }
            (_, InputKind::Press) => event.raw_kind = RawInputKind::Down,
            (_, InputKind::Release) => event.raw_kind = RawInputKind::Up,
        }
        event.holding = self.core.lanes[input.lane.index()].active_long.is_some();
        match rule.call(&event) {
            Ok(response) => {
                let latest = rule.latest_edge_us(input.time.0);
                if response.edges.iter().any(|edge| edge.time_us > latest) {
                    self.fail_plugin("raw_input", "an input edge is later than the raw input");
                    return None;
                }
                Some(response.edges)
            }
            Err(error) => {
                self.fail_plugin("raw_input", error);
                None
            }
        }
    }

    /// 生の入力を、プラグインが返した押下・離しの辺として処理する。
    ///
    /// 押下そのものの判定（2 つ目の値）は、最初に判定された辺のもの。
    pub(super) fn process_plugin_raw_input(
        &mut self,
        chart: &PlayableChart,
        input: InputEvent,
        judge_time: TimeUs,
    ) -> (JudgeOutcome, Option<JudgementEvent>) {
        // 刻みの終わりまで待たせた辺のうち、この入力の時刻までに達したものを先に処理する
        // （時刻の順を守る。待ちの辺が、あとから届いた入力の辺より後に処理されないように）。
        let mut outcome = JudgeOutcome::default();
        self.drain_pending_edges(chart, input.time, None, &mut outcome);
        if self.core.plugin.failure.is_some() {
            return (outcome, None);
        }
        let Some(edges) = self.plugin_raw_edges(input) else {
            return (outcome, None);
        };
        let mut press = None;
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
            let (edge_outcome, edge_press) =
                self.process_edge(chart, edge_input, edge_judge_time, None, false);
            outcome.press_judgement_note =
                outcome.press_judgement_note.or(edge_outcome.press_judgement_note);
            press = press.or(edge_press);
            append_outcome(&mut outcome, edge_outcome);
        }
        (outcome, press)
    }

    /// プラグインがあるときの押下。候補の選び方はプラグインに聞き、聞かない設定なら内蔵の選び方を使う。
    pub(super) fn process_plugin_press(
        &mut self,
        chart: &PlayableChart,
        input: InputEvent,
        event_time: TimeUs,
    ) -> JudgeOutcome {
        if let Some(outcome) = self.plugin_hcn_repress(chart, input) {
            return outcome;
        }
        if self.core.plugin.failure.is_some() {
            // プラグインが失敗したプレイは止まる。表で判定を続けない。
            return JudgeOutcome::default();
        }
        let windows =
            press_window(self.core.window_set, self.core.scratch_lane_mask[input.lane.index()]);
        let (candidate, answer) = if self.plugin_wants(EventKind::Press) {
            match self.plugin_press(chart, input.lane, input.time) {
                PluginPress::Candidate { candidate, answer } => (candidate, answer),
                PluginPress::EmptyPoor { overrides } => {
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
                PluginPress::Nothing => return JudgeOutcome::default(),
            }
        } else {
            let RuleJudge::Standard(standard) = &self.rule else {
                return JudgeOutcome::default();
            };
            let Some(candidate) =
                standard.select_press_candidate(&self.core, chart, input.lane, input.time, windows)
            else {
                return JudgeOutcome::default();
            };
            (candidate, PressAnswer::default())
        };
        self.apply_press_candidate(chart, input, event_time, windows, candidate, answer)
    }

    /// 後ろの時刻の辺を、時刻の順に待たせる。
    pub(super) fn queue_plugin_edge(&mut self, input: InputEvent, judge_offset: i64) {
        let at = input.time.0;
        let index = self.core.plugin.pending_edges.partition_point(|p| p.input.time.0 <= at);
        self.core.plugin.pending_edges.insert(index, PendingEdge { input, judge_offset });
    }

    /// 時刻に達した待ち辺（`limit` があればその時刻まで）を、順に通常の入力として処理する。
    pub(super) fn drain_pending_edges(
        &mut self,
        chart: &PlayableChart,
        now: TimeUs,
        limit: Option<i64>,
        outcome: &mut JudgeOutcome,
    ) {
        let bound = limit.map_or(now.0, |limit| limit.min(now.0));
        while self.core.plugin.failure.is_none()
            && self.core.plugin.pending_edges.first().is_some_and(|p| p.input.time.0 <= bound)
        {
            let pending = self.core.plugin.pending_edges.remove(0);
            let judge_time = TimeUs(pending.input.time.0 + pending.judge_offset);
            let edge_outcome = self.process_edge(chart, pending.input, judge_time, None, false).0;
            append_outcome(outcome, edge_outcome);
        }
    }

    /// 「次の締め切り」に達していれば Deadline を渡し、答えの辺を順に通常の入力として処理する。
    /// 待ち辺（`queue_plugin_edge`）も、時刻に達したものを同じ順序で処理する。
    pub(super) fn run_plugin_deadline(
        &mut self,
        chart: &PlayableChart,
        now: TimeUs,
        judge_time_offset: i64,
    ) -> JudgeOutcome {
        let mut outcome = JudgeOutcome::default();
        if self.core.plugin.failure.is_some() {
            return outcome;
        }
        let Some(rule) = self.core.plugin.rule.clone() else { return outcome };
        let due_deadline = rule.pending_deadline().filter(|&d| now.0 >= d);
        // 締め切りより前（同じ時刻を含む）の待ち辺を先に、そのあとに Deadline、残りの待ち辺を最後に処理する。
        self.drain_pending_edges(chart, now, due_deadline, &mut outcome);
        let Some(deadline) = due_deadline else {
            return outcome;
        };
        let event = Event::new(EventKind::Deadline, Lane::ALL[0], deadline);
        let response = match rule.call(&event) {
            Ok(response) => response,
            Err(error) => {
                self.fail_plugin("deadline", error);
                return outcome;
            }
        };
        if response.edges.iter().any(|edge| edge.time_us > deadline) {
            self.fail_plugin("deadline", "an input edge is later than the deadline");
            return outcome;
        }
        for edge in response.edges {
            let input = InputEvent {
                source: bmz_core::input::InputSource::Human,
                lane: edge.lane,
                kind: if edge.press { InputKind::Press } else { InputKind::Release },
                time: TimeUs(edge.time_us),
                device_kind: bmz_core::input::InputDeviceKind::Keyboard,
                scratch_direction: None,
            };
            let judge_time = TimeUs(edge.time_us + judge_time_offset);
            let edge_outcome = self.process_edge(chart, input, judge_time, None, false).0;
            append_outcome(&mut outcome, edge_outcome);
        }
        self.drain_pending_edges(chart, now, None, &mut outcome);
        outcome
    }

    /// プラグインが決める見逃しの時刻（gameplay スレッドの起床に使う）。プラグインが無いときは `None`。
    pub fn plugin_miss_time(&self, lane: Lane, note_time: TimeUs) -> Option<TimeUs> {
        let rule = self.core.plugin.rule.as_ref()?;
        let bad_slow =
            press_window(self.core.window_set, self.core.scratch_lane_mask[lane.index()])
                .bad_slow_us;
        Some(TimeUs(rule.miss_time_us(note_time.0, bad_slow)))
    }

    /// プラグインの次の締め切り（絶対時刻 µs）。gameplay スレッドの起床に使う。
    pub fn plugin_deadline(&self) -> Option<TimeUs> {
        if self.core.plugin.failure.is_some() {
            return None;
        }
        let deadline = self.core.plugin.rule.as_ref()?.pending_deadline();
        let edge = self.core.plugin.pending_edges.first().map(|p| p.input.time.0);
        deadline.into_iter().chain(edge).min().map(TimeUs)
    }

    pub(super) fn plugin_press(
        &mut self,
        chart: &PlayableChart,
        lane: Lane,
        input_time: TimeUs,
    ) -> PluginPress {
        let Some(rule) = self.core.plugin.rule.clone() else { return PluginPress::Nothing };
        let profile = rule.profile();
        let early = i64::from(profile.candidate_early_us);
        let late = i64::from(profile.candidate_late_us);
        let max = profile.candidate_max as usize;

        let nearest = profile.candidate_order == CandidateOrder::Nearest;
        let notes = chart.notes_for_lane(lane);
        let start = notes.partition_point(|note| note.time.0 < input_time.0 - late);
        let mut ids: Vec<(NoteId, TimeUs)> = Vec::new();
        let mut candidates: Vec<Candidate> = Vec::new();
        for note in &notes[start..] {
            // 近い順のときは、範囲の中の全部から選ぶ（古い順の上限で近いノーツを落とさない）。
            if note.time.0 > input_time.0 + early || (!nearest && candidates.len() >= max) {
                break;
            }
            if !is_press_reference_note(note) {
                continue;
            }
            let judged = self.core.judged_notes.contains_key(&note.id);
            if judged && !profile.include_judged {
                continue;
            }
            let delta = input_time.0 - note.time.0;
            let rounded = rule.rounded_delta_us(input_time.0, note.time.0);
            let (kind, end_time_us) = long_kind(chart, note.id, note.kind);
            candidates.push(Candidate {
                kind,
                state: if judged { NoteState::Judged } else { NoteState::Unjudged },
                note_time_us: note.time.0,
                end_time_us,
                delta_us: rounded.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            });
            ids.push((note.id, TimeUs(delta)));
        }

        if nearest {
            // 距離（丸めた |入力 − ノーツ|）の昇順。同じ距離は `tie_break`（0 = 古い方）。
            // 元の並びは古い順なので、安定ソートの前に必要なら逆順にする。
            let mut order: Vec<usize> = (0..candidates.len()).collect();
            if profile.tie_prefers_newer {
                order.reverse();
            }
            order.sort_by_key(|&i| i64::from(candidates[i].delta_us).abs());
            order.truncate(max);
            candidates = order.iter().map(|&i| candidates[i]).collect();
            ids = order.iter().map(|&i| ids[i]).collect();
        }

        let mut event = Event::new(EventKind::Press, lane, input_time.0);
        event.candidates = candidates;
        let response = match rule.call(&event) {
            Ok(response) => response,
            Err(error) => {
                self.fail_plugin("press", error);
                return PluginPress::Nothing;
            }
        };
        let overrides = overrides_of(&response);
        let Some(verdict) = response.verdict else { return PluginPress::Nothing };
        match verdict.candidate {
            Some(index) => {
                let (note_id, delta) = ids[index];
                PluginPress::Candidate {
                    candidate: PressCandidate { note_id, judge: verdict.judge, delta },
                    answer: PressAnswer {
                        consume: Some(!matches!(verdict.note_effect, NoteEffect::Keep)),
                        no_hold: matches!(
                            verdict.note_effect,
                            NoteEffect::ConsumeNoHold | NoteEffect::ConsumeUnheld
                        ),
                        keep_ticks: verdict.note_effect == NoteEffect::ConsumeUnheld,
                        overrides,
                    },
                }
            }
            None if verdict.judge == Judge::EmptyPoor => PluginPress::EmptyPoor { overrides },
            None => PluginPress::Nothing,
        }
    }
}

/// プラグインの最初の失敗を記録する。以降、そのプレイの入力は判定されない（本体は落ちず、プレイが止まる）。
///
/// 失敗の理由は画面に出ないので、ログに残す（入力が抜けたように見える原因を、実機のログから追えるように）。
pub(super) fn record_failure(
    failure: &mut Option<String>,
    plugin_id: &str,
    event: &'static str,
    error: impl std::fmt::Display,
) {
    if failure.is_none() {
        tracing::warn!(
            plugin = plugin_id,
            event,
            %error,
            "judge plugin failed; the play is stopped and later inputs are not judged"
        );
        *failure = Some(error.to_string());
    }
}

/// 見逃しのノーツの判定。プラグインが Miss を受けるときだけ聞き、普通は POOR。
///
/// 見逃しの処理はレーンの状態を借りたまま呼ぶので、エンジン全体ではなく、
/// 使う 2 つの欄だけを受け取る。
pub(super) fn miss_judge(
    plugin: &Option<Arc<PluginRule>>,
    failure: &mut Option<String>,
    chart: &PlayableChart,
    lane: Lane,
    note_id: NoteId,
    note_time: TimeUs,
    now: TimeUs,
) -> (Judge, JudgementOverrides, bool) {
    let plain = (Judge::Poor, JudgementOverrides::default(), false);
    let Some(rule) = plugin else { return plain };
    if failure.is_some() || !rule.wants(EventKind::Miss) {
        return plain;
    }
    let kind = chart.note_by_id(note_id).map(|n| n.kind).unwrap_or(ChartNoteKind::Tap);
    let (note_kind, end_time_us) = long_kind(chart, note_id, kind);
    let mut event = Event::new(EventKind::Miss, lane, now.0);
    event.candidates = vec![Candidate {
        kind: note_kind,
        state: NoteState::Unjudged,
        note_time_us: note_time.0,
        end_time_us,
        delta_us: rule
            .rounded_delta_us(now.0, note_time.0)
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    }];
    match rule.call(&event) {
        Ok(response) => {
            let judge = response.verdict.map_or(Judge::Poor, |v| v.judge);
            (judge, overrides_of(&response), response.skip_tail)
        }
        Err(error) => {
            record_failure(failure, rule.id(), "miss", error);
            plain
        }
    }
}

/// 見逃しの出来事に付ける時刻（`PluginRule::miss_event_time_us`）。
pub(super) fn miss_event_time(
    plugin: &Option<Arc<PluginRule>>,
    processed: TimeUs,
    note_time: TimeUs,
    windows: JudgeWindow,
) -> TimeUs {
    match plugin {
        Some(rule) => {
            let miss_at = rule.miss_time_us(note_time.0, windows.bad_slow_us);
            TimeUs(rule.miss_event_time_us(processed.0, miss_at))
        }
        None => processed,
    }
}

impl PluginState {
    /// 離した入力に対する LN / CN / HCN の終端の判定。プラグインが Release を受けるときだけ聞き、
    /// 聞かないときは表で決めた `table_judge` のまま。
    ///
    /// 候補は「押している途中のノーツ」1 つ（`delta_us` は離した時刻 − 終端の時刻）。
    pub(super) fn release_judge(
        &mut self,
        chart: &PlayableChart,
        lane: Lane,
        active: &ActiveLongNote,
        input_time: TimeUs,
        table_judge: Judge,
    ) -> (Judge, JudgementOverrides) {
        let plain = (table_judge, JudgementOverrides::default());
        let Some(rule) = &self.rule else { return plain };
        if self.failure.is_some() || !rule.wants(EventKind::Release) {
            return plain;
        }
        let start_time =
            chart.note_by_id(active.start_note_id).map_or(active.started_at.0, |n| n.time.0);
        let kind = match active.mode {
            LongNoteMode::Ln | LongNoteMode::Hln => NoteKind::Ln,
            LongNoteMode::Cn => NoteKind::Cn,
            LongNoteMode::Hcn => NoteKind::Hcn,
        };
        let mut event = Event::new(EventKind::Release, lane, input_time.0);
        event.aux_time_us = active.started_at.0;
        event.candidates = vec![Candidate {
            kind,
            state: NoteState::Holding,
            note_time_us: start_time,
            end_time_us: active.end.end_time.0,
            delta_us: rule
                .rounded_delta_us(input_time.0, active.end.end_time.0)
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        }];
        match rule.call(&event) {
            Ok(response) => {
                let judge = response.verdict.map_or(table_judge, |v| v.judge);
                (judge, overrides_of(&response))
            }
            Err(error) => {
                record_failure(&mut self.failure, rule.id(), "release", error);
                plain
            }
        }
    }
}

/// LN / CN / HCN の終端に、離されないまま達したときの判定。聞かないときは `default_judge`
/// （LN は始点の判定、CN / HCN は POOR）のまま。候補は「押している途中のノーツ」1 つ。
#[allow(clippy::too_many_arguments)]
pub(super) fn long_end_judge(
    plugin: &Option<Arc<PluginRule>>,
    failure: &mut Option<String>,
    chart: &PlayableChart,
    lane: Lane,
    active: &ActiveLongNote,
    now: TimeUs,
    default_judge: Judge,
) -> (Judge, JudgementOverrides) {
    let plain = (default_judge, JudgementOverrides::default());
    let Some(rule) = plugin else { return plain };
    if failure.is_some() || !rule.wants(EventKind::LongEnd) {
        return plain;
    }
    let mut event = Event::new(EventKind::LongEnd, lane, now.0);
    event.aux_time_us = active.started_at.0;
    event.holding = true;
    event.candidates = vec![long_candidate(chart, active, rule, now)];
    match rule.call(&event) {
        Ok(response) => {
            let judge = response.verdict.map_or(default_judge, |v| v.judge);
            (judge, overrides_of(&response))
        }
        Err(error) => {
            record_failure(failure, rule.id(), "long_end", error);
            plain
        }
    }
}

fn long_candidate(
    chart: &PlayableChart,
    active: &ActiveLongNote,
    rule: &PluginRule,
    now: TimeUs,
) -> Candidate {
    let start_time =
        chart.note_by_id(active.start_note_id).map_or(active.started_at.0, |n| n.time.0);
    Candidate {
        kind: match active.mode {
            LongNoteMode::Ln | LongNoteMode::Hln => NoteKind::Ln,
            LongNoteMode::Cn => NoteKind::Cn,
            LongNoteMode::Hcn => NoteKind::Hcn,
        },
        state: NoteState::Holding,
        note_time_us: start_time,
        end_time_us: active.end.end_time.0,
        delta_us: rule
            .rounded_delta_us(now.0, active.end.end_time.0)
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    }
}

/// 地雷を踏んだときの、プラグインによるゲージの増減（1/10000）。聞かない・返さないときは `None`
/// （そのときはノーツの `damage` を使う）。
pub(super) fn mine_gauge_delta(
    plugin: &Option<Arc<PluginRule>>,
    failure: &mut Option<String>,
    lane: Lane,
    note_time: TimeUs,
    now: TimeUs,
) -> Option<(i32, GaugeBasis)> {
    let rule = plugin.as_ref()?;
    if failure.is_some() || !rule.wants(EventKind::Mine) {
        return None;
    }
    let mut event = Event::new(EventKind::Mine, lane, now.0);
    event.holding = true;
    event.candidates = vec![Candidate {
        kind: NoteKind::Mine,
        state: NoteState::Unjudged,
        note_time_us: note_time.0,
        end_time_us: 0,
        delta_us: rule
            .rounded_delta_us(now.0, note_time.0)
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    }];
    match rule.call(&event) {
        Ok(response) => response.gauge_delta.map(|delta| (delta, response.gauge_basis)),
        Err(error) => {
            record_failure(failure, rule.id(), "mine", error);
            None
        }
    }
}

fn long_kind(chart: &PlayableChart, id: NoteId, kind: ChartNoteKind) -> (NoteKind, i64) {
    if kind != ChartNoteKind::LongStart {
        return (NoteKind::Normal, 0);
    }
    match chart.long_notes.iter().find(|pair| pair.start_note_id == id) {
        Some(pair) => {
            let kind = match pair.mode.unwrap_or(chart.metadata.long_note_mode) {
                LongNoteMode::Ln | LongNoteMode::Hln => NoteKind::Ln,
                LongNoteMode::Cn => NoteKind::Cn,
                LongNoteMode::Hcn => NoteKind::Hcn,
            };
            (kind, pair.end_time.0)
        }
        None => (NoteKind::Normal, 0),
    }
}
