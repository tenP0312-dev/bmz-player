//! 「同じ曲」の判定。
//!
//! 1 つのセットに入れる同じ曲は 1 譜面だけにする（[ANOTHER] と [HYPER] を両方入れない）。
//! 同じフォルダにある譜面、または曲名とアーティストが同じ譜面（`[ANOTHER]` などの表記や、
//! 譜面作者の表記を除いて比べる）を同じ曲とみなす。

use std::collections::HashSet;

use unicode_normalization::UnicodeNormalization;

use crate::plan::MixTrack;

const OPENERS: [char; 6] = ['[', '(', '【', '<', '「', '『'];
const CLOSERS: [char; 6] = [']', ')', '】', '>', '」', '』'];

/// 曲名から、譜面を指す飾り（`[ANOTHER]`・`(7keys)`・`【SP】`・`-INSANE-`・`~LN~`）を除いた形。
/// 飾りだけの曲名は、そのまま（空白だけ詰めて）返す。
pub fn normalize_title(title: &str) -> String {
    let raw: String = title.nfkc().collect::<String>().to_lowercase();
    let without_brackets = strip_brackets(&raw);
    let without_tail = strip_trailing_decoration(&without_brackets);
    let key = collapse_symbols(&without_tail);
    if key.is_empty() { collapse_whitespace(&raw) } else { key }
}

/// アーティストから、譜面作者などの付記（`/ obj:...`・`譜面 ...`）を除いた形。
pub fn normalize_artist(artist: &str) -> String {
    let lowered: String = artist.nfkc().collect::<String>().to_lowercase();
    let cut = ["/", "obj.", "obj:", "obj ", "譜面"]
        .iter()
        .filter_map(|marker| lowered.find(marker))
        .min()
        .unwrap_or(lowered.len());
    collapse_symbols(&lowered[..cut])
}

/// 曲名とアーティストの鍵。
pub fn song_key(title: &str, artist: &str) -> String {
    format!("{}|{}", normalize_title(title), normalize_artist(artist))
}

