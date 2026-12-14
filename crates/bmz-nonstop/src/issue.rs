//! セットの検査・合成で見つかった問題。
//!
//! 文言は画面側（i18n）が `IssueKind` から作る。ここの `Display` は開発者向けの英語。

use bmz_core::lane::KeyMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// 通しプレイを始められない。
    Error,
    /// 始められるが、意図と違う結果になりうる。
    Warning,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    pub severity: Severity,
    /// 問題のある曲（0始まり）。
    pub track: Option<usize>,
    /// 問題のあるつなぎ（`i` は曲 `i` と `i + 1` の間）。
    pub join: Option<usize>,
    /// セット全体の時刻（ms）。
    pub set_time_ms: Option<i64>,
    pub kind: IssueKind,
}

impl Issue {
    pub fn error(kind: IssueKind) -> Self {
        Self { severity: Severity::Error, track: None, join: None, set_time_ms: None, kind }
    }

    pub fn warning(kind: IssueKind) -> Self {
        Self { severity: Severity::Warning, track: None, join: None, set_time_ms: None, kind }
    }

    pub fn at_track(mut self, track: usize) -> Self {
        self.track = Some(track);
        self
    }

    pub fn at_join(mut self, join: usize) -> Self {
        self.join = Some(join);
        self
    }

    pub fn at_set_time(mut self, set_time_ms: i64) -> Self {
        self.set_time_ms = Some(set_time_ms);
        self
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(track) = self.track {
            write!(f, "track {}: ", track + 1)?;
        }
        if let Some(join) = self.join {
            write!(f, "join {}-{}: ", join + 1, join + 2)?;
        }
        write!(f, "{}", self.kind)?;
        if let Some(ms) = self.set_time_ms {
            write!(f, " (at {ms} ms)")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum IssueKind {
    // ---- セットの形 ----
    #[error("the set has no songs")]
    EmptySet,
    #[error("too many songs: {count} (max {max})")]
    TooManyTracks { count: usize, max: usize },
    #[error("set id must be 1-64 ASCII letters, digits, '_' or '-'")]
    InvalidSetId,
    #[error("chart sha256 must be 64 hex digits")]
    InvalidSha256,
    #[error("chart md5 must be empty or 32 hex digits")]
    InvalidMd5,
    #[error("the used range is empty or inverted (in {in_ms} ms, out {out_ms} ms)")]
    EmptyRange { in_ms: i64, out_ms: i64 },
    #[error("the used range starts before the chart (in {in_ms} ms)")]
    NegativeRangeStart { in_ms: i64 },
    #[error("song gain {gain_db} dB is out of range")]
    GainOutOfRange { gain_db: f64 },
    #[error("TOTAL scale {scale} is out of range")]
    TotalScaleOutOfRange { scale: f64 },
    #[error("overlap {overlap_ms} ms is out of range (max {max_ms} ms)")]
    OverlapOutOfRange { overlap_ms: i64, max_ms: i64 },
    #[error("gap {gap_ms} ms is out of range (max {max_ms} ms)")]
    GapOutOfRange { gap_ms: i64, max_ms: i64 },
    #[error("chart hand-off {handoff_ms} ms is outside the {overlap_ms} ms overlap")]
    HandoffOutsideOverlap { handoff_ms: i64, overlap_ms: i64 },
    #[error(
        "transitions must be empty or one fewer than songs (expected {expected}, got {actual})"
    )]
    TransitionCountMismatch { expected: usize, actual: usize },
    #[error("a fixed #RANDOM branch contains a negative value")]
    InvalidRandomBranch,

    // ---- 編集中の確認 ----
    #[error("the song is not in the library")]
    SongMissing,
    #[error("the used range starts at {in_ms} ms, but the chart ends at {chart_end_ms} ms")]
    RangeOutsideChart { in_ms: i64, chart_end_ms: i64 },

    // ---- 合成 ----
    #[error("the loaded chart does not match the set (expected {expected}, got {actual})")]
    ChartIdentityMismatch { expected: String, actual: String },
    #[error("loaded chart count {actual} differs from the song count {expected}")]
    ChartCountMismatch { expected: usize, actual: usize },
    #[error("key mode {chart:?} differs from the set's {set:?}")]
    KeyModeMismatch { set: KeyMode, chart: KeyMode },
    #[error("long note crosses a chart hand-off or cut")]
    LongNoteCrossesHandoff,
    #[error("long note crosses the edge of the used range")]
    LongNoteCrossesRange,
    #[error("scratch free zones are not supported in a nonstop mix")]
    UnsupportedFreeZone,
    #[error("conditional charts are not supported in a nonstop mix")]
    UnsupportedConditional,
    #[error("the set has no playable notes")]
    NoPlayableNotes,
    #[error("judge rank of this chart is approximated as NORMAL for the averaged judge rule")]
    JudgeRankApproximated,
}
