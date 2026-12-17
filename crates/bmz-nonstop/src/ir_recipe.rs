//! BMS-IR のレシピ（`bmsir-nonstop-mix` version 1）と BMZ のセット（[`MixPlan`]）の変換。
//!
//! クリップボードで共有する [`crate::recipe::Recipe`] とは別の形式で、BMS-IR のサーバーと
//! Arena oraja が使う契約に合わせる。音源・譜面ファイルの場所・セットのローカルの ID・
//! 編集用のロックは書き出さない。BMZ だけの項目（BGA の有無）は運ばない。
//!
//! 変換できない値は、黙って丸めず [`IrShareError`] で公開を断る。取り込みは、BMZ の範囲に
//! 収まるよう丸める（IR の範囲は BMZ の範囲の内側にある）。

use bmz_core::lane::KeyMode;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::plan::{
    Curve, IrLink, JudgeRule, MAX_OVERLAP_MS, MAX_TRACKS, MixPlan, MixTrack, MixTransition,
    TransitionType, hex,
};

pub const IR_FORMAT: &str = "bmsir-nonstop-mix";
pub const IR_VERSION: u32 = 1;
/// レシピ1つの上限（サーバーの上限と同じ）。
pub const MAX_IR_RECIPE_BYTES: usize = 512 * 1024;

pub const IR_TOTAL_SCALE_MIN: f64 = 0.25;
pub const IR_TOTAL_SCALE_MAX: f64 = 4.0;
pub const IR_GAIN_DB_MIN: f64 = -24.0;
pub const IR_GAIN_DB_MAX: f64 = 12.0;
/// 曲の間の無音の上限（Arena oraja と同じ）。
pub const IR_GAP_MS_MAX: i64 = 10_000;
const MAX_RANDOM_LEN: usize = 256;
const MAX_NAME: usize = 80;
const MAX_DESCRIPTION: usize = 1000;
const MAX_AUTHOR: usize = 40;
const MAX_TITLE: usize = 200;
const MAX_GENRE: usize = 100;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum IrShareError {
    #[error("the key mode {0:?} cannot be shared on BMS-IR")]
    UnsupportedKeyMode(KeyMode),
    #[error("the BMS-IR mode \"{0}\" cannot be played by this player")]
    UnsupportedMode(String),
    #[error("the set has no songs")]
    Empty,
    #[error("the set has too many songs ({count}, max {max})")]
    TooManyTracks { count: usize, max: usize },
    #[error("song {index} has no usable sha256")]
    NoSha256 { index: usize },
    #[error("the TOTAL scale {0} is outside the range BMS-IR accepts (0.25 to 4)")]
    TotalScaleOutOfRange(f64),
    #[error(
        "the volume of song {index} ({gain_db} dB) is outside the range BMS-IR accepts (-24 to 12)"
    )]
    GainOutOfRange { index: usize, gain_db: f64 },
    #[error("the silence after song {index} ({gap_ms} ms) is longer than BMS-IR accepts (10000)")]
    GapTooLong { index: usize, gap_ms: i64 },
    #[error("song {index} fixes too many #RANDOM branches")]
    TooManyRandoms { index: usize },
    #[error("a number in the set is not finite")]
    NotFinite,
    #[error("the recipe is too large ({size} bytes, max {max})")]
    TooLarge { size: usize, max: usize },
    #[error("not a BMS-IR nonstop mix recipe: {0}")]
    Invalid(String),
}

