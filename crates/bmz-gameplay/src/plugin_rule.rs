//! 判定プラグインを `JudgeRule` として使うための包み（Issue #90）。
//!
//! プラグインの「規則の束」（A 表）は読み込み時に 1 回だけ読み、判定窓・ゲージ・スコア・
//! コンボの表に変える。出来事（B）の呼び出しは [`PluginRule::call`] 経由で、
//! `callback_mask` が立っている種類だけ判定エンジンが呼ぶ。
//!
//! 今つながっている範囲（それ以外を求めるプラグインは読み込みで断る）：
//! - 時間は連続の µs か、fps の刻み（`rounded_delta_us`）
//! - 呼ぶ出来事は Press と Miss だけ。ほかは表（ホスト）で処理する
//! - 一定間隔（Tick）、皿の向きでの押下、HCN の押し直しの出来事は使わない
//! - 答えの「ゲージ・点数・コンボの上書き」は [`overrides_of`] で `JudgementEvent` に載せる

use std::sync::{Arc, Mutex};

use bmz_chart::model::JudgeRankSpec;
use bmz_core::clear::{ClearType, GaugeType};
use bmz_core::judge::Judge;
use bmz_core::key_mode::RuleKeyMode;
use bmz_core::lane::LANE_COUNT;
use bmz_judge_plugin::{
    ComboOp, Event, EventKind, GaugeFail, GaugeKind, JudgePlugin, JudgeRuntime, MissTimeMode,
    PluginError, Response, Rounding, RuleProfile, TimeMode, Window,
};

use crate::gauge::{
    GaugeAutoShiftMode, GaugeProperty, GaugeRuntimeDefinition, GaugeState, SingleGaugeState,
};
use crate::judge::model::{ComboOverride, JudgeWindow, JudgeWindows, JudgementOverrides};
use crate::judge_id::{JudgeId, JudgeRule};
use crate::score::ScoreState;

/// 今つながっている出来事の種類。
pub const SUPPORTED_EVENTS: u32 = (1 << EventKind::Press as u32)
    | (1 << EventKind::RawInput as u32)
    | (1 << EventKind::Release as u32)
    | (1 << EventKind::Tick as u32)
    | (1 << EventKind::LongEnd as u32)
    | (1 << EventKind::Deadline as u32)
    | (1 << EventKind::Miss as u32)
    | (1 << EventKind::Mine as u32);

