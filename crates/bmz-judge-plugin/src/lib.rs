//! WASM 判定プラグインの読み込みと呼び出し（ABI v0）。
//!
//! `bmz-gameplay` の判定エンジン（`plugin_rule`）が使う。つながっている範囲は `docs/rule.md`。
//! ABI の決まりは `docs/judge-plugin-abi.md`。
//!
//! 窓口は [`JudgeRuntime`] / [`JudgePlugin`] の 2 つの trait に閉じてあり、
//! 今の実装は [`WasmiRuntime`]（wasmi）だけ。あとで wasmtime などに替えても ABI は変わらない。

pub mod abi;
mod error;
mod wasmi_backend;

pub use abi::{
    ABI_VERSION, Candidate, CandidateOrder, ComboOp, Event, EventKind, GaugeBasis, GaugeBelow,
    GaugeFail, GaugeKind, GaugeScale, InputEdge, MissTimeMode, NoteEffect, NoteKind, NoteState,
    RawInputKind, Response, Rounding, RuleProfile, TimeMode, Verdict, Window,
};
pub use error::PluginError;
pub use wasmi_backend::WasmiRuntime;

/// 読み込みと実行の上限。既定値は [`Limits::default`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// `.wasm` ファイルの大きさの上限（バイト）。
    pub max_module_bytes: usize,
    /// 線形メモリの上限（バイト）。
    pub max_memory_bytes: usize,
    /// テーブルの要素数の上限。
    pub max_table_elements: usize,
    /// 読み込み（start 関数と `bmz_init`）に使える fuel。
    pub init_fuel: u64,
    /// `call` 1 回に使える fuel。
    pub call_fuel: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_module_bytes: 1024 * 1024,
            max_memory_bytes: 4 * 1024 * 1024,
            max_table_elements: 1024,
            init_fuel: 5_000_000,
            call_fuel: 200_000,
        }
    }
}

/// 読み込み済みのプラグイン 1 つ。
///
/// 同じ入力の列を同じ順で渡せば、同じ答えの列が返る（`reset` の後も同じ）。
pub trait JudgePlugin: Send {
    fn profile(&self) -> &RuleProfile;
    /// 出来事 1 つを渡して答えを受け取る。失敗した後は止まり、`reset` まで `Poisoned` を返す。
    fn call(&mut self, event: &Event) -> Result<Response, PluginError>;
    /// 最初の状態に戻す（再読み込みと同じ）。seek・リプレイの前に使う。
    fn reset(&mut self) -> Result<(), PluginError>;
    /// 直前の呼び出しで使った fuel。
    fn last_call_fuel(&self) -> u64;
}

/// `.wasm` を検査して [`JudgePlugin`] にする。
pub trait JudgeRuntime {
    fn load(&self, wasm: &[u8]) -> Result<Box<dyn JudgePlugin>, PluginError>;
}
