use thiserror::Error;

/// プラグインの読み込み・呼び出しの失敗。本体は落とさず、この値で返す。
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PluginError {
    #[error("wasm file is too large ({size} bytes, limit {limit})")]
    ModuleTooLarge { size: usize, limit: usize },
    #[error("invalid wasm module: {0}")]
    InvalidModule(String),
    #[error("plugin imports `{module}.{name}`; ABI v0 modules must not import anything")]
    ImportNotAllowed { module: String, name: String },
    #[error("plugin export `{0}` is missing")]
    MissingExport(&'static str),
    #[error("plugin export `{0}` has the wrong type")]
    WrongExportType(&'static str),
    #[error("ABI version mismatch (host {host}, plugin {plugin})")]
    AbiVersionMismatch { host: i32, plugin: i32 },
    #[error("bad io buffer: {0}")]
    BadIoBuffer(&'static str),
    #[error("plugin memory is above the limit")]
    MemoryLimit,
    #[error("plugin ran out of fuel")]
    OutOfFuel,
    #[error("plugin trapped: {0}")]
    Trap(String),
    #[error("plugin returned error code {0}")]
    PluginStatus(i32),
    #[error("invalid rule profile: {0}")]
    InvalidProfile(&'static str),
    #[error("invalid response: {0}")]
    InvalidResponse(&'static str),
    #[error("too many candidates ({0})")]
    TooManyCandidates(usize),
    #[error("plugin instance is stopped after an error; call reset()")]
    Poisoned,
}