fn strip_brackets(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if OPENERS.contains(&c) {
            let rest = &text[i + c.len_utf8()..];
            if let Some(close) = rest.find(CLOSERS) {
                // 閉じ括弧の手前までを読み飛ばす
                let skip_to = i + c.len_utf8() + close;
                while chars.peek().is_some_and(|(j, _)| *j <= skip_to) {
                    chars.next();
                }
                out.push(' ');
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// 末尾の ` -XXX-` / ` ~XXX~` を除く。
fn strip_trailing_decoration(text: &str) -> String {
    let trimmed = text.trim_end();
    for marks in [&['-'][..], &['~', '〜', '～'][..]] {
        let Some(last) = trimmed.chars().last().filter(|c| marks.contains(c)) else {
            continue;
        };
        let body = &trimmed[..trimmed.len() - last.len_utf8()];
        let Some(open) = body.rfind(marks) else {
            continue;
        };
        let open_len = body[open..].chars().next().map_or(1, char::len_utf8);
        let inner = &body[open + open_len..];
        let before = &body[..open];
        if !inner.is_empty() && before.ends_with(char::is_whitespace) {
            return before.to_string();
        }
    }
    trimmed.to_string()
}

fn collapse_symbols(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending = false;
    for c in text.chars() {
        if c.is_alphanumeric() {
            if pending && !out.is_empty() {
                out.push(' ');
            }
            pending = false;
            out.push(c);
        } else {
            pending = true;
        }
    }
    out
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 譜面ファイルの置かれたフォルダ（同じ曲の差分は同じ値）。場所が分からないときは空。
/// 書庫の中の譜面（`pack.zip!/dir/a.bms`）は、書庫の中のフォルダまで。
pub fn folder_key(path: &str) -> String {
    let normalized = path.trim().replace('\\', "/");
    match normalized.rfind('/') {
        Some(slash) if slash > 0 => normalized[..slash].to_lowercase(),
        _ => String::new(),
    }
}

/// 同じ曲かどうかを調べるための、譜面の情報。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongIdentity {
    pub title: String,
    pub artist: String,
    /// 譜面のあるフォルダ。分からないときは空。
    pub folder: String,
}

impl SongIdentity {
    pub fn new(title: &str, artist: &str, path: Option<&str>) -> Self {
        Self {
            title: title.to_string(),
            artist: artist.to_string(),
            folder: path.map(folder_key).unwrap_or_default(),
        }
    }

    pub fn from_track(track: &MixTrack) -> Self {
        Self::new(&track.title, &track.artist, track.path.as_deref())
    }

    /// 同じ曲の目印。曲名とアーティストが両方空のときは曲名では比べない
    /// （何も分からない譜面どうしを同じ曲にしない）。
    pub fn keys(&self) -> Vec<String> {
        let mut keys = Vec::with_capacity(2);
        let title = normalize_title(&self.title);
        let artist = normalize_artist(&self.artist);
        if !(title.is_empty() && artist.is_empty()) {
            keys.push(format!("t:{title}|{artist}"));
        }
        if !self.folder.is_empty() {
            keys.push(format!("f:{}", self.folder));
        }
        keys
    }

    pub fn is_same_song(&self, other: &Self) -> bool {
        let mine = self.keys();
        other.keys().iter().any(|k| mine.contains(k))
    }
}

/// セットに入れた曲の目印の集まり。同じ曲を 2 つ入れないために使う。
#[derive(Debug, Clone, Default)]
pub struct SongSet {
    keys: HashSet<String>,
}

impl SongSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_tracks<'a>(tracks: impl IntoIterator<Item = &'a MixTrack>) -> Self {
        let mut set = Self::new();
        for track in tracks {
            set.insert(&SongIdentity::from_track(track));
        }
        set
    }

    pub fn contains(&self, song: &SongIdentity) -> bool {
        song.keys().iter().any(|k| self.keys.contains(k))
    }

    pub fn insert(&mut self, song: &SongIdentity) {
        self.keys.extend(song.keys());
    }

    /// 同じ曲が無ければ入れて `true`。
    pub fn try_insert(&mut self, song: &SongIdentity) -> bool {
        if self.contains(song) {
            false
        } else {
            self.insert(song);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_decorations_are_not_part_of_the_song_name() {
        for title in [
            "Cosmic Dance",
            "Cosmic Dance [ANOTHER]",
            "COSMIC DANCE (7keys)",
            "Cosmic Dance 【SP】",
            "Cosmic Dance <HARD>",
            "Cosmic Dance -INSANE-",
            "Cosmic Dance ~LN~",
            "Ｃｏｓｍｉｃ　Ｄａｎｃｅ［ＡＮＯＴＨＥＲ］",
        ] {
            assert_eq!(normalize_title(title), "cosmic dance", "{title}");
        }
    }

    #[test]
    fn a_hyphen_inside_the_title_is_kept() {
        assert_eq!(normalize_title("X-Ray"), "x ray");
        assert_eq!(normalize_title("Song - Remix"), "song remix");
        assert_ne!(normalize_title("Song A"), normalize_title("Song B"));
    }

    #[test]
    fn a_title_that_is_only_decoration_keeps_it() {
        assert_eq!(normalize_title("[ANOTHER]"), "[another]");
        assert_eq!(normalize_title(""), "");
    }

    #[test]
    fn unclosed_bracket_is_kept() {
        assert_eq!(normalize_title("Song [Another"), "song another");
    }

    #[test]
    fn artist_drops_chart_credits() {
        assert_eq!(normalize_artist("DJ Foo / obj:Bar"), "dj foo");
        assert_eq!(normalize_artist("DJ Foo obj. Bar"), "dj foo");
        assert_eq!(normalize_artist("DJ Foo 譜面:Bar"), "dj foo");
        assert_eq!(normalize_artist("DJ Foo"), "dj foo");
    }

    #[test]
    fn same_title_and_artist_is_the_same_song_even_in_different_folders() {
        let a = SongIdentity::new("Cosmic Dance [NORMAL]", "DJ Foo", Some("/songs/a/n.bms"));
        let b =
            SongIdentity::new("Cosmic Dance [ANOTHER]", "DJ Foo / obj:Bar", Some("/songs/b/a.bms"));
        assert!(a.is_same_song(&b));
        let other_artist =
            SongIdentity::new("Cosmic Dance", "Someone Else", Some("/songs/c/x.bms"));
        assert!(!a.is_same_song(&other_artist));
    }

    #[test]
    fn same_folder_is_the_same_song_even_with_different_titles() {
        let a = SongIdentity::new("Intro", "x", Some("C:\\songs\\pack\\a.bms"));
        let b = SongIdentity::new("Main", "y", Some("c:/SONGS/pack/b.bms"));
        assert!(a.is_same_song(&b));
        assert!(!a.is_same_song(&SongIdentity::new("Main", "y", Some("c:/songs/other/b.bms"))));
    }

    #[test]
    fn unknown_charts_are_not_all_the_same_song() {
        let a = SongIdentity::new("", "", None);
        let b = SongIdentity::new("", "", None);
        assert!(a.keys().is_empty());
        assert!(!a.is_same_song(&b));
        // 場所だけ分かるときは場所で比べる
        let c = SongIdentity::new("", "", Some("/s/p/a.bms"));
        let d = SongIdentity::new("", "", Some("/s/p/b.bms"));
        assert!(c.is_same_song(&d));
    }

    #[test]
    fn archive_entries_compare_by_their_folder_inside_the_archive() {
        assert_eq!(folder_key("pack.zip!/Song/a.bms"), "pack.zip!/song");
        assert_eq!(folder_key("a.bms"), "");
        assert_ne!(folder_key("pack.zip!/A/a.bms"), folder_key("pack.zip!/B/a.bms"));
    }

    #[test]
    fn song_set_admits_one_chart_per_song() {
        let mut set = SongSet::new();
        let a = SongIdentity::new("Cosmic Dance [NORMAL]", "DJ Foo", Some("/s/a/n.bms"));
        let another = SongIdentity::new("Cosmic Dance [ANOTHER]", "DJ Foo", Some("/s/a/a.bms"));
        let other = SongIdentity::new("Moon", "DJ Bar", Some("/s/b/m.bms"));
        assert!(set.try_insert(&a));
        assert!(!set.try_insert(&another));
        assert!(set.try_insert(&other));
        assert!(set.contains(&another));
    }

    #[test]
    fn song_set_from_tracks_uses_title_artist_and_path() {
        let mut t = MixTrack::new("aa".repeat(32));
        t.title = "Cosmic Dance".into();
        t.artist = "DJ Foo".into();
        t.path = Some("/s/a/a.bms".into());
        let set = SongSet::from_tracks([&t]);
        assert!(set.contains(&SongIdentity::new("Cosmic Dance [HYPER]", "DJ Foo", None)));
        assert!(set.contains(&SongIdentity::new("Zzz", "Qqq", Some("/s/a/other.bms"))));
        assert!(!set.contains(&SongIdentity::new("Zzz", "Qqq", Some("/s/b/other.bms"))));
    }
}
