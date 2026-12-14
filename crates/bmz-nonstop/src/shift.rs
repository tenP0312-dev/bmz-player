//! 全曲を一段易しい / 難しい差分に替える。
//!
//! 曲ごとに、同じフォルダ・同じ鍵盤モードの譜面のうち、今の譜面より難しさの軸が低い（高い）
//! 最も近いものへ替える。区間・音量補正・固定は引き継ぐ（[`crate::MixEditor::replace_chart`]）。
//! 替えられる差分が無い曲はそのまま。結果は新しいセットとして保存する想定で、保存名は呼び出し側が付ける。

use crate::difficulty::from_play_level;
use crate::edit::MixEditor;
use crate::generate::PoolSong;
use crate::plan::{MixPlan, MixTrack};

/// 軸がこれ以上離れていれば別の段とみなす。
const MIN_STEP: f64 = 0.01;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Easier,
    Harder,
}

#[derive(Debug, Clone)]
pub struct Shifted {
    pub plan: MixPlan,
    /// 替えた曲の数。
    pub changed: usize,
    /// 替えられる差分が無く、そのままの曲の数。
    pub unchanged: usize,
}

/// `siblings[i]` は曲 `i` と同じフォルダ・同じ鍵盤モードの譜面（曲自身を含んでよい）。
pub fn shift_difficulty(
    plan: &MixPlan,
    direction: Direction,
    siblings: &[Vec<PoolSong>],
) -> Shifted {
    let mut editor = MixEditor::new(plan.clone());
    let (mut changed, mut unchanged) = (0, 0);
    for (i, track) in plan.tracks.iter().enumerate() {
        let list = siblings.get(i).map(Vec::as_slice).unwrap_or(&[]);
        match pick(track, direction, list) {
            Some(replacement) => {
                let replaced = editor.replace_chart(i, replacement.to_track(), plan.key_mode);
                if matches!(replaced, Ok(true)) {
                    changed += 1;
                } else {
                    unchanged += 1;
                }
            }
            None => unchanged += 1,
        }
    }
    Shifted { plan: editor.into_plan(), changed, unchanged }
}

fn pick<'a>(track: &MixTrack, direction: Direction, list: &'a [PoolSong]) -> Option<&'a PoolSong> {
    let current = list
        .iter()
        .find(|s| s.sha256.eq_ignore_ascii_case(&track.sha256))
        .map_or_else(|| from_play_level(track.level), |s| s.difficulty);
    let others = list.iter().filter(|s| !s.sha256.eq_ignore_ascii_case(&track.sha256));
    match direction {
        Direction::Easier => others
            .filter(|s| s.difficulty < current - MIN_STEP)
            .max_by(|a, b| a.difficulty.total_cmp(&b.difficulty)),
        Direction::Harder => others
            .filter(|s| s.difficulty > current + MIN_STEP)
            .min_by(|a, b| a.difficulty.total_cmp(&b.difficulty)),
    }
}

#[cfg(test)]
mod tests {
    use bmz_core::lane::KeyMode;

    use super::*;
    use crate::testutil::sha;

    fn song(n: u8, difficulty: f64) -> PoolSong {
        PoolSong {
            sha256: sha(n),
            md5: String::new(),
            title: "S".into(),
            subtitle: String::new(),
            artist: "a".into(),
            genre: String::new(),
            path: None,
            folder: String::new(),
            key_mode: KeyMode::K7,
            bpm: 150.0,
            length_ms: 60_000,
            play_level: difficulty as i32,
            difficulty,
        }
    }

    fn plan_of(songs: &[&PoolSong]) -> MixPlan {
        let mut plan = MixPlan::new("set", KeyMode::K7);
        for s in songs {
            plan.tracks.push(s.to_track());
        }
        plan.normalize_transitions();
        plan
    }

    #[test]
    fn each_song_moves_to_the_nearest_lower_or_higher_chart() {
        let (n, h, a) = (song(1, 5.0), song(2, 8.0), song(3, 11.0));
        let lone = song(9, 7.0);
        let mut plan = plan_of(&[&h, &lone]);
        plan.tracks[0].in_ms = 3_000;
        plan.tracks[0].gain_db = -2.0;
        plan.tracks[0].lock_song = true;
        let siblings = vec![vec![n.clone(), h.clone(), a.clone()], vec![lone.clone()]];

        let easier = shift_difficulty(&plan, Direction::Easier, &siblings);
        assert_eq!((easier.changed, easier.unchanged), (1, 1));
        assert_eq!(easier.plan.tracks[0].sha256, sha(1));
        // 区間・音量・固定は引き継ぐ
        assert_eq!(easier.plan.tracks[0].in_ms, 3_000);
        assert_eq!(easier.plan.tracks[0].gain_db, -2.0);
        assert!(easier.plan.tracks[0].lock_song);
        assert_eq!(easier.plan.tracks[1].sha256, sha(9), "差分の無い曲はそのまま");

        let harder = shift_difficulty(&plan, Direction::Harder, &siblings);
        assert_eq!(harder.plan.tracks[0].sha256, sha(3));
    }

    #[test]
    fn the_hardest_and_easiest_charts_stay_and_equal_levels_are_skipped() {
        let (n, same, h) = (song(1, 5.0), song(2, 5.0), song(3, 8.0));
        let plan = plan_of(&[&n]);
        let siblings = vec![vec![n.clone(), same, h.clone()]];
        let easier = shift_difficulty(&plan, Direction::Easier, &siblings);
        assert_eq!((easier.changed, easier.unchanged), (0, 1));
        let harder = shift_difficulty(&plan, Direction::Harder, &siblings);
        assert_eq!(harder.plan.tracks[0].sha256, sha(3));
        let top = plan_of(&[&h]);
        assert_eq!(shift_difficulty(&top, Direction::Harder, &[vec![h]]).changed, 0);
    }
}
