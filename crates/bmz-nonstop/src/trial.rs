//! 試聴・試奏：セットの一部だけを、通しプレイと同じ合成・再生で確かめる。
//!
//! つなぎの前後だけ、またはある曲から最後までを切り出した小さなセットを作る。
//! 切り出したセットは本番と同じ [`crate::compile`] を通すので、音のつながり・譜面の交代・
//! 音量カーブは本番と同じになる。記録は保存しない（[`is_trial`]）。

use crate::overview::{ChartOverview, LongSpan};
use crate::plan::{MAX_OVERLAP_MS, MixPlan, MixTrack, TransitionType};

/// 切り出したセットの `origin`。記録を保存しない目印にもなる。
pub const TRIAL_ORIGIN: &str = "trial";
/// 切り出したセットの保存名（保存はしない）。
pub const TRIAL_ID: &str = "trial";
/// つなぎの前の曲を、重なり（または終わり）の何 ms 前から鳴らすか。
pub const LEAD_MS: i64 = 12_000;
/// つなぎのあとの曲を、重なりが終わってから何 ms 後まで鳴らすか。
pub const TAIL_MS: i64 = 12_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TrialError {
    #[error("join {0} does not exist")]
    NoSuchJoin(usize),
    #[error("song {0} does not exist")]
    NoSuchSong(usize),
}

/// 試聴・試奏のために切り出したセットか。記録を保存しない。
pub fn is_trial(plan: &MixPlan) -> bool {
    plan.origin == TRIAL_ORIGIN
}

fn base(plan: &MixPlan) -> MixPlan {
    let mut out = MixPlan::new(TRIAL_ID, plan.key_mode);
    out.name = plan.name.clone();
    out.judge = plan.judge;
    out.total_scale = plan.total_scale;
    out.no_bga = plan.no_bga;
    out.origin = TRIAL_ORIGIN.to_string();
    out
}

fn plain(track: &MixTrack) -> MixTrack {
    MixTrack { lock_song: false, lock_range: false, path: None, ..track.clone() }
}

/// 区間の開始をロングノーツの外へ寄せる（始点と終点の間にあるときは始点へ）。
fn free_start(spans: &[LongSpan], mut ms: i64) -> i64 {
    loop {
        let Some(span) = spans.iter().find(|s| s.start_ms < ms && ms <= s.end_ms) else {
            return ms;
        };
        ms = span.start_ms;
    }
}

/// 区間の終了をロングノーツの外へ寄せる（始点と終点の間にあるときは終点へ）。
fn free_end(spans: &[LongSpan], mut ms: i64) -> i64 {
    loop {
        let Some(span) = spans.iter().find(|s| s.start_ms <= ms && ms < s.end_ms) else {
            return ms;
        };
        ms = span.end_ms;
    }
}

/// つなぎ `join` の前後だけを切り出す。前の曲は重なり（なければ終わり）の手前から、
/// 次の曲は重なりが終わった少し先までを使う。区間の端はロングノーツを切らない位置へ寄せる。
///
/// `prev` / `next` は、前後の曲の概観（ロングノーツの位置と譜面の長さを使う）。
pub fn join_trial(
    plan: &MixPlan,
    join: usize,
    prev: &ChartOverview,
    next: &ChartOverview,
) -> Result<MixPlan, TrialError> {
    let transitions = plan.effective_transitions();
    let transition = transitions.get(join).ok_or(TrialError::NoSuchJoin(join))?;
    let (p, n) = (&plan.tracks[join], &plan.tracks[join + 1]);
    let overlap = if transition.kind == TransitionType::Blend {
        transition.overlap_ms.clamp(0, MAX_OVERLAP_MS)
    } else {
        0
    };
    let fade_in = match transition.kind {
        TransitionType::FadeIn => transition.overlap_ms.clamp(0, MAX_OVERLAP_MS),
        _ => 0,
    };

    let prev_end = prev.length_ms + 1;
    let p_out = p.resolved_out_ms(prev_end);
    let p_in = free_start(&prev.long_notes, p_out - overlap - LEAD_MS).max(p.in_ms);

    let next_end = next.length_ms + 1;
    let n_out_full = n.resolved_out_ms(next_end);
    let wanted = n.in_ms + overlap.max(fade_in) + TAIL_MS;
    let n_out = free_end(&next.long_notes, wanted);
    let n_out_ms = (n_out < n_out_full).then_some(n_out.max(n.in_ms + 1));

    let mut out = base(plan);
    let mut first = plain(p);
    first.in_ms = p_in;
    first.out_ms = Some(p_out);
    let mut second = plain(n);
    second.out_ms = n_out_ms.or(n.out_ms);
    out.tracks = vec![first, second];
    out.transitions = vec![crate::plan::MixTransition { locked: false, ..transition.clone() }];
    Ok(out)
}

