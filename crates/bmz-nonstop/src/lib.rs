//! ノンストップミックス：曲をつないで通しで遊ぶ仕組み。
//!
//! - `plan`: セット（`MixPlan`）の形・検査・時間軸への配置
//! - `store`: セットの JSON 読み書き
//! - `compile`: 曲ごとの譜面を1本の譜面へ合成
//! - `analysis` / `difficulty` / `genre` / `song`: おまかせ生成の土台（譜面の事実・難易度の軸・
//!   ジャンルの系統・同じ曲の判定）
//! - `edit` / `review` / `overview` / `recipe` / `draft` / `alternates` / `manage`: 編集画面の土台
//!   （編集操作と元に戻す、確認の一覧、区間を決める概観、レシピ共有、下書き、差分の候補）
//!
//! 音声の再生・画面・記録は持たない（`bmz-gameplay` / `bmz-audio` / `bmz-player` の責務）。
//! 譜面の読み込みは呼び出し側が行い、ここへは読み込み済みの `PlayableChart` を渡す。

pub mod alternates;
pub mod analysis;
pub mod breakdown;
pub mod compile;
pub mod difficulty;
pub mod draft;
pub mod edit;
pub mod gains;
pub mod generate;
pub mod genre;
pub mod ir_recipe;
pub mod issue;
pub mod manage;
pub mod overview;
pub mod plan;
pub mod recipe;
pub mod record;
pub mod review;
pub mod shift;
pub mod song;
pub mod store;
pub mod trial;

#[cfg(test)]
pub(crate) mod testutil;

pub use alternates::{ChartCandidate, alternates};
pub use analysis::TrackAnalysis;
pub use breakdown::{TrackTally, sum as sum_tallies, tally_by_track};
pub use compile::{CompiledMix, CompiledTrack, compile};
pub use difficulty::{Difficulty, DifficultySource, LevelBound, LevelRange, Scale, TablePlaces};
pub use draft::AutosaveClock;
pub use edit::{EditError, MixEditor};
pub use gains::MixGains;
pub use generate::{
    ChartProvider, Flow, GenerateError, Generated, GenreStrictness, JoinSettings, Notice, PoolSong,
    Request as GenerateRequest, Scope as GenerateScope, Usage, generate,
};
pub use genre::{GenreCondition, GenreFamily, Match as GenreMatch};
pub use ir_recipe::{IrRecipe, IrShareError};
pub use issue::{Issue, IssueKind, Severity};
pub use overview::ChartOverview;
pub use plan::{
    Curve, FORMAT_VERSION, IrLink, JudgeRule, Layout, MixPlan, MixTrack, MixTransition,
    TransitionType,
};
pub use recipe::{MissingSong, Recipe, RecipeError, parse_recipe};
pub use record::{MixRecord, RecordError};
pub use review::{Focus, Review, TrackSource, review};
pub use shift::{Direction as ShiftDirection, Shifted, shift_difficulty};
pub use song::{SongIdentity, SongSet};
