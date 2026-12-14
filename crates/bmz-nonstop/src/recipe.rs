//! レシピ：セットをクリップボードで共有する文章。
//!
//! 譜面ファイルの場所は含めない。曲は `sha256` で指し、使う区間・音量補正・つなぎ・
//! 判定の決め方・TOTAL の倍率・BGA の有無だけを運ぶ。作者名・説明・譜面の場所・
//! 曲の BPM やレベルは書き出さない。取り込む側は、持っていない曲を一覧で確かめられる。

use bmz_core::lane::KeyMode;
use serde::{Deserialize, Serialize};

use crate::plan::{JudgeRule, MAX_TRACKS, MixPlan, MixTrack, MixTransition, is_valid_id};

/// 取り込む文章の上限。貼り付けた別の文章を読み込み続けないため。
pub const MAX_RECIPE_BYTES: usize = 256 * 1024;
const RECIPE_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum RecipeError {
    #[error("the text is too large for a recipe ({size} bytes, max {max})")]
    TooLarge { size: usize, max: usize },
    #[error("the text is not a nonstop mix recipe: {0}")]
    NotARecipe(String),
    #[error("recipe version {found} is newer than this player supports ({supported})")]
    UnsupportedVersion { found: u64, supported: u32 },
    #[error("the recipe has no songs")]
    Empty,
    #[error("the recipe has too many songs ({count}, max {max})")]
    TooManyTracks { count: usize, max: usize },
    #[error("song {index} has an invalid sha256")]
    InvalidSha256 { index: usize },
    #[error("the recipe has {actual} joins for {tracks} songs")]
    JoinCountMismatch { tracks: usize, actual: usize },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    /// 版。この項目があるかどうかで、レシピの文章かを見分ける。
    pub bmz_nonstop_recipe: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub key_mode: KeyMode,
    #[serde(default)]
    pub judge: JudgeRule,
    #[serde(default = "one")]
    pub total_scale: f64,
    #[serde(default)]
    pub no_bga: bool,
    pub tracks: Vec<RecipeTrack>,
    #[serde(default)]
    pub transitions: Vec<MixTransition>,
}

fn one() -> f64 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeTrack {
    pub sha256: String,
    /// 持っていない曲を一覧で示すための表示名。
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub in_ms: i64,
    #[serde(default)]
    pub out_ms: Option<i64>,
    #[serde(default)]
    pub gain_db: f64,
    #[serde(default)]
    pub random: Option<Vec<i32>>,
}

/// 取り込み先のライブラリに無い曲。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingSong {
    /// 何曲目か（0 始まり）。
    pub index: usize,
    pub sha256: String,
    pub title: String,
}

impl Recipe {
    pub fn from_plan(plan: &MixPlan) -> Self {
        Self {
            bmz_nonstop_recipe: RECIPE_VERSION,
            name: plan.name.clone(),
            key_mode: plan.key_mode,
            judge: plan.judge,
            total_scale: plan.total_scale,
            no_bga: plan.no_bga,
            tracks: plan
                .tracks
                .iter()
                .map(|t| RecipeTrack {
                    sha256: t.sha256.to_ascii_lowercase(),
                    title: t.display_title(),
                    in_ms: t.in_ms,
                    out_ms: t.out_ms,
                    gain_db: t.gain_db,
                    random: t.random.clone(),
                })
                .collect(),
            transitions: plan
                .effective_transitions()
                .into_iter()
                .map(|t| MixTransition { locked: false, ..t })
                .collect(),
        }
    }

    /// クリップボードへ入れる文章。
    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(self).expect("a recipe always serializes")
    }

    /// ライブラリに無い曲（曲の並び順）。`has` は小文字の `sha256` を受け取る。
    pub fn missing(&self, has: impl Fn(&str) -> bool) -> Vec<MissingSong> {
        self.tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| !has(&t.sha256))
            .map(|(index, t)| MissingSong {
                index,
                sha256: t.sha256.clone(),
                title: t.title.clone(),
            })
            .collect()
    }

    /// 新しいセットにする。`lookup` は持っている曲の情報（表示名・場所など）を返す。
    /// 持っていない曲もセットに残す（確認の一覧に「ライブラリに無い」と出る）。
    /// 名前・説明・作者・日時は呼び出し側が決める。
    pub fn to_plan(
        &self,
        id: &str,
        now_ms: i64,
        lookup: impl Fn(&str) -> Option<MixTrack>,
    ) -> MixPlan {
        let mut plan = MixPlan::new(id, self.key_mode);
        plan.name = self.name.clone();
        plan.judge = self.judge;
        plan.total_scale = self.total_scale;
        plan.no_bga = self.no_bga;
        plan.origin = "recipe".to_string();
        plan.created_at = now_ms;
        plan.updated_at = now_ms;
        for track in &self.tracks {
            let mut out = lookup(&track.sha256).unwrap_or_else(|| {
                let mut t = MixTrack::new(track.sha256.clone());
                t.title = track.title.clone();
                t
            });
            out.sha256 = track.sha256.clone();
            out.in_ms = track.in_ms;
            out.out_ms = track.out_ms;
            out.gain_db = track.gain_db;
            out.random = track.random.clone();
            out.lock_song = false;
            out.lock_range = false;
            plan.tracks.push(out);
        }
        plan.transitions = self.transitions.clone();
        plan.normalize_transitions();
        plan
    }
}

