//! BMS-IR Arena の差し込み口。
//!
//! Arena の本体は別 crate `bmz-bmsir-arena` にあり、この module は「箱」(`ArenaSlot`) だけを
//! 持ちます。箱は最初は空で、利用者が IR 設定の「Arena を開く」を押したときに初めて
//! 接続スレッドが作られ、「閉じる」で全部止まります。
//!
//! * Cargo feature `arena` が ON：`real` の本物の箱。
//! * feature `arena` が OFF：`stub` の何もしない箱（同じメソッド、状態を持たない）。
//!   `bmz-bmsir-arena` はビルドされず、Arena のスレッド・接続・メモリは一切できません。
//!
//! 本体のほかの場所は `ArenaSlot` のメソッドだけを呼びます。画面が変わったときの
//! `set_screen` 以外に、毎フレームの処理はありません。詳細は `docs/bmsir/ARENA.md`。

#[cfg(feature = "arena")]
pub mod chart_lookup;
#[cfg(feature = "arena")]
pub mod launch;
#[cfg(feature = "arena")]
pub mod options;
#[cfg(feature = "arena")]
mod real;
#[cfg(not(feature = "arena"))]
mod stub;

#[cfg(feature = "arena")]
pub use real::{ArenaSlot, OpenError};
#[cfg(not(feature = "arena"))]
pub use stub::ArenaSlot;

/// モード選択の「アリーナ」を選べるビルドか。feature `arena` が無いビルドでは選べない。
pub const MODE_AVAILABLE: bool = cfg!(feature = "arena");

/// Arena に伝える、いまの画面。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArenaScreen {
    #[default]
    Select,
    Decide,
    Play,
    Result,
    /// 練習・オート・リプレイ・コース（サーバーが試合の曲と数えないために区別する）。
    Course,
    Practice,
    Autoplay,
    Replay,
}
