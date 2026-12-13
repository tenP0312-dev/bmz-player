//! セット全体の結果を、曲ごとの内訳へ分ける。

use bmz_core::judge::Judge;
use serde::{Deserialize, Serialize};

use crate::plan::Layout;

/// 1曲分の判定の内訳。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackTally {
    /// 点数に数えた判定の数。
    pub notes: u32,
    pub pgreat: u32,
    pub great: u32,
    pub good: u32,
    pub bad: u32,
    pub poor: u32,
    /// 空打ち（ノーツのない所の打鍵）。点数・コンボには数えない。
    pub empty_poor: u32,
    /// この曲の中の最大コンボ。曲の頭でコンボは数え直す。
    pub max_combo: u32,
}

impl TrackTally {
    pub fn ex_score(&self) -> u32 {
        self.pgreat * 2 + self.great
    }

    /// 曲の中の最大 EX スコア（全ノーツ PGREAT）。
    pub fn max_ex_score(&self) -> u32 {
        self.notes * 2
    }

    /// EX スコアの割合（0〜1）。ノーツのない曲は 0。
    pub fn ex_rate(&self) -> f64 {
        if self.notes == 0 {
            0.0
        } else {
            f64::from(self.ex_score()) / f64::from(self.max_ex_score())
        }
    }
}

/// 点数に数えた判定を、鍵盤を持っていた曲ごとに数える。
///
/// `judgements` は `(セット時刻 ms, 判定)`。時刻は、見逃しが後から確定しても曲が変わらないよう、
/// 判定の時刻ではなくノーツの時刻を渡す。時刻の昇順でなくてもよい（コンボは時刻順に数える）。
pub fn tally_by_track(
    layout: &Layout,
    judgements: impl IntoIterator<Item = (i64, Judge)>,
) -> Vec<TrackTally> {
    let tracks = layout.start.len();
    let mut tallies = vec![TrackTally::default(); tracks];
    if tracks == 0 {
        return tallies;
    }
    let mut sorted: Vec<(i64, Judge)> = judgements.into_iter().collect();
    sorted.sort_by_key(|(time, _)| *time);
    let mut combos = vec![0_u32; tracks];
    for (time, judge) in sorted {
        let track = layout.owner_at(time).min(tracks - 1);
        let tally = &mut tallies[track];
        match judge {
            Judge::EmptyPoor => {
                tally.empty_poor += 1;
                continue;
            }
            Judge::PGreat => tally.pgreat += 1,
            Judge::Great => tally.great += 1,
            Judge::Good => tally.good += 1,
            Judge::Bad => tally.bad += 1,
            Judge::Poor => tally.poor += 1,
        }
        tally.notes += 1;
        if matches!(judge, Judge::PGreat | Judge::Great | Judge::Good) {
            combos[track] += 1;
            tally.max_combo = tally.max_combo.max(combos[track]);
        } else {
            combos[track] = 0;
        }
    }
    tallies
}

/// 曲ごとの内訳を足して、セット全体の数にする（`max_combo` は曲ごとの最大の最大値ではなく、
/// 呼び出し側が通しの値を持つので 0 のまま）。
pub fn sum(tallies: &[TrackTally]) -> TrackTally {
    let mut total = TrackTally::default();
    for t in tallies {
        total.notes += t.notes;
        total.pgreat += t.pgreat;
        total.great += t.great;
        total.good += t.good;
        total.bad += t.bad;
        total.poor += t.poor;
        total.empty_poor += t.empty_poor;
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Layout {
        // 曲0は 0〜10 秒、曲1は 10 秒から（10 秒で譜面交代）
        Layout {
            start: vec![0, 10_000],
            end: vec![10_000, 20_000],
            offset: vec![0, 10_000],
            handoff: vec![10_000],
        }
    }

    #[test]
    fn judgements_are_split_by_the_song_that_owned_the_lanes() {
        let tallies = tally_by_track(
            &layout(),
            [
                (1_000, Judge::PGreat),
                (2_000, Judge::Great),
                (9_999, Judge::Poor),
                (10_000, Judge::PGreat), // 交代位置ちょうどは次の曲
                (12_000, Judge::Bad),
                (13_000, Judge::EmptyPoor),
            ],
        );
        assert_eq!((tallies[0].pgreat, tallies[0].great, tallies[0].poor), (1, 1, 1));
        assert_eq!(tallies[0].notes, 3);
        assert_eq!((tallies[1].pgreat, tallies[1].bad, tallies[1].empty_poor), (1, 1, 1));
        assert_eq!(tallies[1].notes, 2);
        assert_eq!(tallies[0].ex_score(), 3);
        assert_eq!(tallies[0].max_ex_score(), 6);
        assert!((tallies[0].ex_rate() - 0.5).abs() < 1e-9);
        let total = sum(&tallies);
        assert_eq!((total.notes, total.ex_score()), (5, 5));
    }

    #[test]
    fn combos_restart_at_each_song_and_empty_poor_does_not_break_them() {
        let tallies = tally_by_track(
            &layout(),
            [
                (9_000, Judge::PGreat),
                (9_100, Judge::EmptyPoor),
                (9_200, Judge::Good),
                (9_300, Judge::Great), // 曲0: 3 コンボ
                (11_000, Judge::PGreat),
                (11_100, Judge::Bad),
                (11_200, Judge::PGreat), // 曲1: 1 コンボで途切れて 1
            ],
        );
        assert_eq!(tallies[0].max_combo, 3);
        assert_eq!(tallies[1].max_combo, 1);
    }

    #[test]
    fn unsorted_input_is_counted_in_time_order() {
        let tallies = tally_by_track(
            &layout(),
            [(3_000, Judge::PGreat), (1_000, Judge::PGreat), (2_000, Judge::Poor)],
        );
        assert_eq!(tallies[0].max_combo, 1);
        let empty = tally_by_track(&layout(), []);
        assert_eq!(empty.len(), 2);
        assert_eq!(empty[0].ex_rate(), 0.0);
    }
}
