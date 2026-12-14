//! おまかせ生成のジャンルの扱い。
//!
//! BMS の `#GENRE` は自由な文字列（`Drum'n'Bass`・`DnB`・`ドラムンベース`）なので、
//! 表記ゆれをキーワードで「系統」にまとめて比べる。1 つのジャンルが複数の系統に入ることがある
//! （`Techno Pop`）。条件は「同じジャンルだけ」「近いジャンルも」の 2 段で、足りないときに
//! 広げる段階（[`Match`]）を呼び出し側が選ぶ。

use unicode_normalization::UnicodeNormalization;

/// これより短い ASCII のキーワードは、単語として一致したときだけ当てる（`pop` は `popcorn` ではない）。
const WORD_MATCH_BELOW: usize = 5;

/// 比べるための正規化: 全角・半角をそろえ、小文字にし、記号を空白にして詰める。
pub fn normalize_genre(genre: &str) -> String {
    let lowered: String = genre.nfkc().collect::<String>().to_lowercase();
    let mut out = String::with_capacity(lowered.len());
    let mut pending_space = false;
    for c in lowered.chars() {
        if c.is_alphanumeric() {
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
            out.push(c);
        } else {
            pending_space = true;
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GenreFamily {
    Trance,
    Techno,
    Hardcore,
    DrumNBass,
    House,
    Artcore,
    Eurobeat,
    JCore,
    Breakcore,
    Dubstep,
    Electronica,
    Pop,
    Rock,
    HipHop,
    JazzFunk,
    Classical,
    Ambient,
    World,
}

/// 近い系統のまとまり。同じまとまりの系統どうしは「近いジャンル」とみなす。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Dance,
    Band,
    Acoustic,
}

impl GenreFamily {
    pub const ALL: [GenreFamily; 18] = [
        Self::Trance,
        Self::Techno,
        Self::Hardcore,
        Self::DrumNBass,
        Self::House,
        Self::Artcore,
        Self::Eurobeat,
        Self::JCore,
        Self::Breakcore,
        Self::Dubstep,
        Self::Electronica,
        Self::Pop,
        Self::Rock,
        Self::HipHop,
        Self::JazzFunk,
        Self::Classical,
        Self::Ambient,
        Self::World,
    ];

    /// 保存・文言の鍵に使う名前。
    pub const fn id(self) -> &'static str {
        match self {
            Self::Trance => "trance",
            Self::Techno => "techno",
            Self::Hardcore => "hardcore",
            Self::DrumNBass => "drum_n_bass",
            Self::House => "house",
            Self::Artcore => "artcore",
            Self::Eurobeat => "eurobeat",
            Self::JCore => "j_core",
            Self::Breakcore => "breakcore",
            Self::Dubstep => "dubstep",
            Self::Electronica => "electronica",
            Self::Pop => "pop",
            Self::Rock => "rock",
            Self::HipHop => "hip_hop",
            Self::JazzFunk => "jazz_funk",
            Self::Classical => "classical",
            Self::Ambient => "ambient",
            Self::World => "world",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.id() == id)
    }

    fn group(self) -> Group {
        match self {
            Self::Trance
            | Self::Techno
            | Self::Hardcore
            | Self::DrumNBass
            | Self::House
            | Self::Artcore
            | Self::Eurobeat
            | Self::JCore
            | Self::Breakcore
            | Self::Dubstep
            | Self::Electronica => Group::Dance,
            Self::Pop | Self::Rock | Self::HipHop => Group::Band,
            Self::JazzFunk | Self::Classical | Self::Ambient | Self::World => Group::Acoustic,
        }
    }

    /// 表記のキーワード（正規化前）。
    fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::Trance => &["trance", "psytrance", "psy", "goa", "uplifting", "トランス"],
            Self::Techno => &["techno", "minimal", "acid", "テクノ"],
            Self::Hardcore => &[
                "hardcore",
                "gabber",
                "gabba",
                "speedcore",
                "frenchcore",
                "terrorcore",
                "splittercore",
                "extratone",
                "hardstyle",
                "hard dance",
                "uk hard",
                "ハードコア",
                "ガバ",
                "スピードコア",
                "ハードスタイル",
            ],
            Self::DrumNBass => &[
                "drumnbass",
                "drumandbass",
                "drumsandbass",
                "drum bass",
                "dnb",
                "d b",
                "jungle",
                "neurofunk",
                "liquid funk",
                "ドラムンベース",
                "ドラム ン ベース",
                "ジャングル",
            ],
            Self::House => &["house", "garage", "2 step", "ハウス"],
            Self::Artcore => &["artcore", "art core", "アートコア"],
            Self::Eurobeat => {
                &["eurobeat", "euro beat", "italo", "para para", "ユーロビート", "ユーロ"]
            }
            Self::JCore => &["jcore", "j core", "jコア"],
            Self::Breakcore => &[
                "breakcore",
                "breakbeat",
                "breaks",
                "big beat",
                "amen",
                "ブレイクコア",
                "ブレイクビーツ",
            ],
            Self::Dubstep => &[
                "dubstep",
                "brostep",
                "riddim",
                "future bass",
                "bass music",
                "trap",
                "ダブステップ",
                "フューチャーベース",
            ],
            Self::Electronica => &[
                "electronica",
                "idm",
                "glitch",
                "chiptune",
                "chip tune",
                "8bit",
                "エレクトロニカ",
                "チップチューン",
            ],
            Self::Pop => {
                &["pop", "jpop", "kpop", "anison", "idol", "ポップ", "アニソン", "アイドル", "歌謡"]
            }
            Self::Rock => &["rock", "metal", "punk", "jrock", "ロック", "メタル", "パンク"],
            Self::HipHop => &["hiphop", "rap", "ヒップホップ", "ラップ"],
            Self::JazzFunk => {
                &["jazz", "fusion", "funk", "soul", "ジャズ", "フュージョン", "ファンク", "ソウル"]
            }
            Self::Classical => &[
                "classic",
                "classical",
                "orchestra",
                "orchestral",
                "symphonic",
                "baroque",
                "piano",
                "クラシック",
                "オーケストラ",
                "ピアノ",
                "バロック",
            ],
            Self::Ambient => {
                &["ambient", "chill", "lo fi", "lofi", "downtempo", "アンビエント", "チル"]
            }
            Self::World => &[
                "world",
                "ethnic",
                "celtic",
                "latin",
                "和風",
                "和楽",
                "民族",
                "ケルト",
                "ワールド",
                "エスニック",
            ],
        }
    }

    /// `#GENRE` がこの系統に入るか。
    pub fn matches(self, genre: &str) -> bool {
        let normalized = normalize_genre(genre);
        if normalized.is_empty() {
            return false;
        }
        let padded = format!(" {normalized} ");
        let squashed = normalized.replace(' ', "");
        self.keywords().iter().any(|raw| {
            let keyword = normalize_genre(raw);
            if keyword.is_empty() {
                return false;
            }
            let key_squashed = keyword.replace(' ', "");
            if !keyword.is_ascii() {
                return normalized.contains(&keyword) || squashed.contains(&key_squashed);
            }
            let short = key_squashed.len() < WORD_MATCH_BELOW
                || (keyword.contains(' ') && key_squashed.len() < WORD_MATCH_BELOW + 2);
            if short {
                padded.contains(&format!(" {keyword} "))
            } else {
                squashed.contains(&key_squashed)
            }
        })
    }

    /// `#GENRE` が入る系統（複数ありうる。どれにも入らなければ空）。
    pub fn of(genre: &str) -> Vec<GenreFamily> {
        Self::ALL.into_iter().filter(|f| f.matches(genre)).collect()
    }
}

