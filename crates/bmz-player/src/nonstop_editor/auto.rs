//! おまかせ生成のページの状態。egui を持たない。
//!
//! 設定・条件に合う曲数・生成中の印・できた案を持つ。案は「この案を適用」するまでセットを変えない。
//! 数える・生成する・差分を替える仕事は世代つきでワーカーへ頼み、古い世代の結果は使わない。

use bmz_core::lane::KeyMode;
use bmz_nonstop::{GenerateError, Generated, MixPlan, ShiftDirection};

use super::generate::{AutoSettings, CountSummary};

/// 設定を変えてから、条件に合う曲数を数え直すまでの待ち（秒）。
pub const COUNT_DEBOUNCE_S: f64 = 0.3;

/// できた案。
#[derive(Debug, Clone)]
pub struct AutoResult {
    /// 案を作ったときのセットの内容（曲・つなぎ・鍵盤モード）。変わっていたら適用しない。
    pub base_hash: String,
    pub generated: Generated,
}

/// 画面に出す短い知らせ。文言は画面側が作る。
#[derive(Debug, Clone, PartialEq)]
pub enum AutoMessage {
    Failed(GenerateError),
    /// ライブラリを開けないなど（開発者向けの英語）。
    LibraryFailed(String),
    /// 案を作ってからセットが変わったので、適用しなかった。
    Stale,
    /// 部分的なおまかせには、曲のあるセットが要る。
    NeedSongs,
    /// 範囲の指定がセットの外。
    BadRange,
    Applied,
    /// 別のセットとして作った（元のセットは残っている）。
    AppliedAsNewSet,
    Shifted {
        direction: ShiftDirection,
        changed: usize,
        unchanged: usize,
    },
}

#[derive(Debug, Clone, Default)]
pub struct AutoState {
    pub settings: AutoSettings,
    pub(super) generation: u64,
    pub(super) count: Option<CountSummary>,
    pub(super) count_for: Option<String>,
    pub(super) count_inflight: Option<(u64, String)>,
    pub(super) seen_hash: Option<String>,
    pub(super) seen_at: f64,
    pub(super) generating: Option<(u64, String)>,
    pub(super) shifting: Option<(u64, String, ShiftDirection)>,
    pub(super) result: Option<AutoResult>,
    /// 直近に適用した案の譜面（新しい順に最大 [`super::generate::RECENT_SETS`] 件）。
    pub(super) recent_sets: Vec<Vec<String>>,
    pub(super) message: Option<AutoMessage>,
}

impl AutoState {
    pub fn count(&self) -> Option<CountSummary> {
        self.count
    }

    pub fn counting(&self) -> bool {
        self.count_inflight.is_some()
    }

    pub fn generating(&self) -> bool {
        self.generating.is_some()
    }

    pub fn shifting(&self) -> bool {
        self.shifting.is_some()
    }

    pub fn busy(&self) -> bool {
        self.generating() || self.shifting()
    }

    pub fn result(&self) -> Option<&AutoResult> {
        self.result.as_ref()
    }

    pub fn message(&self) -> Option<&AutoMessage> {
        self.message.as_ref()
    }

    /// 直近の案の譜面をまとめた一覧（生成の「選ばれにくくする」に渡す）。
    pub(super) fn recent_shas(&self) -> Vec<String> {
        self.recent_sets.iter().flatten().cloned().collect()
    }

    pub(super) fn remember(&mut self, shas: Vec<String>) {
        self.recent_sets.insert(0, shas);
        self.recent_sets.truncate(super::generate::RECENT_SETS);
    }
}

/// 条件に合う曲数が変わる設定の識別。
pub(super) fn count_key(settings: &AutoSettings, key_mode: KeyMode) -> String {
    format!(
        "{:?}|{:?}|{}|{}|{:?}|{:?}|{:?}",
        key_mode,
        settings.families,
        settings.genre_text,
        settings.near_genres,
        settings.level_enabled,
        settings.level_low,
        settings.level_high,
    )
}

/// セットの内容（曲・つなぎ・鍵盤モード）の識別。案が古くなったかを調べるのに使う。
pub(super) fn base_hash(plan: &MixPlan) -> String {
    serde_json::to_string(&(&plan.tracks, &plan.transitions, plan.key_mode)).unwrap_or_default()
}
