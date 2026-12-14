//! 別の差分に替える候補。
//!
//! 同じフォルダにある、同じ鍵盤モードの別の譜面。ライブラリから集めた譜面の一覧を
//! 渡し、候補だけを選ぶ（ライブラリの検索は呼び出し側）。

use bmz_core::lane::KeyMode;

use crate::plan::MixTrack;

#[derive(Debug, Clone, PartialEq)]
pub struct ChartCandidate {
    pub sha256: String,
    pub md5: String,
    /// 譜面が入っているフォルダ。同じ曲の差分は同じ値になる。
    pub folder: String,
    pub key_mode: KeyMode,
    pub title: String,
    pub subtitle: String,
    pub artist: String,
    pub genre: String,
    /// 差分の名前（`#DIFFICULTY` や譜面ファイル名など）。
    pub difficulty_name: String,
    pub level: i32,
    pub bpm: f64,
    pub path: Option<String>,
}

impl ChartCandidate {
    /// セットの曲にする（区間・音量は既定）。
    pub fn to_track(&self) -> MixTrack {
        let mut track = MixTrack::new(self.sha256.to_ascii_lowercase());
        track.md5 = self.md5.clone();
        track.title = self.title.clone();
        track.subtitle = self.subtitle.clone();
        track.artist = self.artist.clone();
        track.genre = self.genre.clone();
        track.bpm = self.bpm;
        track.level = self.level;
        track.path = self.path.clone();
        track
    }
}

/// `current` と同じフォルダ・同じ鍵盤モードで、別の譜面。レベルの低い順、同じなら
/// 差分の名前の順。
pub fn alternates<'a>(
    current: &ChartCandidate,
    all: &'a [ChartCandidate],
) -> Vec<&'a ChartCandidate> {
    let mut found: Vec<&ChartCandidate> = all
        .iter()
        .filter(|c| {
            c.folder == current.folder
                && c.key_mode == current.key_mode
                && !c.sha256.eq_ignore_ascii_case(&current.sha256)
        })
        .collect();
    found.sort_by(|a, b| {
        a.level
            .cmp(&b.level)
            .then_with(|| a.difficulty_name.cmp(&b.difficulty_name))
            .then_with(|| a.sha256.cmp(&b.sha256))
    });
    found.dedup_by(|a, b| a.sha256.eq_ignore_ascii_case(&b.sha256));
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::sha;

    fn chart(n: u8, folder: &str, key_mode: KeyMode, level: i32, diff: &str) -> ChartCandidate {
        ChartCandidate {
            sha256: sha(n),
            md5: String::new(),
            folder: folder.into(),
            key_mode,
            title: "Song".into(),
            subtitle: format!("[{diff}]"),
            artist: "A".into(),
            genre: "G".into(),
            difficulty_name: diff.into(),
            level,
            bpm: 150.0,
            path: Some(format!("/songs/{folder}/{diff}.bms")),
        }
    }

    #[test]
    fn only_same_folder_same_key_mode_other_charts_are_offered_lowest_level_first() {
        let current = chart(1, "a", KeyMode::K7, 10, "ANOTHER");
        let all = vec![
            current.clone(),
            chart(2, "a", KeyMode::K7, 12, "LEGGENDARIA"),
            chart(3, "a", KeyMode::K7, 5, "NORMAL"),
            chart(4, "a", KeyMode::K5, 3, "5K"),
            chart(5, "b", KeyMode::K7, 10, "other song"),
            chart(6, "a", KeyMode::K7, 5, "BEGINNER"),
        ];
        let names: Vec<_> =
            alternates(&current, &all).iter().map(|c| c.difficulty_name.as_str()).collect();
        assert_eq!(names, ["BEGINNER", "NORMAL", "LEGGENDARIA"]);
    }

    #[test]
    fn the_same_chart_listed_twice_is_offered_once() {
        let current = chart(1, "a", KeyMode::K7, 10, "A");
        let all = vec![
            current.clone(),
            chart(2, "a", KeyMode::K7, 7, "B"),
            chart(2, "a", KeyMode::K7, 7, "B"),
        ];
        assert_eq!(alternates(&current, &all).len(), 1);
        assert!(alternates(&current, &[]).is_empty());
    }

    #[test]
    fn a_candidate_becomes_a_default_track() {
        let c = chart(9, "a", KeyMode::K7, 8, "HYPER");
        let track = c.to_track();
        assert_eq!(track.sha256, sha(9));
        assert_eq!((track.in_ms, track.out_ms, track.gain_db), (0, None, 0.0));
        assert_eq!(track.level, 8);
        assert_eq!(track.path.as_deref(), Some("/songs/a/HYPER.bms"));
    }
}