/// ジャンルの条件に対する、曲のジャンルの当てはまり方。小さいほど近い。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Match {
    /// 同じジャンル（表記ゆれを含む）。
    Same,
    /// 近いジャンル（同じ系統のまとまり・共通の語）。
    Near,
    /// 当てはまらない。
    Other,
}

/// 生成の条件としてのジャンル: 系統の選択と、自由入力。どちらも空なら「指定なし」。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GenreCondition {
    pub families: Vec<GenreFamily>,
    /// 自由入力（`,` `/` `、` 区切りで複数）。キーワードで系統にまとめ、まとまらない語は
    /// そのまま語として比べる。
    pub free_text: String,
}

impl GenreCondition {
    pub fn is_empty(&self) -> bool {
        self.families.is_empty() && self.free_text.trim().is_empty()
    }

    /// 選んだ系統と、自由入力から認識した系統。
    pub fn target_families(&self) -> Vec<GenreFamily> {
        let mut all = self.families.clone();
        for term in self.free_terms() {
            all.extend(GenreFamily::of(&term));
        }
        all.sort();
        all.dedup();
        all
    }

    /// 自由入力のうち、どの系統にもまとまらない語（正規化済み）。
    fn literal_terms(&self) -> Vec<String> {
        self.free_terms().into_iter().filter(|t| GenreFamily::of(t).is_empty()).collect()
    }

