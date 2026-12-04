//! 判定プラグインを呼ぶ所（Issue #90）。
//!
//! ノーツの管理（カーソル・判定済み・LN の状態）はこのエンジンに残し、プラグインには
//! 「候補の中のどれを、どの判定にするか」だけを聞く。プラグインが失敗したら、その
//! プレイの判定は止まる（`plugin_failure`）。本体は落ちない。

use std::sync::Arc;

use bmz_chart::model::{LongNoteMode, NoteKind as ChartNoteKind, PlayableChart};
use bmz_core::ids::NoteId;
use bmz_core::judge::Judge;
use bmz_core::lane::Lane;
use bmz_core::time::TimeUs;
use bmz_judge_plugin::{Candidate, Event, EventKind, NoteEffect, NoteKind, NoteState};

use super::JudgeEngine;
use super::helpers::{PressCandidate, is_press_reference_note};
use crate::plugin_rule::PluginRule;

/// 押下に対するプラグインの答えを、エンジンの形に直したもの。
pub(super) enum PluginPress {
    /// 候補を選んだ。`consume` は、そのノーツを判定済みにして消すか。
    Candidate { candidate: PressCandidate, consume: bool },
    /// ノーツに結びつかない空 POOR。
    EmptyPoor,
    /// 何もしない（候補が無い、プラグインが見送った、プラグインが失敗した）。
    Nothing,
}

impl JudgeEngine {
    /// 判定プラグインを使う。表（判定窓）は呼び出し側が `set_window_set` で入れる。
    pub fn install_plugin(&mut self, rule: Arc<PluginRule>) {
        self.bad_judge_vanish = rule.profile().early_bad_consumes;
        self.plugin_fixed_windows = true;
        self.plugin = Some(rule);
    }

    pub fn plugin(&self) -> Option<&Arc<PluginRule>> {
        self.plugin.as_ref()
    }

    /// プラグインが失敗したときの理由。あれば、そのプレイは止める。
    pub fn plugin_failure(&self) -> Option<&str> {
        self.plugin_failure.as_deref()
    }

    pub(super) fn plugin_wants(&self, kind: EventKind) -> bool {
        self.plugin_failure.is_none() && self.plugin.as_ref().is_some_and(|p| p.wants(kind))
    }

    fn fail_plugin(&mut self, error: impl std::fmt::Display) {
        if self.plugin_failure.is_none() {
            self.plugin_failure = Some(error.to_string());
        }
    }

    pub(super) fn plugin_press(
        &mut self,
        chart: &PlayableChart,
        lane: Lane,
        input_time: TimeUs,
    ) -> PluginPress {
        let Some(rule) = self.plugin.clone() else { return PluginPress::Nothing };
        let profile = rule.profile();
        let early = i64::from(profile.candidate_early_us);
        let late = i64::from(profile.candidate_late_us);
        let max = profile.candidate_max as usize;

        let notes = chart.notes_for_lane(lane);
        let start = notes.partition_point(|note| note.time.0 < input_time.0 - late);
        let mut ids: Vec<(NoteId, TimeUs)> = Vec::new();
        let mut candidates: Vec<Candidate> = Vec::new();
        for note in &notes[start..] {
            if note.time.0 > input_time.0 + early || candidates.len() >= max {
                break;
            }
            if !is_press_reference_note(note) {
                continue;
            }
            let judged = self.judged_notes.contains_key(&note.id);
            if judged && !profile.include_judged {
                continue;
            }
            let delta = input_time.0 - note.time.0;
            let (kind, end_time_us) = long_kind(chart, note.id, note.kind);
            candidates.push(Candidate {
                kind,
                state: if judged { NoteState::Judged } else { NoteState::Unjudged },
                note_time_us: note.time.0,
                end_time_us,
                delta_us: delta.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            });
            ids.push((note.id, TimeUs(delta)));
        }

        let mut event = Event::new(EventKind::Press, lane, input_time.0);
        event.candidates = candidates;
        let response = match rule.call(&event) {
            Ok(response) => response,
            Err(error) => {
                self.fail_plugin(error);
                return PluginPress::Nothing;
            }
        };
        let Some(verdict) = response.verdict else { return PluginPress::Nothing };
        match verdict.candidate {
            Some(index) => {
                let (note_id, delta) = ids[index];
                PluginPress::Candidate {
                    candidate: PressCandidate { note_id, judge: verdict.judge, delta },
                    consume: !matches!(verdict.note_effect, NoteEffect::Keep),
                }
            }
            None if verdict.judge == Judge::EmptyPoor => PluginPress::EmptyPoor,
            None => PluginPress::Nothing,
        }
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
) -> Judge {
    let Some(rule) = plugin else { return Judge::Poor };
    if failure.is_some() || !rule.wants(EventKind::Miss) {
        return Judge::Poor;
    }
    let kind = chart.note_by_id(note_id).map(|n| n.kind).unwrap_or(ChartNoteKind::Tap);
    let (note_kind, end_time_us) = long_kind(chart, note_id, kind);
    let mut event = Event::new(EventKind::Miss, lane, now.0);
    event.candidates = vec![Candidate {
        kind: note_kind,
        state: NoteState::Unjudged,
        note_time_us: note_time.0,
        end_time_us,
        delta_us: (now.0 - note_time.0).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    }];
    match rule.call(&event) {
        Ok(response) => response.verdict.map_or(Judge::Poor, |v| v.judge),
        Err(error) => {
            failure.get_or_insert_with(|| error.to_string());
            Judge::Poor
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