/// 曲 `from` から最後までを切り出す（つなぎ・区間・音量はそのまま）。
pub fn from_song_trial(plan: &MixPlan, from: usize) -> Result<MixPlan, TrialError> {
    if from >= plan.tracks.len() {
        return Err(TrialError::NoSuchSong(from));
    }
    let transitions = plan.effective_transitions();
    let mut out = base(plan);
    out.tracks = plan.tracks[from..].iter().map(plain).collect();
    out.transitions = transitions[from..]
        .iter()
        .map(|t| crate::plan::MixTransition { locked: false, ..t.clone() })
        .collect();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use bmz_core::lane::Lane;

    use super::*;
    use crate::compile::compile;
    use crate::testutil::{Chart, plan_for};

    fn overview(chart: &Chart) -> ChartOverview {
        ChartOverview::build(&chart.build(), 250)
    }

    /// 60 秒の曲 2 つ。1 曲目の終わり際（50〜52 秒）にロングノーツがある。
    fn pair() -> (Chart, Chart, MixPlan) {
        let mut a = Chart::new(1, 120.0);
        let mut b = Chart::new(2, 120.0);
        for i in 0..60 {
            a = a.tap(Lane::Key1, i * 1000);
            b = b.tap(Lane::Key2, i * 1000);
        }
        a = a.long(Lane::Key3, 30_000, 31_500).long(Lane::Key4, 40_500, 42_000);
        b = b.long(Lane::Key5, 15_000, 16_500);
        let mut plan = plan_for(&[&a, &b]);
        plan.tracks[0].out_ms = Some(60_000);
        plan.tracks[1].out_ms = Some(60_000);
        plan.transitions[0].overlap_ms = 8_000;
        plan.transitions[0].handoff_ms = 8_000;
        (a, b, plan)
    }

    #[test]
    fn a_join_trial_keeps_only_the_neighbourhood_and_compiles_like_the_real_thing() {
        let (a, b, plan) = pair();
        let trial = join_trial(&plan, 0, &overview(&a), &overview(&b)).unwrap();
        assert!(is_trial(&trial) && !is_trial(&plan));
        assert_eq!(trial.tracks.len(), 2);
        assert_eq!(trial.transitions.len(), 1);
        // 前の曲: 60 - 8 - 12 = 40 秒から。ロングノーツ 40.5〜42 の手前なので、そのまま 40 秒
        assert_eq!((trial.tracks[0].in_ms, trial.tracks[0].out_ms), (40_000, Some(60_000)));
        // 次の曲: 頭から 8 + 12 = 20 秒まで。ロングノーツ 15〜16.5 の外
        assert_eq!((trial.tracks[1].in_ms, trial.tracks[1].out_ms), (0, Some(20_000)));
        assert_eq!(trial.transitions[0], plan.transitions[0]);
        assert!(trial.validate().is_empty(), "{:?}", trial.validate());
        let mix = compile(&trial, &[a.build(), b.build()]).expect("the trial compiles");
        assert!(mix.warnings.is_empty());
        // 本番より短い
        let full = compile(&plan, &[a.build(), b.build()]).unwrap();
        assert!(mix.layout.total_ms() < full.layout.total_ms() / 2);
    }

    #[test]
    fn the_cut_edges_move_out_of_long_notes() {
        let (a, b, mut plan) = pair();
        // 前の曲の開始が 41 秒 → ロングノーツ 40.5〜42 の中。始点（40.5 秒）へ寄る
        plan.transitions[0].overlap_ms = 7_000;
        plan.transitions[0].handoff_ms = 7_000;
        let trial = join_trial(&plan, 0, &overview(&a), &overview(&b)).unwrap();
        assert_eq!(trial.tracks[0].in_ms, 40_500);
        // 次の曲の終わりが 19 秒 → 15〜16.5 の外。逆に 16 秒ならロングノーツの終点 16.5 秒へ寄る
        let mut spans = overview(&b);
        spans.long_notes = vec![LongSpan { start_ms: 18_000, end_ms: 21_000 }];
        let trial = join_trial(&plan, 0, &overview(&a), &spans).unwrap();
        assert_eq!(trial.tracks[1].out_ms, Some(21_000));
        assert!(compile(&trial, &[a.build(), b.build()]).is_ok());
    }

    #[test]
    fn every_overlap_and_kind_produces_a_playable_trial() {
        let (a, b, plan) = pair();
        for kind in [
            TransitionType::Blend,
            TransitionType::Cut,
            TransitionType::FadeOut,
            TransitionType::FadeIn,
        ] {
            for overlap in [0, 500, 3_000, 8_000, 20_000] {
                let mut plan = plan.clone();
                plan.transitions[0].kind = kind;
                plan.transitions[0].overlap_ms = overlap;
                plan.transitions[0].handoff_ms = overlap / 2;
                // 本番として遊べないつなぎ（ロングノーツをまたぐなど）は切り出しの対象外
                if compile(&plan, &[a.build(), b.build()]).is_err() {
                    continue;
                }
                let trial = join_trial(&plan, 0, &overview(&a), &overview(&b)).unwrap();
                let result = compile(&trial, &[a.build(), b.build()]);
                assert!(result.is_ok(), "{kind:?} overlap {overlap}: {:?}", result.err());
            }
        }
    }

    #[test]
    fn a_short_song_is_not_trimmed_below_its_own_range() {
        let (a, b, mut plan) = pair();
        plan.tracks[0].in_ms = 55_000;
        plan.tracks[0].out_ms = Some(60_000);
        let trial = join_trial(&plan, 0, &overview(&a), &overview(&b)).unwrap();
        assert_eq!(trial.tracks[0].in_ms, 55_000, "never starts before the song's own start");
        // 次の曲の終了が元の終了より後なら、元のまま
        plan.tracks[1].out_ms = Some(10_000);
        let trial = join_trial(&plan, 0, &overview(&a), &overview(&b)).unwrap();
        assert_eq!(trial.tracks[1].out_ms, Some(10_000));
        assert!(compile(&trial, &[a.build(), b.build()]).is_ok());
    }

    #[test]
    fn from_a_song_to_the_end_keeps_ranges_joins_and_settings() {
        let (_, _, mut plan) = pair();
        plan.judge = crate::plan::JudgeRule::Hard;
        plan.total_scale = 1.5;
        plan.no_bga = true;
        plan.tracks[1].gain_db = -3.0;
        plan.tracks[1].lock_range = true;
        plan.tracks[0].path = Some("/x/a.bms".into());
        let all = from_song_trial(&plan, 0).unwrap();
        assert_eq!(all.tracks.len(), 2);
        assert!(all.tracks.iter().all(|t| !t.lock_song && !t.lock_range && t.path.is_none()));
        assert_eq!(all.tracks[1].gain_db, -3.0);
        assert_eq!((all.judge, all.total_scale, all.no_bga), (plan.judge, 1.5, true));
        assert!(is_trial(&all));
        let last = from_song_trial(&plan, 1).unwrap();
        assert_eq!(last.tracks.len(), 1);
        assert!(last.transitions.is_empty());
        assert!(last.validate().is_empty());
        // 内容が違うので、本番とは別の識別（記録も混ざらない）
        assert_ne!(all.identity_hash(), plan.identity_hash() + "x");
    }

    #[test]
    fn missing_joins_and_songs_are_reported() {
        let (a, b, plan) = pair();
        assert_eq!(
            join_trial(&plan, 1, &overview(&a), &overview(&b)),
            Err(TrialError::NoSuchJoin(1))
        );
        assert_eq!(from_song_trial(&plan, 2), Err(TrialError::NoSuchSong(2)));
    }
}
