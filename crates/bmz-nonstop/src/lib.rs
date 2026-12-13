//! ノンストップミックス：曲をつないで通しで遊ぶ仕組み。
//!
//! - `plan`: セット（`MixPlan`）の形・検査・時間軸への配置
//! - `store`: セットの JSON 読み書き
//! - `compile`: 曲ごとの譜面を1本の譜面へ合成
//!
//! 音声の再生・画面・記録は持たない（`bmz-gameplay` / `bmz-audio` / `bmz-player` の責務）。
//! 譜面の読み込みは呼び出し側が行い、ここへは読み込み済みの `PlayableChart` を渡す。

pub mod compile;
pub mod issue;
pub mod plan;
pub mod store;

pub use compile::{CompiledMix, CompiledTrack, compile};
pub use issue::{Issue, IssueKind, Severity};
pub use plan::{
    Curve, FORMAT_VERSION, JudgeRule, Layout, MixPlan, MixTrack, MixTransition, TransitionType,
};