/// クリップボードの文章からレシピを読む。形だけを見る（内容の検査は取り込んだセットの確認）。
pub fn parse_recipe(text: &str) -> Result<Recipe, RecipeError> {
    if text.len() > MAX_RECIPE_BYTES {
        return Err(RecipeError::TooLarge { size: text.len(), max: MAX_RECIPE_BYTES });
    }
    let value: serde_json::Value =
        serde_json::from_str(text.trim()).map_err(|e| RecipeError::NotARecipe(e.to_string()))?;
    let Some(version) = value.get("bmz_nonstop_recipe").and_then(serde_json::Value::as_u64) else {
        return Err(RecipeError::NotARecipe("no bmz_nonstop_recipe field".to_string()));
    };
    if version > u64::from(RECIPE_VERSION) {
        return Err(RecipeError::UnsupportedVersion { found: version, supported: RECIPE_VERSION });
    }
    let mut recipe: Recipe =
        serde_json::from_value(value).map_err(|e| RecipeError::NotARecipe(e.to_string()))?;
    if recipe.tracks.is_empty() {
        return Err(RecipeError::Empty);
    }
    if recipe.tracks.len() > MAX_TRACKS {
        return Err(RecipeError::TooManyTracks { count: recipe.tracks.len(), max: MAX_TRACKS });
    }
    for (index, track) in recipe.tracks.iter_mut().enumerate() {
        if track.sha256.len() != 64 || !track.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(RecipeError::InvalidSha256 { index });
        }
        track.sha256.make_ascii_lowercase();
    }
    let expected = recipe.tracks.len() - 1;
    if !recipe.transitions.is_empty() && recipe.transitions.len() != expected {
        return Err(RecipeError::JoinCountMismatch {
            tracks: recipe.tracks.len(),
            actual: recipe.transitions.len(),
        });
    }
    // 取り込んだ名前は表示にだけ使う。保存名には使わない
    recipe.name = recipe.name.chars().take(crate::edit::MAX_NAME_CHARS).collect();
    Ok(recipe)
}

