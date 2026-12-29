//! 使う区間（曲の使い方）とつなぎ。
//!
//! テンポが近く一定なら「混ぜる」、少し離れていれば「フェードアウト」、大きく離れていれば「カット」。
//! カット・フェードでは、前の曲を最後のノーツ（ロングノーツの終点を含む）の次の小節線で止め、
//! 次の曲を最初のノーツがある小節の頭から始める。混ぜるときは、前の曲の最後のノーツと次の曲の
//! 最初のノーツが、譜面交代位置のすぐ前後に来るように区間を合わせる。
//! 決めたつなぎは、2 曲だけの小さなセットで合成して確かめる（ロングノーツをまたぐ位置は選ばない）。
//! 固定した区間・つなぎは変えない。

use std::sync::Arc;

use bmz_chart::model::PlayableChart;

use crate::analysis::TrackAnalysis;
use crate::compile::compile;
use crate::issue::{Issue, IssueKind};
use crate::plan::{MAX_OVERLAP_MS, MixPlan, MixTrack, MixTransition, TransitionType};

use super::JoinSettings;

/// 混ぜる長さは、どちらの曲の使う長さの 45% までにする。
const MAX_BLEND_FRACTION: f64 = 0.45;
/// 最後のノーツの次の小節線が無い譜面で、最後のノーツの後ろに足す長さ（ms）。
const NO_BAR_TAIL_MS: i64 = 500;
const FADE_MIN_MS: i64 = 1500;
const FADE_MAX_MS: i64 = 4000;

/// 区間とつなぎを決める。`plan_range[i]` / `plan_join[j]` が偽のものは触らない。固定した区間・つなぎも触らない。
/// 合成して問題が残ったつなぎ（0 始まり）を返す。
pub(super) fn plan(
    plan: &mut MixPlan,
    charts: &[Arc<PlayableChart>],
    analyses: &[TrackAnalysis],
    opts: &JoinSettings,
    plan_range: &[bool],
    plan_join: &[bool],
) -> Vec<usize> {
    plan.normalize_transitions();
    for i in 0..plan.tracks.len() {
        if plan_range[i] && !plan.tracks[i].lock_range {
            let (in_ms, out_ms) = window(&analyses[i], opts);
            plan.tracks[i].in_ms = in_ms;
            plan.tracks[i].out_ms = out_ms;
        }
    }
    for (j, planned) in plan_join.iter().enumerate() {
        if *planned && !plan.transitions[j].locked {
            plan_one(plan, j, charts, analyses, opts);
        }
    }
    settle(plan, charts, analyses, opts, plan_join)
}

/// 曲の使い方に合わせた、使う区間。
fn window(a: &TrackAnalysis, opts: &JoinSettings) -> (i64, Option<i64>) {
    let Some(len) = opts.usage.segment_ms() else {
        return (0, None);
    };
    let natural_in = a.in_point_before_first_note();
    let natural_out = a.out_point_after_last_note(NO_BAR_TAIL_MS);
    if natural_out - natural_in <= len + len / 4 {
        return (0, None);
    }
    // ノーツが一番多い窓（小節線から小節線）。同じなら先の方
    let mut best = (natural_in, a.notes_between(natural_in, natural_in + len));
    for bar in a.bars.iter().copied().filter(|b| *b > natural_in && *b + len <= natural_out) {
        let count = a.notes_between(bar, bar + len);
        if count > best.1 {
            best = (bar, count);
        }
    }
    let out = a.bar_at_or_after(best.0 + len).filter(|o| *o < natural_out);
    (best.0, out)
}