/// BMS-IR のレシピ。読むときは知らない項目を無視する（Arena oraja の `noBga` など）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IrRecipe {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub judge: String,
    #[serde(default = "one")]
    pub total_scale: f64,
    #[serde(default)]
    pub normalize_loudness: bool,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub ir_id: String,
    #[serde(default)]
    pub ir_revision: u32,
    #[serde(default)]
    pub tracks: Vec<IrTrack>,
    #[serde(default)]
    pub transitions: Vec<IrTransition>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IrTrack {
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub md5: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub genre: String,
    #[serde(default)]
    pub bpm: f64,
    #[serde(default)]
    pub level: i32,
    #[serde(default)]
    pub in_ms: i64,
    /// `-1` は譜面の最後まで。
    #[serde(default = "minus_one")]
    pub out_ms: i64,
    #[serde(default)]
    pub gain_db: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub random: Option<Vec<i32>>,
    #[serde(default)]
    pub lock_song: bool,
    #[serde(default)]
    pub lock_range: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IrTransition {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub curve: String,
    #[serde(default)]
    pub overlap_ms: i64,
    #[serde(default)]
    pub handoff_ms: i64,
    #[serde(default)]
    pub gap_ms: i64,
    #[serde(default)]
    pub locked: bool,
}

fn one() -> f64 {
    1.0
}

fn minus_one() -> i64 {
    -1
}

/// BMZ の鍵盤モードと BMS-IR の `mode` の対応。ここに無いモードは共有できない。
const MODES: &[(KeyMode, &str)] = &[
    (KeyMode::K5, "beat-5k"),
    (KeyMode::K7, "beat-7k"),
    (KeyMode::K10, "beat-10k"),
    (KeyMode::K14, "beat-14k"),
    (KeyMode::K9, "popn-9k"),
    (KeyMode::K24, "keyboard-24k"),
    (KeyMode::K48, "keyboard-24k-double"),
];

pub fn mode_hint(key_mode: KeyMode) -> Option<&'static str> {
    MODES.iter().find(|(k, _)| *k == key_mode).map(|(_, hint)| *hint)
}

pub fn key_mode_from_hint(hint: &str) -> Option<KeyMode> {
    MODES.iter().find(|(_, h)| h.eq_ignore_ascii_case(hint.trim())).map(|(k, _)| *k)
}

const JUDGES: &[(JudgeRule, &str)] = &[
    (JudgeRule::VeryEasy, "VERY_EASY"),
    (JudgeRule::Easy, "EASY"),
    (JudgeRule::Normal, "NORMAL"),
    (JudgeRule::Hard, "HARD"),
    (JudgeRule::VeryHard, "VERY_HARD"),
    (JudgeRule::Average, "AVERAGE"),
    (JudgeRule::Strictest, "STRICTEST"),
];

const KINDS: &[(TransitionType, &str)] = &[
    (TransitionType::Blend, "BLEND"),
    (TransitionType::Cut, "CUT"),
    (TransitionType::FadeOut, "FADE_OUT"),
    (TransitionType::FadeIn, "FADE_IN"),
];

const CURVES: &[(Curve, &str)] = &[
    (Curve::Linear, "LINEAR"),
    (Curve::EqualPower, "EQUAL_POWER"),
    (Curve::Late, "LATE"),
    (Curve::Early, "EARLY"),
];