/// 保存名に使えない文字を除いた、名前からの保存名の元。空なら `None`。
pub fn id_seed(name: &str) -> Option<String> {
    let seed: String = name
        .chars()
        .filter_map(|c| match c {
            c if c.is_ascii_alphanumeric() || c == '-' || c == '_' => Some(c.to_ascii_lowercase()),
            ' ' => Some('-'),
            _ => None,
        })
        .take(40)
        .collect();
    (!seed.trim_matches('-').is_empty() && is_valid_id(&seed)).then_some(seed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::TransitionType;
    use crate::testutil::sha;

    fn plan() -> MixPlan {
        let mut plan = MixPlan::new("night-run", KeyMode::K7);
        plan.name = "夜通しミックス".into();
        plan.description = "private note".into();
        plan.author = "someone".into();
        plan.judge = JudgeRule::Hard;
        plan.total_scale = 1.25;
        plan.no_bga = true;
        for n in 1..=3u8 {
            let mut t = MixTrack::new(sha(n));
            t.title = format!("Song {n}");
            t.artist = "Artist".into();
            t.bpm = 150.0;
            t.level = 12;
            t.in_ms = 1000 * i64::from(n);
            t.out_ms = Some(60_000);
            t.gain_db = -1.5;
            t.path = Some("/home/me/bms/secret-folder/a.bms".into());
            t.lock_song = true;
            plan.tracks.push(t);
        }
        plan.tracks[1].random = Some(vec![2, 1]);
        plan.normalize_transitions();
        plan.transitions[0].kind = TransitionType::Cut;
        plan.transitions[1].overlap_ms = 5000;
        plan.transitions[1].locked = true;
        plan
    }

    #[test]
    fn the_text_has_no_file_locations_or_personal_notes() {
        let text = Recipe::from_plan(&plan()).to_text();
        for forbidden in ["/home/me", "secret-folder", "path", "private note", "someone", "Artist"]
        {
            assert!(!text.contains(forbidden), "{forbidden} leaked into: {text}");
        }
        assert!(text.contains(&sha(1)));
        assert!(text.contains("\"bmz_nonstop_recipe\""));
    }

    #[test]
    fn a_round_trip_plays_the_same_set() {
        let original = plan();
        let recipe = parse_recipe(&Recipe::from_plan(&original).to_text()).unwrap();
        let imported = recipe.to_plan("imported", 777, |_| None);
        assert_eq!(imported.identity_hash(), original.identity_hash());
        assert_eq!(imported.id, "imported");
        assert_eq!(imported.origin, "recipe");
        assert_eq!((imported.created_at, imported.updated_at), (777, 777));
        assert_eq!(imported.tracks[1].random, Some(vec![2, 1]));
        assert!(imported.tracks.iter().all(|t| t.path.is_none() && !t.lock_song));
        assert!(imported.transitions.iter().all(|t| !t.locked));
        assert_eq!(imported.tracks[0].title, "Song 1", "the recipe's title is kept for display");
        assert!(imported.author.is_empty() && imported.description.is_empty());
        assert!(imported.validate().is_empty(), "{:?}", imported.validate());
    }

    #[test]
    fn known_songs_take_their_library_details_but_the_recipes_range() {
        let recipe = Recipe::from_plan(&plan());
        let imported = recipe.to_plan("x", 1, |sha256| {
            (sha256 == sha(2)).then(|| {
                let mut t = MixTrack::new(sha(2));
                t.title = "Library title".into();
                t.path = Some("/mine/b.bms".into());
                t.in_ms = 99;
                t.gain_db = 9.0;
                t
            })
        });
        assert_eq!(imported.tracks[1].title, "Library title");
        assert_eq!(imported.tracks[1].path.as_deref(), Some("/mine/b.bms"));
        assert_eq!(imported.tracks[1].in_ms, 2000);
        assert_eq!(imported.tracks[1].gain_db, -1.5);
        assert_eq!(imported.tracks[0].title, "Song 1");
    }

    #[test]
    fn songs_not_in_the_library_are_listed_in_order() {
        let recipe = Recipe::from_plan(&plan());
        let have = [sha(2)];
        let missing = recipe.missing(|s| have.iter().any(|h| h == s));
        assert_eq!(
            missing,
            vec![
                MissingSong { index: 0, sha256: sha(1), title: "Song 1".into() },
                MissingSong { index: 2, sha256: sha(3), title: "Song 3".into() },
            ]
        );
        assert!(recipe.missing(|_| true).is_empty());
    }

    #[test]
    fn only_recipes_are_accepted() {
        assert!(matches!(parse_recipe("hello"), Err(RecipeError::NotARecipe(_))));
        assert!(matches!(parse_recipe("{}"), Err(RecipeError::NotARecipe(_))));
        // セットの JSON は別物
        let set = crate::store::plan_to_json(&plan());
        assert!(matches!(parse_recipe(&set), Err(RecipeError::NotARecipe(_))));
        assert!(matches!(
            parse_recipe(r#"{"bmz_nonstop_recipe":2,"tracks":[]}"#),
            Err(RecipeError::UnsupportedVersion { found: 2, supported: 1 })
        ));
        assert_eq!(
            parse_recipe(r#"{"bmz_nonstop_recipe":1,"tracks":[]}"#),
            Err(RecipeError::Empty)
        );
        let typo =
            format!(r#"{{"bmz_nonstop_recipe":1,"tracks":[{{"sha256":"{}","inms":3}}]}}"#, sha(1));
        assert!(
            matches!(parse_recipe(&typo), Err(RecipeError::NotARecipe(m)) if m.contains("inms"))
        );
    }

    #[test]
    fn bad_hashes_counts_and_sizes_are_refused() {
        let bad = r#"{"bmz_nonstop_recipe":1,"tracks":[{"sha256":"zz"}]}"#;
        assert_eq!(parse_recipe(bad), Err(RecipeError::InvalidSha256 { index: 0 }));
        let joins = format!(
            r#"{{"bmz_nonstop_recipe":1,"tracks":[{{"sha256":"{0}"}},{{"sha256":"{0}"}}],"transitions":[{{}},{{}}]}}"#,
            sha(1)
        );
        assert_eq!(
            parse_recipe(&joins),
            Err(RecipeError::JoinCountMismatch { tracks: 2, actual: 2 })
        );
        let huge = " ".repeat(MAX_RECIPE_BYTES + 1);
        assert!(matches!(parse_recipe(&huge), Err(RecipeError::TooLarge { .. })));
        let many: Vec<String> =
            (0..=MAX_TRACKS).map(|_| format!(r#"{{"sha256":"{}"}}"#, sha(1))).collect();
        let text = format!(r#"{{"bmz_nonstop_recipe":1,"tracks":[{}]}}"#, many.join(","));
        assert!(matches!(parse_recipe(&text), Err(RecipeError::TooManyTracks { .. })));
    }

    #[test]
    fn uppercase_hashes_and_surrounding_whitespace_are_accepted() {
        let text = format!(
            "\n  {{\"bmz_nonstop_recipe\":1,\"tracks\":[{{\"sha256\":\"{}\"}}]}}  \n",
            sha(10).to_ascii_uppercase()
        );
        let recipe = parse_recipe(&text).unwrap();
        assert_eq!(recipe.tracks[0].sha256, sha(10));
        assert_eq!(recipe.total_scale, 1.0);
    }

    #[test]
    fn id_seeds_are_valid_or_absent() {
        assert_eq!(id_seed("Night Run 2"), Some("night-run-2".to_string()));
        assert_eq!(id_seed("夜通しミックス"), None);
        assert_eq!(id_seed("../etc"), Some("etc".to_string()));
        assert_eq!(id_seed("---"), None);
        assert!(id_seed(&"a".repeat(200)).unwrap().len() <= 40);
    }
}