fn plan_one(
    plan: &mut MixPlan,
    j: usize,
    charts: &[Arc<PlayableChart>],
    analyses: &[TrackAnalysis],
    opts: &JoinSettings,
) {
    let (a, b) = (&analyses[j], &analyses[j + 1]);
    let full = opts.usage.segment_ms().is_none();
    let bpm_a = pick_bpm(if full { a.end_bpm } else { a.main_bpm }, a);
    let bpm_b = pick_bpm(if full { b.start_bpm } else { b.main_bpm }, b);
    let difference = (bpm_a - bpm_b).abs() / bpm_a.max(bpm_b).max(1.0);
    let mut transition = MixTransition { curve: opts.curve, ..MixTransition::default() };

    if opts.allow_blend
        && difference <= opts.blend_tolerance
        && a.steady_tempo
        && b.steady_tempo
        && try_blend(plan, j, charts, analyses, opts, bpm_a)
    {
        return;
    }
    let bar_ms = (240_000.0 / bpm_a.max(1.0)).round() as i64;
    let fade = opts.allow_fade && difference <= opts.fade_tolerance;
    let use_fade = fade || (!opts.allow_cut && opts.allow_fade);
    if use_fade {
        let prev_len = used_len(&plan.tracks[j], a);
        transition.kind = TransitionType::FadeOut;
        transition.overlap_ms =
            (2 * bar_ms).clamp(FADE_MIN_MS, FADE_MAX_MS).min(prev_len / 3).max(0);
    } else {
        transition.kind = TransitionType::Cut;
        transition.overlap_ms = 0;
    }
    transition.handoff_ms = 0;
    transition.gap_ms = 0;
    let (mut tp, mut tn) = (plan.tracks[j].clone(), plan.tracks[j + 1].clone());
    safe_ends(&mut tp, &mut tn, a, b);
    plan.tracks[j] = tp;
    plan.tracks[j + 1] = tn;
    plan.transitions[j] = transition;
}

fn pick_bpm(preferred: f64, a: &TrackAnalysis) -> f64 {
    [preferred, a.main_bpm, a.start_bpm].into_iter().find(|b| *b > 0.0).unwrap_or(120.0)
}

fn used_len(track: &MixTrack, a: &TrackAnalysis) -> i64 {
    track.resolved_out_ms(a.length_ms) - track.in_ms.max(0)
}

/// カット・フェード用に、前の曲を最後のノーツの次の小節線で止め、次の曲を最初のノーツの小節頭から始める。
/// 固定した区間は動かさない。
fn safe_ends(tp: &mut MixTrack, tn: &mut MixTrack, a: &TrackAnalysis, b: &TrackAnalysis) {
    if !tp.lock_range {
        let out = a.out_point_after_last_note(NO_BAR_TAIL_MS);
        let current = tp.out_ms.unwrap_or(i64::MAX);
        let out = out.min(current);
        tp.out_ms = (out < a.length_ms).then_some(out);
    }
    if !tn.lock_range {
        tn.in_ms = tn.in_ms.max(b.in_point_before_first_note());
    }
}

fn try_blend(
    plan: &mut MixPlan,
    j: usize,
    charts: &[Arc<PlayableChart>],
    analyses: &[TrackAnalysis],
    opts: &JoinSettings,
    bpm: f64,
) -> bool {
    let (a, b) = (&analyses[j], &analyses[j + 1]);
    let full = opts.usage.segment_ms().is_none();
    let bar_ms = (240_000.0 / bpm.max(1.0)).round() as i64;
    let mut bars = opts.blend_bars.max(2);
    loop {
        let overlap = bars as i64 * bar_ms;
        let (tp0, tn0) = (&plan.tracks[j], &plan.tracks[j + 1]);
        let fits = overlap <= MAX_OVERLAP_MS
            && (overlap as f64) <= MAX_BLEND_FRACTION * used_len(tp0, a) as f64
            && (overlap as f64) <= MAX_BLEND_FRACTION * used_len(tn0, b) as f64;
        if fits {
            for position in [opts.handoff_position, 0.5, 0.25, 0.75, 0.1] {
                let handoff = ((overlap as f64) * position.clamp(0.0, 1.0)).round() as i64;
                let (mut tp, mut tn) = (tp0.clone(), tn0.clone());
                if full {
                    if !tn.lock_range {
                        tn.in_ms = a_bar_before(b, b.first_note_ms - handoff);
                        // 次の曲の最初のノーツが、譜面交代位置より前に来てはいけない（叩けなくなる）
                        if tn.in_ms + handoff > b.first_note_ms {
                            continue;
                        }
                    }
                    if !tp.lock_range {
                        // 前の曲の譜面交代位置が最後のノーツの後になるように止める。
                        // 譜面の終わりを越えてもよい（その間は次の曲の頭だけが鳴る）
                        let want = a.last_note_ms + (overlap - handoff) + 1;
                        tp.out_ms = Some(a.bar_at_or_after(want).unwrap_or(want));
                    }
                }
                let transition = MixTransition {
                    kind: TransitionType::Blend,
                    curve: opts.curve,
                    overlap_ms: overlap,
                    handoff_ms: handoff,
                    gap_ms: 0,
                    locked: false,
                };
                if pair_ok(&tp, &tn, &transition, &charts[j], &charts[j + 1]) {
                    plan.tracks[j] = tp;
                    plan.tracks[j + 1] = tn;
                    plan.transitions[j] = transition;
                    return true;
                }
            }
        }
        if bars <= 2 {
            return false;
        }
        bars = (bars / 2).max(2);
    }
}

