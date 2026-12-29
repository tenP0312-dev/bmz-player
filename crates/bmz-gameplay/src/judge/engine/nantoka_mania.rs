//! ナントカマニア（9K 以外）の押下の相手の選び方と、CN / HCN の終端の扱い。
//! 判定幅は [`crate::judge::window::nantoka_mania_judge_windows`]。

use super::*;
use crate::judge::model::UnjudgedEnd;

/// 押下の相手を選ぶ。
///
/// ノーツの `empty_poor_fast_us` 前から `empty_poor_slow_us` 後の範囲で、未判定の一番近いもの
/// （同じ距離なら新しい方）を選ぶ。その差が判定幅の中ならその判定、早すぎれば空 POOR。
/// 未判定が無く、判定済みのノーツがあれば空 POOR。判定アルゴリズムの設定は使わない。
pub(super) fn select_press_candidate(
    core: &JudgeCore,
    chart: &PlayableChart,
    lane: Lane,
    input_time: TimeUs,
    windows: JudgeWindow,
) -> Option<PressCandidate> {
    let notes = chart.notes_for_lane(lane);
    let earliest = input_time.0.saturating_sub(windows.empty_poor_slow_us);
    let start = notes.partition_point(|note| note.time.0 < earliest);
    let mut unjudged: Option<(&NoteEvent, i64)> = None;
    let mut judged: Option<(&NoteEvent, i64)> = None;
    for note in &notes[start..] {
        let delta = input_time.0 - note.time.0;
        if delta < -windows.empty_poor_fast_us {
            break;
        }
        if !is_press_reference_note(note) {
            continue;
        }
        let nearest =
            if core.judged_notes.contains_key(&note.id) { &mut judged } else { &mut unjudged };
        // 後のノーツほど新しいので、同じ距離なら置き換える。
        if nearest.is_none_or(|(_, best)| delta.abs() <= best.abs()) {
            *nearest = Some((note, delta));
        }
    }
    let Some((note, delta)) = unjudged else {
        return judged.map(|(note, delta)| PressCandidate {
            note_id: note.id,
            judge: Judge::EmptyPoor,
            delta: TimeUs(delta),
        });
    };
    // LN / HLN の始点は、DX と同じく遅い側は GOOD までしか判定しない。
    if note.kind == NoteKind::LongStart
        && delta > good_width(delta, windows)
        && LongHead::find(chart, core.chart_index.as_deref(), note.id)
            .is_some_and(|head| !head.charge())
    {
        return None;
    }
    let judge = classify_normal_delta(delta, windows).unwrap_or(Judge::EmptyPoor);
    Some(PressCandidate { note_id: note.id, judge, delta: TimeUs(delta) })
}

/// CN / HCN の終端を、判定を出さずに処理済みにする。
pub(super) fn skip_charge_tail(
    judged_notes: &mut HashMap<NoteId, Judge>,
    head: LongHead<'_>,
    time: TimeUs,
    outcome: &mut JudgeOutcome,
) {
    let note_id = head.pair.end_note_id;
    // HCN の離し中のキー音の消音は、終端が BAD 以下かどうかで決まる。
    judged_notes.insert(note_id, Judge::Poor);
    outcome.unjudged_ends.push(UnjudgedEnd { note_id, lane: head.pair.lane, time });
}