    fn free_terms(&self) -> Vec<String> {
        self.free_text
            .split([',', '/', '、', '，', '・', ';', '；', '\n'])
            .map(normalize_genre)
            .filter(|t| !t.is_empty())
            .collect()
    }

    /// `genre`（`#GENRE`）が条件にどれだけ当てはまるか。条件が空なら常に `Same`。
    pub fn classify(&self, genre: &str) -> Match {
        if self.is_empty() {
            return Match::Same;
        }
        let targets = self.target_families();
        let mine = GenreFamily::of(genre);
        if mine.iter().any(|f| targets.contains(f)) {
            return Match::Same;
        }
        let normalized = normalize_genre(genre);
        let literals = self.literal_terms();
        if !normalized.is_empty() && literals.iter().any(|t| contains_term(&normalized, t)) {
            return Match::Same;
        }
        if mine.iter().any(|m| targets.iter().any(|t| t.group() == m.group())) {
            return Match::Near;
        }
        if !normalized.is_empty() && literals.iter().any(|t| shares_word(&normalized, t)) {
            return Match::Near;
        }
        Match::Other
    }
}

/// `text` に `term` が語として含まれる（1 語の短い語は単語一致、それ以外は部分一致）。
fn contains_term(text: &str, term: &str) -> bool {
    let squashed_text = text.replace(' ', "");
    let squashed_term = term.replace(' ', "");
    if term.is_ascii() && squashed_term.len() < WORD_MATCH_BELOW {
        return format!(" {text} ").contains(&format!(" {term} "));
    }
    squashed_text.contains(&squashed_term)
}

fn shares_word(a: &str, b: &str) -> bool {
    a.split(' ').any(|w| w.chars().count() >= 3 && b.split(' ').any(|v| v == w))
}