/// 答えの上書き（ゲージ・点数・コンボ）を、判定イベントに載せる形に直す。
pub fn overrides_of(response: &Response) -> JudgementOverrides {
    JudgementOverrides {
        gauge_delta: response.gauge_delta,
        gauge_basis: response.gauge_basis,
        score_delta: response.score_delta,
        combo: match response.combo_op {
            ComboOp::Default => ComboOverride::Table,
            ComboOp::Increment => ComboOverride::Increase,
            ComboOp::Hold => ComboOverride::Keep,
            ComboOp::Break => ComboOverride::Break,
        },
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PluginRuleError {
    #[error("{0}")]
    Plugin(#[from] PluginError),
    #[error("the plugin needs a feature that is not supported yet: {0}")]
    Unsupported(&'static str),
    #[error("the plugin has no gauge kind with id {0}")]
    UnknownGaugeKind(u16),
}

/// 読み込み済みのプラグイン 1 つ。複数の場所から共有する（呼び出しは 1 つずつ）。
pub struct PluginRule {
    id: String,
    wasm_sha256: String,
    profile: RuleProfile,
    plugin: Mutex<Box<dyn JudgePlugin>>,
    /// プラグインが答えで返した「次の締め切り」（絶対時刻 µs）。最後に返したものが有効。
    deadline: Mutex<Option<i64>>,
    /// 今の譜面の総ノーツ数。出来事の要求に付ける（0 = 未設定）。
    total_notes: std::sync::atomic::AtomicU32,
    /// 今の譜面の総判定数（LN 系の始点と終点を別々に数えた数）。要求の位置 32（0 = 未設定）。
    total_judgments: std::sync::atomic::AtomicU32,
    /// プレイヤーが選んだゲージの種類の `id`（0 = 選んでいない。宣言があれば既定の種類を使う）。
    gauge_kind: std::sync::atomic::AtomicU32,
}

impl std::fmt::Debug for PluginRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginRule")
            .field("id", &self.id)
            .field("rule_revision", &self.profile.rule_revision)
            .field("wasm_sha256", &self.wasm_sha256)
            .finish_non_exhaustive()
    }
}

impl PluginRule {
    /// `.wasm` の中身を検査して読み込み、今の版で使える機能だけか確かめる。
    pub fn load(
        id: &str,
        wasm: &[u8],
        wasm_sha256: &str,
        runtime: &dyn JudgeRuntime,
    ) -> Result<Arc<Self>, PluginRuleError> {
        let plugin = runtime.load(wasm)?;
        let profile = plugin.profile().clone();
        check_supported(&profile)?;
        Ok(Arc::new(Self {
            id: id.to_string(),
            wasm_sha256: wasm_sha256.to_string(),
            profile,
            plugin: Mutex::new(plugin),
            deadline: Mutex::new(None),
            total_notes: std::sync::atomic::AtomicU32::new(0),
            total_judgments: std::sync::atomic::AtomicU32::new(0),
            gauge_kind: std::sync::atomic::AtomicU32::new(0),
        }))
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn wasm_sha256(&self) -> &str {
        &self.wasm_sha256
    }

    /// 今の譜面の総ノーツ数を、以降の出来事の要求（位置 56）に付ける。
    pub fn set_total_notes(&self, total: u32) {
        self.total_notes.store(total, std::sync::atomic::Ordering::Relaxed);
    }

    /// 今の譜面の総判定数（LN / CN / HCN の始点と終点を別々に数えた数）を、以降の出来事の要求（位置 32）に付ける。
    pub fn set_total_judgments(&self, total: u32) {
        self.total_judgments.store(total, std::sync::atomic::Ordering::Relaxed);
    }

    /// プレイヤーが選んだゲージの種類を決める（`None` = 既定）。宣言に無い `id` は断る。
    /// プレイを始める前に呼ぶ。プラグインが種類を宣言していないときは、`None` だけ受け付ける。
    pub fn set_gauge_kind(&self, id: Option<u16>) -> Result<(), PluginRuleError> {
        if let Some(id) = id
            && self.profile.gauge_kind(id).is_none()
        {
            return Err(PluginRuleError::UnknownGaugeKind(id));
        }
        self.gauge_kind.store(u32::from(id.unwrap_or(0)), std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    /// 今のプレイで使うゲージの種類（選んだもの、無ければ既定）。宣言が無いプラグインでは `None`。
    pub fn selected_gauge_kind(&self) -> Option<&GaugeKind> {
        let chosen = self.gauge_kind.load(std::sync::atomic::Ordering::Relaxed);
        u16::try_from(chosen)
            .ok()
            .and_then(|id| self.profile.gauge_kind(id))
            .or_else(|| self.profile.default_gauge_kind())
    }

    pub fn rule_revision(&self) -> u32 {
        self.profile.rule_revision
    }

    pub fn profile(&self) -> &RuleProfile {
        &self.profile
    }

    pub fn wants(&self, kind: EventKind) -> bool {
        self.profile.wants(kind)
    }

    /// 出来事を 1 つ渡して答えを受け取る。失敗した後は `reset` まで失敗し続ける。
    pub fn call(&self, event: &Event) -> Result<Response, PluginError> {
        let mut plugin = self.plugin.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let total = self.total_notes.load(std::sync::atomic::Ordering::Relaxed);
        let judgments = self.total_judgments.load(std::sync::atomic::Ordering::Relaxed);
        let kind = self.selected_gauge_kind().map_or(0, |k| u32::from(k.id));
        let response = if (event.total_notes == 0 && total != 0)
            || (event.total_judgments == 0 && judgments != 0)
            || (event.gauge_kind == 0 && kind != 0)
        {
            let mut stamped = event.clone();
            if stamped.total_notes == 0 {
                stamped.total_notes = total;
            }
            if stamped.total_judgments == 0 {
                stamped.total_judgments = judgments;
            }
            if stamped.gauge_kind == 0 {
                stamped.gauge_kind = kind;
            }
            plugin.call(&stamped)?
        } else {
            plugin.call(event)?
        };
        *self.deadline.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) =
            response.next_deadline_us;
        Ok(response)
    }

    /// 次の締め切り（絶対時刻 µs）。`Deadline` を受けるプラグインだけが持つ。
    pub fn pending_deadline(&self) -> Option<i64> {
        if !self.wants(EventKind::Deadline) {
            return None;
        }
        *self.deadline.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// 候補に渡す「入力 − ノーツ」（µs）。`time_mode = 1` のときは、ノーツ側を `note_round`、
    /// 入力側を `input_round` で fps の刻みに丸めてから引く（丸めは整数で行う）。
    pub fn rounded_delta_us(&self, input_us: i64, note_us: i64) -> i64 {
        match self.profile.time_mode {
            TimeMode::Continuous => input_us - note_us,
            TimeMode::Frame { fps_num, fps_den } => {
                frame_time_us(input_us, fps_num, fps_den, self.profile.input_round)
                    - frame_time_us(note_us, fps_num, fps_den, self.profile.note_round)
            }
        }
    }

    /// ノーツを見逃しにする最初の時刻（`judge_time >= この値` で見逃し）。
    ///
    /// `bad_slow_us` は、そのレーンの BAD の遅い側の窓（`MissTimeMode::AfterBadWindow` の基準）。
    pub fn miss_time_us(&self, note_us: i64, bad_slow_us: i64) -> i64 {
        match self.profile.miss_time_mode {
            MissTimeMode::AfterBadWindow => note_us.saturating_add(bad_slow_us).saturating_add(1),
            MissTimeMode::Fixed(after) => note_us.saturating_add(i64::from(after)),
            MissTimeMode::InputClosed => {
                // 丸めた「入力 − ノーツ」が BAD の遅い側の窓を超える最初の時刻を、二分探索で求める
                // （丸めは単調なので、整数だけで同じ結果になる）。
                let beyond = |t: i64| self.rounded_delta_us(t, note_us) > bad_slow_us;
                let mut lo = note_us;
                let mut hi = note_us.saturating_add(bad_slow_us).saturating_add(10_000_000);
                if !beyond(hi) {
                    return hi;
                }
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    if beyond(mid) {
                        hi = mid;
                    } else {
                        lo = mid + 1;
                    }
                }
                lo
            }
        }
    }

    /// RawInput の答えの辺に許す、いちばん後ろの時刻。連続の時間では入力の時刻そのもの
    /// （後ろの時刻は断る）。`time_mode = 1` では、入力が入る刻みの終わり（次の刻みの境目）まで。
    /// 後ろの辺は、その時刻に達してから処理する（`run_plugin_deadline`）。
    pub fn latest_edge_us(&self, input_us: i64) -> i64 {
        match self.profile.time_mode {
            TimeMode::Continuous => input_us,
            TimeMode::Frame { fps_num, fps_den } => {
                let denom = 1_000_000_i128 * i128::from(fps_den);
                let frame = (i128::from(input_us) * i128::from(fps_num)).div_euclid(denom) + 1;
                (frame * denom).div_euclid(i128::from(fps_num)) as i64
            }
        }
    }

    /// 見逃しの出来事に付ける時刻。今までの決め方では処理した時刻、新しい決め方では見逃しの時刻
    /// （処理のまとめ方に依存しない）。
    pub fn miss_event_time_us(&self, processed_us: i64, miss_us: i64) -> i64 {
        match self.profile.miss_time_mode {
            MissTimeMode::AfterBadWindow => processed_us,
            _ => miss_us,
        }
    }

    /// 最初の状態に戻す。
    pub fn reset(&self) -> Result<(), PluginError> {
        *self.deadline.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        self.plugin.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).reset()
    }

    /// 表から作る判定窓（鍵盤・皿で同じ）。
    pub fn windows(&self) -> JudgeWindows {
        let note = to_judge_window(&self.profile.windows);
        let long_end = if self.profile.long_end_windows[0] == Window::default() {
            note
        } else {
            to_judge_window(&self.profile.long_end_windows)
        };
        JudgeWindows {
            note,
            scratch: note,
            long_note_end: long_end,
            long_scratch_end: long_end,
            long_note_end_fast: None,
            long_scratch_end_fast: None,
            long_note_release_margin_us: 0,
            long_scratch_release_margin_us: 0,
        }
    }

    /// 表から作るゲージ（1 本だけ）。プラグインがゲージの種類を宣言していれば、選んだ種類（無ければ既定）の
    /// 値で作る。宣言が無いときは基本のプロファイルの値で、`gauge_death` のときは 0 で終了する型にする。
    pub fn gauge_state(&self) -> GaugeState {
        let p = &self.profile;
        let percent = |v: i32| v as f32 / 100.0;
        let definition = if let Some(kind) = self.selected_gauge_kind() {
            // スキンに見せる型とクリアランプは、種類が決める（回復型 = Normal 系、生存型 = Hard 系など）。
            let (gauge_type, clear_type) = display_gauge(kind.display);
            GaugeRuntimeDefinition {
                gauge_type,
                clear_type: Some(clear_type),
                min: percent(kind.min),
                max: percent(kind.max),
                init: percent(kind.initial),
                border: percent(kind.border),
                death: match kind.fail {
                    GaugeFail::Below(x) => percent(x),
                    GaugeFail::Never | GaugeFail::AtZero => 0.0,
                },
                values: kind.gauge_delta.map(percent),
                guts: &[],
                fail_on_floor: Some(kind.fail != GaugeFail::Never),
                display_step: percent(kind.display_step),
                legacy: None,
                units: None,
            }
        } else {
            let (gauge_type, clear_type) = if p.gauge_death {
                (GaugeType::Hard, ClearType::Hard)
            } else {
                (GaugeType::Normal, ClearType::Normal)
            };
            GaugeRuntimeDefinition {
                gauge_type,
                clear_type: Some(clear_type),
                min: percent(p.gauge_min),
                max: percent(p.gauge_max),
                init: percent(p.gauge_initial),
                border: percent(p.gauge_border),
                death: 0.0,
                values: p.gauge_delta.map(percent),
                guts: &[],
                fail_on_floor: None,
                display_step: 0.0,
                legacy: None,
                units: None,
            }
        };
        let gauge_type = definition.gauge_type;
        GaugeState {
            selected: gauge_type,
            original: gauge_type,
            auto_shift: false,
            auto_shift_mode: GaugeAutoShiftMode::Off,
            bottom_shiftable_gauge: GaugeType::AssistEasy,
            configured_assist_easy_equal_damage: false,
            assist_easy_equal_damage: false,
            gauges: vec![SingleGaugeState {
                value: definition.init,
                legacy_hp: None,
                definition,
                death_point: None,
            }],
            reached_zero: false,
        }
    }

    /// 表のコンボ・点数を載せた採点の状態。
    pub fn score_state(&self) -> ScoreState {
        ScoreState {
            lane_scores: Some(Box::new([crate::score::LaneScore::default(); LANE_COUNT])),
            combo_break_mask: Some(self.profile.combo_break_mask as u8),
            point_table: Some(self.profile.score_table),
            ..Default::default()
        }
    }
}

/// ゲージの種類の `display`（0〜4）から、スキンに見せるゲージの型とクリアランプを決める。
/// ランプは、同じ型の内蔵ゲージのクリアランプ（ASSIST EASY の型は LIGHT ASSIST EASY）に合わせる。
fn display_gauge(display: u8) -> (GaugeType, ClearType) {
    match display {
        0 => (GaugeType::AssistEasy, ClearType::LightAssistEasy),
        1 => (GaugeType::Easy, ClearType::Easy),
        2 => (GaugeType::Normal, ClearType::Normal),
        3 => (GaugeType::Hard, ClearType::Hard),
        _ => (GaugeType::ExHard, ClearType::ExHard),
    }
}

/// `t_us` を fps の刻みに丸めて、µs に戻した値。刻み `n` の時刻は `n × 1_000_000 × den / num`（切り捨て）。
pub fn frame_time_us(t_us: i64, fps_num: u32, fps_den: u32, rounding: Rounding) -> i64 {
    let numer = i128::from(t_us) * i128::from(fps_num);
    let denom = 1_000_000_i128 * i128::from(fps_den);
    let frame = match rounding {
        Rounding::Floor => numer.div_euclid(denom),
        Rounding::Ceil => -((-numer).div_euclid(denom)),
        Rounding::Nearest => (2 * numer + denom).div_euclid(2 * denom),
    };
    (frame * denom).div_euclid(i128::from(fps_num)) as i64
}

fn to_judge_window(w: &[Window; 5]) -> JudgeWindow {
    let [pg, gr, gd, bad, poor] = *w;
    let bad = if bad == Window::default() { gd } else { bad };
    let empty_poor = if poor == Window::default() { bad } else { poor };
    let slow = [pg.late_us as i64, gr.late_us as i64, gd.late_us as i64];
    let fast = [pg.early_us as i64, gr.early_us as i64, gd.early_us as i64];
    JudgeWindow {
        pgreat_us: slow[0],
        great_us: slow[1],
        good_us: slow[2],
        bad_fast_us: bad.early_us as i64,
        bad_slow_us: bad.late_us as i64,
        empty_poor_fast_us: empty_poor.early_us as i64,
        empty_poor_slow_us: empty_poor.late_us as i64,
        fast_bands: (fast != slow).then_some(fast),
    }
}

fn check_supported(profile: &RuleProfile) -> Result<(), PluginRuleError> {
    if profile.callback_mask & !SUPPORTED_EVENTS != 0 {
        return Err(PluginRuleError::Unsupported(
            "callback_mask has an event that is not supported yet",
        ));
    }
    if profile.tick_interval_us != 0 && !profile.wants(EventKind::Tick) {
        // 間隔の Tick は、プラグインが答えを返す（ゲージの増減を決める）ものだけ。
        return Err(PluginRuleError::Unsupported("tick interval without Tick"));
    }
    if profile.tick_interval_us == 0 && profile.wants(EventKind::Tick) {
        return Err(PluginRuleError::Unsupported("Tick without tick_interval_us"));
    }
    if profile.scratch_by_direction && !profile.wants(EventKind::RawInput) {
        // 向きの変わり目を押下にする変換は、RawInput を受けるプラグインだけが行う。
        return Err(PluginRuleError::Unsupported("scratch by direction without RawInput"));
    }
    if profile.combo_ln_mode != 0 {
        return Err(PluginRuleError::Unsupported("combo_ln_mode other than 0"));
    }
    if profile.windows[0] == Window::default() {
        return Err(PluginRuleError::Unsupported("empty PGREAT window"));
    }
    Ok(())
}

impl JudgeRule for PluginRule {
    fn judge_id(&self) -> JudgeId {
        JudgeId::Plugin { id: self.id.clone(), rule_revision: self.profile.rule_revision }
    }

    fn base_windows(&self, _key_mode: RuleKeyMode) -> JudgeWindows {
        self.windows()
    }

    /// プラグインの窓は `#RANK` で変わらない。
    fn rank_percent(&self, _spec: Option<JudgeRankSpec>, _key_mode: RuleKeyMode) -> i32 {
        100
    }

    fn ranked_windows(
        &self,
        base: JudgeWindows,
        _percent: i32,
        _key_mode: RuleKeyMode,
    ) -> JudgeWindows {
        base
    }

    fn empty_poor_breaks_combo(&self, _key_mode: RuleKeyMode) -> bool {
        self.profile.combo_break_mask & (1 << Judge::EmptyPoor as u32 as usize) != 0
    }

    fn bad_consumes_note(&self, _key_mode: RuleKeyMode) -> bool {
        self.profile.early_bad_consumes
    }

    /// プラグインのゲージは `#TOTAL` を使わない。
    fn default_gauge_total(&self, _total_notes: u32) -> f64 {
        0.0
    }

    fn gauge_property(
        &self,
        key_mode: RuleKeyMode,
        explicit: Option<GaugeProperty>,
    ) -> GaugeProperty {
        explicit.unwrap_or_else(|| GaugeProperty::from_keymode(key_mode))
    }
}

#[cfg(test)]
#[path = "plugin_rule_gauge_tests.rs"]
mod gauge_tests;
