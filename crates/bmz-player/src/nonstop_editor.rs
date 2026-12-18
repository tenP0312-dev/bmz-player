//! ノンストップミックスの編集画面の、画面を持たない部分。
//!
//! - `session`: 編集中の状態（`MixEditor`・選択・検索・解析結果）と、アプリへの要求。egui を持たない。
//! - `analysis`: 曲の譜面を読んで概観と確認の一覧を作る、背景のワーカー。
//! - `host`: 要求の実行（ファイル・ライブラリ・ワーカー）。アプリは `pump` を呼ぶだけ。
//! - `ir`: BMS-IR まわり（公開・IR で探す・取り込み）の状態。
//! - `library`: ライブラリから曲を探す・差分の候補を集める・レシピの曲を引く。
//!
//! egui の描画は `ui::nonstop_editor`、保存・要求の実行は `app::nonstop_editor` が受け持つ。

pub mod analysis;
pub mod auto;
pub mod generate;
pub mod host;
pub mod ir;
pub mod library;
pub mod session;

pub use host::NonstopEditorHost;
pub use session::{NonstopEditorSession, Request, TrialKind};