fn name_of<T: Copy + PartialEq>(table: &[(T, &'static str)], value: T) -> &'static str {
    table.iter().find(|(v, _)| *v == value).map(|(_, n)| *n).unwrap_or(table[0].1)
}

fn value_of<T: Copy>(
    table: &[(T, &'static str)],
    name: &str,
    what: &str,
) -> Result<T, IrShareError> {
    table
        .iter()
        .find(|(_, n)| *n == name.trim())
        .map(|(v, _)| *v)
        .ok_or_else(|| IrShareError::Invalid(format!("unknown {what} \"{name}\"")))
}

fn limited(text: &str, max_code_points: usize) -> String {
    text.chars().take(max_code_points).collect()
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn round_to(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    let rounded = (value * scale).round() / scale;
    if rounded == 0.0 { 0.0 } else { rounded }
}

fn hash_or_empty(text: &str, len: usize) -> String {
    let lower = text.trim().to_ascii_lowercase();
    if is_hex(&lower, len) { lower } else { String::new() }
}

impl IrRecipe {
    /// 公開するレシピを作る。共有できない値があるときは理由を返す。
    ///
    /// 公開のたびに同じ内容から同じレシピ（同じ [`Self::identity`]）になる。
    pub fn from_plan(plan: &MixPlan) -> Result<Self, IrShareError> {
        let mode =
            mode_hint(plan.key_mode).ok_or(IrShareError::UnsupportedKeyMode(plan.key_mode))?;
        if plan.tracks.is_empty() {
            return Err(IrShareError::Empty);
        }
        if plan.tracks.len() > MAX_TRACKS {
            return Err(IrShareError::TooManyTracks { count: plan.tracks.len(), max: MAX_TRACKS });
        }
        if !plan.total_scale.is_finite() {
            return Err(IrShareError::NotFinite);
        }
        let total_scale = round_to(plan.total_scale, 4);
        if !(IR_TOTAL_SCALE_MIN..=IR_TOTAL_SCALE_MAX).contains(&total_scale) {
            return Err(IrShareError::TotalScaleOutOfRange(plan.total_scale));
        }
        let mut tracks = Vec::with_capacity(plan.tracks.len());
        for (index, track) in plan.tracks.iter().enumerate() {
            if !is_hex(&track.sha256, 64) {
                return Err(IrShareError::NoSha256 { index });
            }
            if !track.gain_db.is_finite() || !track.bpm.is_finite() {
                return Err(IrShareError::NotFinite);
            }
            let gain_db = round_to(track.gain_db, 3);
            if !(IR_GAIN_DB_MIN..=IR_GAIN_DB_MAX).contains(&gain_db) {
                return Err(IrShareError::GainOutOfRange { index, gain_db: track.gain_db });
            }
            if track.random.as_ref().is_some_and(|r| r.len() > MAX_RANDOM_LEN) {
                return Err(IrShareError::TooManyRandoms { index });
            }
            let in_ms = track.in_ms.max(0);
            tracks.push(IrTrack {
                sha256: track.sha256.to_ascii_lowercase(),
                md5: hash_or_empty(&track.md5, 32),
                title: limited(&track.title, MAX_TITLE),
                subtitle: limited(&track.subtitle, MAX_TITLE),
                artist: limited(&track.artist, MAX_TITLE),
                genre: limited(&track.genre, MAX_GENRE),
                bpm: round_to(track.bpm.clamp(0.0, 100_000.0), 3),
                level: track.level,
                in_ms,
                out_ms: track.out_ms.map_or(-1, |out| out.max(in_ms)),
                gain_db,
                random: track.random.clone(),
                lock_song: false,
                lock_range: false,
            });
        }
        let mut transitions = Vec::with_capacity(tracks.len() - 1);
        for (index, t) in plan.effective_transitions().into_iter().enumerate() {
            if t.gap_ms > IR_GAP_MS_MAX {
                return Err(IrShareError::GapTooLong { index, gap_ms: t.gap_ms });
            }
            transitions.push(IrTransition {
                kind: name_of(KINDS, t.kind).to_string(),
                curve: name_of(CURVES, t.curve).to_string(),
                overlap_ms: t.overlap_ms.clamp(0, MAX_OVERLAP_MS),
                handoff_ms: t.handoff_ms.max(0),
                gap_ms: t.gap_ms.max(0),
                locked: false,
            });
        }
        let origin = if plan.origin.eq_ignore_ascii_case("auto") { "auto:v1" } else { "manual" };
        let (ir_id, ir_revision) =
            plan.ir.as_ref().map(|l| (l.id.clone(), l.revision)).unwrap_or_default();
        let recipe = Self {
            format: IR_FORMAT.to_string(),
            version: IR_VERSION,
            name: limited(&plan.name, MAX_NAME),
            description: limited(&plan.description, MAX_DESCRIPTION),
            author: limited(&plan.author, MAX_AUTHOR),
            mode: mode.to_string(),
            judge: name_of(JUDGES, plan.judge).to_string(),
            total_scale,
            // BMZ は曲ごとの音量の解析を使わない。
            normalize_loudness: false,
            origin: origin.to_string(),
            ir_id,
            ir_revision,
            tracks,
            transitions,
        };
        recipe.check_size()?;
        Ok(recipe)
    }

    fn check_size(&self) -> Result<(), IrShareError> {
        let size = self.to_text().len();
        if size > MAX_IR_RECIPE_BYTES {
            return Err(IrShareError::TooLarge { size, max: MAX_IR_RECIPE_BYTES });
        }
        Ok(())
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string(self).expect("a recipe always serializes")
    }

    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).expect("a recipe always serializes")
    }

    /// サーバーから受け取った JSON を読む。範囲外の数値は IR の範囲へ丸め、
    /// 形・曲数・つなぎの数・列挙の名前が正しくなければ断る。
    pub fn from_value(value: &Value) -> Result<Self, IrShareError> {
        if !value.is_object() {
            return Err(IrShareError::Invalid("not an object".to_string()));
        }
        let mut recipe: Self = serde_json::from_value(value.clone())
            .map_err(|e| IrShareError::Invalid(e.to_string()))?;
        if recipe.format != IR_FORMAT {
            return Err(IrShareError::Invalid(format!("unknown format \"{}\"", recipe.format)));
        }
        if recipe.version == 0 || recipe.version > IR_VERSION {
            return Err(IrShareError::Invalid(format!("unsupported version {}", recipe.version)));
        }
        if recipe.tracks.is_empty() {
            return Err(IrShareError::Empty);
        }
        if recipe.tracks.len() > MAX_TRACKS {
            return Err(IrShareError::TooManyTracks {
                count: recipe.tracks.len(),
                max: MAX_TRACKS,
            });
        }
        if recipe.transitions.len() != recipe.tracks.len() - 1 {
            return Err(IrShareError::Invalid(format!(
                "{} transitions for {} songs",
                recipe.transitions.len(),
                recipe.tracks.len()
            )));
        }
        if !recipe.total_scale.is_finite() {
            return Err(IrShareError::NotFinite);
        }
        value_of(JUDGES, &recipe.judge, "judge")?;
        if key_mode_from_hint(&recipe.mode).is_none() {
            return Err(IrShareError::UnsupportedMode(recipe.mode.clone()));
        }
        recipe.mode = mode_hint(key_mode_from_hint(&recipe.mode).expect("checked")).unwrap().into();
        recipe.name = limited(&recipe.name, MAX_NAME);
        recipe.description = limited(&recipe.description, MAX_DESCRIPTION);
        recipe.author = limited(&recipe.author, MAX_AUTHOR);
        recipe.origin = limited(&recipe.origin, 32);
        recipe.ir_id = limited(&recipe.ir_id, 64);
        recipe.total_scale =
            round_to(recipe.total_scale.clamp(IR_TOTAL_SCALE_MIN, IR_TOTAL_SCALE_MAX), 4);
        for (index, track) in recipe.tracks.iter_mut().enumerate() {
            track.sha256 = hash_or_empty(&track.sha256, 64);
            track.md5 = hash_or_empty(&track.md5, 32);
            if track.sha256.is_empty() {
                // BMZ は譜面を sha256 で探す。md5 だけの曲は遊べない。
                return Err(IrShareError::NoSha256 { index });
            }
            track.title = limited(&track.title, MAX_TITLE);
            track.subtitle = limited(&track.subtitle, MAX_TITLE);
            track.artist = limited(&track.artist, MAX_TITLE);
            track.genre = limited(&track.genre, MAX_GENRE);
            track.bpm = if track.bpm.is_finite() {
                round_to(track.bpm.clamp(0.0, 100_000.0), 3)
            } else {
                0.0
            };
            track.in_ms = track.in_ms.max(0);
            track.out_ms = if track.out_ms < 0 { -1 } else { track.out_ms.max(track.in_ms) };
            track.gain_db = if track.gain_db.is_finite() {
                round_to(track.gain_db.clamp(IR_GAIN_DB_MIN, IR_GAIN_DB_MAX), 3)
            } else {
                0.0
            };
            if track.random.as_ref().is_some_and(|r| r.len() > MAX_RANDOM_LEN) {
                track.random = None;
            }
            track.lock_song = false;
            track.lock_range = false;
        }
        for t in &mut recipe.transitions {
            value_of(KINDS, &t.kind, "transition type")?;
            value_of(CURVES, &t.curve, "curve")?;
            t.overlap_ms = t.overlap_ms.clamp(0, MAX_OVERLAP_MS);
            t.handoff_ms = t.handoff_ms.max(0);
            t.gap_ms = t.gap_ms.clamp(0, IR_GAP_MS_MAX);
            t.locked = false;
        }
        Ok(recipe)
    }

    pub fn from_text(text: &str) -> Result<Self, IrShareError> {
        if text.len() > MAX_IR_RECIPE_BYTES {
            return Err(IrShareError::TooLarge { size: text.len(), max: MAX_IR_RECIPE_BYTES });
        }
        let value: Value =
            serde_json::from_str(text).map_err(|e| IrShareError::Invalid(e.to_string()))?;
        Self::from_value(&value)
    }

    /// 遊ぶ中身の SHA-256（64桁の16進）。名前・説明・作者・曲の表示用の項目・ロック・
    /// `irId` / `irRevision` は含めない。Arena oraja の `MixJson.playIdentity` と同じ作り方なので、
    /// 同じレシピは両方のクライアントで同じ値になる。
    pub fn identity(&self) -> String {
        let mut text = String::new();
        text.push_str(&format!(
            "{}|{}|{}|{:.4}|{}\n",
            IR_VERSION, self.mode, self.judge, self.total_scale, self.normalize_loudness
        ));
        for track in &self.tracks {
            let hash = if track.sha256.is_empty() { &track.md5 } else { &track.sha256 };
            text.push_str(&format!(
                "{}|{}|{}|{:.3}|",
                hash, track.in_ms, track.out_ms, track.gain_db
            ));
            if let Some(random) = &track.random {
                for value in random {
                    text.push_str(&format!("{value},"));
                }
            }
            text.push('\n');
        }
        for t in &self.transitions {
            text.push_str(&format!(
                "{}|{}|{}|{}|{}\n",
                t.kind,
                t.curve,
                t.overlap_ms,
                t.effective_handoff_ms(),
                t.gap_ms
            ));
        }
        hex(&Sha256::digest(text.as_bytes()))
    }

    /// 取り込んで保存するセットにする。`lookup` は持っている曲の情報（表示名・場所など）を返す。
    /// 持っていない曲もセットに残す。`own` は自分が公開したセットのとき true。
    pub fn to_plan(
        &self,
        id: &str,
        link: Option<(&str, u32)>,
        own: bool,
        now_ms: i64,
        lookup: impl Fn(&str) -> Option<MixTrack>,
    ) -> Result<MixPlan, IrShareError> {
        let key_mode = key_mode_from_hint(&self.mode)
            .ok_or_else(|| IrShareError::UnsupportedMode(self.mode.clone()))?;
        let mut plan = MixPlan::new(id, key_mode);
        plan.name = self.name.clone();
        plan.description = self.description.clone();
        plan.author = self.author.clone();
        plan.judge = value_of(JUDGES, &self.judge, "judge")?;
        plan.total_scale = self.total_scale;
        plan.origin = "ir".to_string();
        plan.created_at = now_ms;
        plan.updated_at = now_ms;
        for (index, track) in self.tracks.iter().enumerate() {
            let mut out = lookup(&track.sha256).unwrap_or_else(|| {
                let mut t = MixTrack::new(track.sha256.clone());
                t.md5 = track.md5.clone();
                t.title = track.title.clone();
                t.subtitle = track.subtitle.clone();
                t.artist = track.artist.clone();
                t.genre = track.genre.clone();
                t.bpm = track.bpm;
                t.level = track.level;
                t
            });
            if track.sha256.is_empty() {
                return Err(IrShareError::NoSha256 { index });
            }
            out.sha256 = track.sha256.clone();
            out.in_ms = track.in_ms;
            out.out_ms = (track.out_ms >= 0).then_some(track.out_ms);
            out.gain_db = track.gain_db;
            out.random = track.random.clone();
            out.lock_song = false;
            out.lock_range = false;
            plan.tracks.push(out);
        }
        for t in &self.transitions {
            plan.transitions.push(MixTransition {
                kind: value_of(KINDS, &t.kind, "transition type")?,
                curve: value_of(CURVES, &t.curve, "curve")?,
                overlap_ms: t.overlap_ms,
                handoff_ms: t.handoff_ms,
                gap_ms: t.gap_ms,
                locked: false,
            });
        }
        plan.normalize_transitions();
        plan.ir = link.map(|(ir_id, revision)| IrLink {
            id: ir_id.to_string(),
            revision,
            identity: self.identity(),
            own,
        });
        Ok(plan)
    }
}

impl IrTransition {
    fn effective_handoff_ms(&self) -> i64 {
        if self.kind != "BLEND" {
            return 0;
        }
        self.handoff_ms.clamp(0, self.overlap_ms.clamp(0, MAX_OVERLAP_MS))
    }
}

impl MixPlan {
    /// このセットを BMS-IR へ出すときの識別。共有できない内容のときは `None`。
    pub fn ir_identity(&self) -> Option<String> {
        IrRecipe::from_plan(self).ok().map(|r| r.identity())
    }

    /// 結び付いた版と今の内容が同じか（スコアを送れる内容か）。
    pub fn ir_link_matches_content(&self) -> bool {
        match (&self.ir, self.ir_identity()) {
            (Some(link), Some(now)) => link.identity == now,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(n: u8) -> String {
        format!("{n:02x}").repeat(32)
    }

    fn plan() -> MixPlan {
        let mut plan = MixPlan::new("local-id", KeyMode::K7);
        plan.name = "Night run".into();
        plan.description = "desc".into();
        plan.author = "me".into();
        plan.judge = JudgeRule::Hard;
        plan.total_scale = 1.5;
        for n in 1..=3u8 {
            let mut t = MixTrack::new(sha(n));
            t.title = format!("Song {n}");
            t.artist = "Artist".into();
            t.genre = "HOUSE".into();
            t.bpm = 150.0;
            t.level = 10;
            t.path = Some(format!("/home/me/songs/{n}.bms"));
            t.lock_song = true;
            plan.tracks.push(t);
        }
        plan.tracks[1].in_ms = 16_000;
        plan.tracks[1].out_ms = Some(80_000);
        plan.tracks[1].gain_db = -2.5;
        plan.tracks[2].random = Some(vec![1, 2]);
        plan.transitions = vec![
            MixTransition::default(),
            MixTransition {
                kind: TransitionType::FadeOut,
                curve: Curve::Late,
                overlap_ms: 3000,
                handoff_ms: 0,
                gap_ms: 500,
                locked: true,
            },
        ];
        plan
    }

    #[test]
    fn a_set_survives_the_round_trip_with_the_same_identity() {
        let original = plan();
        let recipe = IrRecipe::from_plan(&original).unwrap();
        let again = IrRecipe::from_text(&recipe.to_text()).unwrap();
        assert_eq!(again, recipe);
        let imported = again.to_plan("new-id", Some(("abc", 2)), false, 7, |_| None).unwrap();
        assert_eq!(imported.key_mode, KeyMode::K7);
        assert_eq!(imported.judge, JudgeRule::Hard);
        assert_eq!(imported.total_scale, 1.5);
        assert_eq!(imported.tracks[1].in_ms, 16_000);
        assert_eq!(imported.tracks[1].out_ms, Some(80_000));
        assert_eq!(imported.tracks[0].out_ms, None);
        assert_eq!(imported.tracks[2].random, Some(vec![1, 2]));
        assert_eq!(imported.transitions[1].kind, TransitionType::FadeOut);
        assert_eq!(imported.transitions[1].gap_ms, 500);
        assert_eq!(imported.origin, "ir");
        assert_eq!(imported.identity_hash(), original.identity_hash());
        let link = imported.ir.as_ref().unwrap();
        assert_eq!((link.id.as_str(), link.revision, link.own), ("abc", 2, false));
        assert_eq!(link.identity, recipe.identity());
        assert!(imported.ir_link_matches_content());
        // 取り込んだセットを出し直しても同じ識別になる
        assert_eq!(IrRecipe::from_plan(&imported).unwrap().identity(), recipe.identity());
    }

    #[test]
    fn local_paths_ids_locks_and_bga_are_not_shared() {
        let mut p = plan();
        p.no_bga = true;
        let text = IrRecipe::from_plan(&p).unwrap().to_text();
        assert!(!text.contains("/home/me"));
        assert!(!text.contains("local-id"));
        assert!(!text.contains("localPath"));
        assert!(!text.contains("noBga"));
        assert!(!text.contains("\"lockSong\":true"));
        assert!(!text.contains("\"locked\":true"));
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["format"], "bmsir-nonstop-mix");
        assert_eq!(value["version"], 1);
        assert_eq!(value["mode"], "beat-7k");
        assert_eq!(value["judge"], "HARD");
        assert_eq!(value["tracks"][0]["outMs"], -1);
        assert_eq!(value["tracks"][1]["outMs"], 80_000);
        assert_eq!(value["transitions"].as_array().unwrap().len(), 2);
        assert_eq!(value["transitions"][1]["type"], "FADE_OUT");
        assert_eq!(value["transitions"][1]["curve"], "LATE");
        assert_eq!(value["origin"], "manual");
    }

    #[test]
    fn identity_ignores_names_and_display_fields_but_not_content() {
        let a = IrRecipe::from_plan(&plan()).unwrap();
        let mut renamed = plan();
        renamed.name = "other".into();
        renamed.description.clear();
        renamed.tracks[0].title = "x".into();
        renamed.transitions[1].locked = false;
        renamed.ir =
            Some(IrLink { id: "z".into(), revision: 9, identity: String::new(), own: true });
        assert_eq!(a.identity(), IrRecipe::from_plan(&renamed).unwrap().identity());
        assert_eq!(a.identity().len(), 64);
        for edit in [
            |p: &mut MixPlan| p.tracks[0].in_ms = 1,
            |p: &mut MixPlan| p.judge = JudgeRule::Easy,
            |p: &mut MixPlan| p.total_scale = 2.0,
            |p: &mut MixPlan| p.tracks[2].random = None,
            |p: &mut MixPlan| p.transitions[0].overlap_ms = 1000,
            |p: &mut MixPlan| p.tracks.swap(0, 2),
        ] {
            let mut p = plan();
            edit(&mut p);
            assert_ne!(a.identity(), IrRecipe::from_plan(&p).unwrap().identity());
        }
    }

    #[test]
    fn identity_matches_the_arena_oraja_text_form() {
        let recipe = IrRecipe::from_plan(&plan()).unwrap();
        let expected = format!(
            "1|beat-7k|HARD|1.5000|false\n{}|0|-1|0.000|\n{}|16000|80000|-2.500|\n{}|0|-1|0.000|1,2,\n\
             BLEND|EQUAL_POWER|8000|4000|0\nFADE_OUT|LATE|3000|0|500\n",
            sha(1),
            sha(2),
            sha(3)
        );
        let digest = hex(&Sha256::digest(expected.as_bytes()));
        assert_eq!(recipe.identity(), digest);
    }

    #[test]
    fn unshareable_values_are_refused_not_clamped() {
        let mut p = plan();
        p.total_scale = 5.0;
        assert!(matches!(IrRecipe::from_plan(&p), Err(IrShareError::TotalScaleOutOfRange(_))));
        let mut p = plan();
        p.tracks[1].gain_db = 20.0;
        assert!(matches!(
            IrRecipe::from_plan(&p),
            Err(IrShareError::GainOutOfRange { index: 1, .. })
        ));
        let mut p = plan();
        p.transitions[1].gap_ms = 20_000;
        assert!(matches!(IrRecipe::from_plan(&p), Err(IrShareError::GapTooLong { index: 1, .. })));
        let mut p = plan();
        p.key_mode = KeyMode::K4;
        assert!(matches!(IrRecipe::from_plan(&p), Err(IrShareError::UnsupportedKeyMode(_))));
        let mut p = plan();
        p.tracks[0].sha256 = "nothex".into();
        assert!(matches!(IrRecipe::from_plan(&p), Err(IrShareError::NoSha256 { index: 0 })));
        let mut p = plan();
        p.tracks.clear();
        assert_eq!(IrRecipe::from_plan(&p), Err(IrShareError::Empty));
        let mut p = plan();
        p.total_scale = f64::NAN;
        assert_eq!(IrRecipe::from_plan(&p), Err(IrShareError::NotFinite));
    }

    #[test]
    fn long_text_is_cut_and_a_huge_recipe_is_refused() {
        let mut p = plan();
        p.name = "あ".repeat(200);
        p.tracks[0].title = "t".repeat(500);
        let recipe = IrRecipe::from_plan(&p).unwrap();
        assert_eq!(recipe.name.chars().count(), 80);
        assert_eq!(recipe.tracks[0].title.chars().count(), 200);

        let mut big = plan();
        big.description = "x".repeat(1000);
        for _ in 0..64 {
            big.tracks.push(MixTrack::new(sha(9)));
        }
        assert!(matches!(IrRecipe::from_plan(&big), Err(IrShareError::TooManyTracks { .. })));
        let mut text = IrRecipe::from_plan(&plan()).unwrap().to_text();
        text.push_str(&" ".repeat(MAX_IR_RECIPE_BYTES));
        assert!(matches!(IrRecipe::from_text(&text), Err(IrShareError::TooLarge { .. })));
    }

    #[test]
    fn incoming_values_are_clamped_and_bad_shapes_refused() {
        let mut value = IrRecipe::from_plan(&plan()).unwrap().to_value();
        value["totalScale"] = serde_json::json!(99.0);
        value["tracks"][0]["gainDb"] = serde_json::json!(-99.0);
        value["tracks"][0]["inMs"] = serde_json::json!(-5);
        value["tracks"][1]["outMs"] = serde_json::json!(10);
        value["transitions"][0]["gapMs"] = serde_json::json!(99_999);
        value["noBga"] = serde_json::json!(true);
        value["extra"] = serde_json::json!({"a": 1});
        let recipe = IrRecipe::from_value(&value).unwrap();
        assert_eq!(recipe.total_scale, 4.0);
        assert_eq!(recipe.tracks[0].gain_db, -24.0);
        assert_eq!(recipe.tracks[0].in_ms, 0);
        assert_eq!(recipe.tracks[1].out_ms, 16_000);
        assert_eq!(recipe.transitions[0].gap_ms, 10_000);

        let bad = |f: &dyn Fn(&mut Value)| {
            let mut v = IrRecipe::from_plan(&plan()).unwrap().to_value();
            f(&mut v);
            IrRecipe::from_value(&v)
        };
        assert!(bad(&|v| v["format"] = "other".into()).is_err());
        assert!(bad(&|v| v["version"] = 2.into()).is_err());
        assert!(bad(&|v| v["judge"] = "NOPE".into()).is_err());
        assert!(matches!(
            bad(&|v| v["mode"] = "popn-5k".into()),
            Err(IrShareError::UnsupportedMode(_))
        ));
        assert!(
            bad(&|v| {
                v["transitions"].as_array_mut().unwrap().pop();
            })
            .is_err()
        );
        assert!(bad(&|v| v["tracks"][0]["sha256"] = "".into()).is_err());
        assert!(bad(&|v| v["transitions"][0]["type"] = "WIPE".into()).is_err());
        assert!(IrRecipe::from_text("[]").is_err());
        assert!(IrRecipe::from_text("not json").is_err());
    }

    #[test]
    fn editing_an_imported_set_breaks_the_link_to_the_published_content() {
        let recipe = IrRecipe::from_plan(&plan()).unwrap();
        let mut imported = recipe.to_plan("x", Some(("abc", 1)), false, 1, |_| None).unwrap();
        assert!(imported.ir_link_matches_content());
        imported.tracks[0].in_ms = 500;
        assert!(!imported.ir_link_matches_content());
        assert!(!plan().ir_link_matches_content());
    }

    #[test]
    fn missing_songs_stay_in_the_imported_set_and_local_info_is_used_when_present() {
        let recipe = IrRecipe::from_plan(&plan()).unwrap();
        let known = sha(2);
        let plan = recipe
            .to_plan("x", None, false, 1, |s| {
                (s == known).then(|| {
                    let mut t = MixTrack::new(known.clone());
                    t.title = "Local title".into();
                    t.path = Some("/local/2.bms".into());
                    t
                })
            })
            .unwrap();
        assert_eq!(plan.tracks.len(), 3);
        assert_eq!(plan.tracks[1].title, "Local title");
        assert_eq!(plan.tracks[1].path.as_deref(), Some("/local/2.bms"));
        assert_eq!(plan.tracks[1].in_ms, 16_000);
        assert_eq!(plan.tracks[0].title, "Song 1");
        assert!(plan.tracks[0].path.is_none());
        assert!(plan.ir.is_none());
    }

    #[test]
    fn modes_map_both_ways() {
        for (mode, hint) in MODES {
            assert_eq!(mode_hint(*mode), Some(*hint));
            assert_eq!(key_mode_from_hint(hint), Some(*mode));
        }
        assert_eq!(mode_hint(KeyMode::K4), None);
        assert_eq!(key_mode_from_hint("popn-5k"), None);
    }
}