/// `ms` 以前で最後の小節線（0 以上）。小節線が無ければ `ms` そのもの。
fn a_bar_before(a: &TrackAnalysis, ms: i64) -> i64 {
    let ms = ms.max(0);
    a.bar_at_or_before(ms).unwrap_or(ms).max(0)
}

/// 2 曲だけの小さなセットで、つなぎが合成できるか。
fn pair_ok(
    tp: &MixTrack,
    tn: &MixTrack,
    transition: &MixTransition,
    prev: &PlayableChart,
    next: &PlayableChart,
) -> bool {
    let mut probe = MixPlan::new("probe", prev.metadata.key_modes.source().raw());
    probe.tracks = vec![tp.clone(), tn.clone()];
    probe.transitions = vec![transition.clone()];
    compile(&probe, &[prev.clone(), next.clone()]).is_ok()
}

/// 全体を合成して、残った問題のあるつなぎを安全なカットへ替え、それでも残るつなぎを返す。
fn settle(
    plan: &mut MixPlan,
    charts: &[Arc<PlayableChart>],
    analyses: &[TrackAnalysis],
    opts: &JoinSettings,
    plan_join: &[bool],
) -> Vec<usize> {
    let owned: Vec<PlayableChart> = charts.iter().map(|c| (**c).clone()).collect();
    let bad = |plan: &MixPlan| -> Vec<usize> {
        let Err(issues) = compile(plan, &owned) else {
            return Vec::new();
        };
        joins_of(&issues, plan.tracks.len())
    };
    let first = bad(plan);
    if first.is_empty() {
        return first;
    }
    for &j in &first {
        if j < plan_join.len() && plan_join[j] && !plan.transitions[j].locked {
            let (mut tp, mut tn) = (plan.tracks[j].clone(), plan.tracks[j + 1].clone());
            safe_ends(&mut tp, &mut tn, &analyses[j], &analyses[j + 1]);
            plan.tracks[j] = tp;
            plan.tracks[j + 1] = tn;
            plan.transitions[j] = MixTransition {
                kind: TransitionType::Cut,
                curve: opts.curve,
                overlap_ms: 0,
                handoff_ms: 0,
                gap_ms: 0,
                locked: false,
            };
        }
    }
    bad(plan)
}

/// 合成の問題から、関わるつなぎを求める。
fn joins_of(issues: &[Issue], tracks: usize) -> Vec<usize> {
    let mut joins = Vec::new();
    for issue in issues.iter().filter(|i| i.is_error()) {
        if let Some(j) = issue.join {
            joins.push(j);
        } else if matches!(
            issue.kind,
            IssueKind::LongNoteCrossesRange | IssueKind::LongNoteCrossesHandoff
        ) && let Some(t) = issue.track
        {
            if t > 0 {
                joins.push(t - 1);
            }
            if t + 1 < tracks {
                joins.push(t);
            }
        }
    }
    joins.sort_unstable();
    joins.dedup();
    joins
}