/// 2 つのジャンルの離れ具合（0 = 同じ、1 = 無関係）。曲順で「前の曲に近いジャンルを続ける」
/// 重みづけに使う。ジャンルが空のときは中間。
pub fn genre_cost(a: &str, b: &str) -> f64 {
    let (x, y) = (normalize_genre(a), normalize_genre(b));
    if x.is_empty() || y.is_empty() {
        return 0.5;
    }
    if x == y {
        return 0.0;
    }
    let (fa, fb) = (GenreFamily::of(a), GenreFamily::of(b));
    if fa.iter().any(|f| fb.contains(f)) {
        return 0.1;
    }
    let words_a: Vec<&str> = x.split(' ').collect();
    let words_b: Vec<&str> = y.split(' ').collect();
    let shared = words_a.iter().filter(|w| words_b.contains(w)).count();
    if shared > 0 {
        return 0.35 - 0.2 * shared as f64 / words_a.len().max(words_b.len()) as f64;
    }
    if x.contains(&y) || y.contains(&x) {
        return 0.3;
    }
    if fa.iter().any(|m| fb.iter().any(|n| m.group() == n.group())) {
        return 0.5;
    }
    1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization_unifies_width_case_and_symbols() {
        assert_eq!(normalize_genre("Drum'n'Bass"), "drum n bass");
        assert_eq!(normalize_genre("ＤｒｕｍＮＢａｓｓ"), "drumnbass");
        assert_eq!(normalize_genre("  J-POP / ROCK "), "j pop rock");
        assert_eq!(normalize_genre("!!!"), "");
    }

    #[test]
    fn spelling_variants_land_in_one_family() {
        for g in ["Drum'n'Bass", "DnB", "drum and bass", "ドラムンベース", "DRUM & BASS", "Jungle"]
        {
            assert!(GenreFamily::DrumNBass.matches(g), "{g}");
        }
        for g in ["TRANCE", "Psy-Trance", "トランス", "Uplifting Trance"] {
            assert!(GenreFamily::Trance.matches(g), "{g}");
        }
        assert!(GenreFamily::JCore.matches("J-CORE"));
        assert!(GenreFamily::JCore.matches("Jコア"));
    }

    #[test]
    fn short_keywords_need_a_whole_word() {
        assert!(!GenreFamily::Pop.matches("Popcorn Music"));
        assert!(GenreFamily::Pop.matches("Techno Pop"));
        assert!(GenreFamily::Techno.matches("Techno Pop"), "複数の系統に入りうる");
        assert!(!GenreFamily::Trance.matches("Entrancing"));
    }

    #[test]
    fn of_lists_every_matching_family_and_empty_for_unknown() {
        let both = GenreFamily::of("Techno Pop");
        assert!(both.contains(&GenreFamily::Techno) && both.contains(&GenreFamily::Pop));
        assert!(GenreFamily::of("???").is_empty());
        assert!(GenreFamily::of("").is_empty());
    }

    #[test]
    fn family_ids_round_trip() {
        for f in GenreFamily::ALL {
            assert_eq!(GenreFamily::from_id(f.id()), Some(f));
        }
        assert_eq!(GenreFamily::from_id("nope"), None);
    }

    #[test]
    fn empty_condition_accepts_everything_as_same() {
        let c = GenreCondition::default();
        assert!(c.is_empty());
        assert_eq!(c.classify("Whatever"), Match::Same);
        assert_eq!(c.classify(""), Match::Same);
    }

    #[test]
    fn family_condition_groups_spelling_variants_and_finds_near_genres() {
        let c = GenreCondition { families: vec![GenreFamily::Trance], free_text: String::new() };
        assert_eq!(c.classify("Psy-Trance"), Match::Same);
        assert_eq!(c.classify("トランス"), Match::Same);
        assert_eq!(c.classify("Hardstyle"), Match::Near, "同じダンス系のまとまり");
        assert_eq!(c.classify("Classical Piano"), Match::Other);
        assert_eq!(c.classify(""), Match::Other, "ジャンルが空の曲は条件に合わない");
    }

    #[test]
    fn free_text_maps_to_a_family_by_keyword_and_keeps_unknown_words_literal() {
        let c = GenreCondition { families: vec![], free_text: "DnB, Vocaloid".to_string() };
        assert_eq!(c.target_families(), vec![GenreFamily::DrumNBass]);
        assert_eq!(c.classify("ドラムンベース"), Match::Same);
        assert_eq!(c.classify("Vocaloid Rock"), Match::Same, "まとまらない語はそのまま比べる");
        assert_eq!(c.classify("Techno"), Match::Near);
        assert_eq!(c.classify("Folk Song"), Match::Other);
    }

    #[test]
    fn literal_short_term_needs_a_whole_word() {
        let c = GenreCondition { families: vec![], free_text: "Emo".to_string() };
        assert_eq!(c.classify("Emo Rock"), Match::Same);
        assert_eq!(c.classify("Demon Song"), Match::Other);
    }

    #[test]
    fn match_levels_order_from_close_to_far() {
        assert!(Match::Same < Match::Near && Match::Near < Match::Other);
    }

    #[test]
    fn genre_cost_orders_same_family_related_unrelated() {
        assert_eq!(genre_cost("Trance", "trance"), 0.0);
        let same_family = genre_cost("DnB", "Drum'n'Bass");
        let shared_word = genre_cost("Dark Ambient", "Dark Wave");
        let near_group = genre_cost("Trance", "Hardcore");
        let far = genre_cost("Trance", "Classical");
        assert!(same_family < shared_word && shared_word < near_group && near_group < far);
        assert_eq!(genre_cost("", "Trance"), 0.5);
        assert!((0.0..=1.0).contains(&far));
    }
}
