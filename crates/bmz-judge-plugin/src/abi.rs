//! ABI v0 のデータ形式（`docs/judge-plugin-abi.md` と同じ内容）。
//!
//! すべて little-endian・固定長。浮動小数点は使わない（固定小数点の整数のみ）。

use bmz_core::judge::{Judge, TimingSide};
use bmz_core::lane::Lane;

use crate::error::PluginError;

pub const ABI_VERSION: i32 = 0;

/// プラグインの入出力バッファ（`bmz_io_ptr`）の中の配置。
pub const REQUEST_OFFSET: usize = 0;
pub const RESPONSE_OFFSET: usize = 1024;
pub const MIN_IO_LEN: usize = 2048;
pub const MAX_IO_LEN: usize = 64 * 1024;

pub const PROFILE_WORDS: usize = 64;
pub const PROFILE_BYTES: usize = PROFILE_WORDS * 4;
/// ゲージの種類の一覧（Issue #145）を置く位置（答えの先頭からのバイト数）と、`bmz_init` の答えの全長。
/// 基本のプロファイル（64 語）のあとから答えの終わりまでを、一覧の領域として読む。
pub const GAUGE_KINDS_OFFSET: usize = PROFILE_BYTES;
pub const PROFILE_AREA_BYTES: usize = RESPONSE_OFFSET;
/// 宣言できるゲージの種類の数の上限。
pub const MAX_GAUGE_KINDS: usize = 8;
/// 一覧の先頭（語の数）。語 0 = 種類の数、語 1 = 既定の種類の添字、残りは予約（0）。
pub const GAUGE_KIND_HEADER_WORDS: usize = 8;
/// 種類 1 つの語の数と、名前のバイト数（語 0〜5）。
pub const GAUGE_KIND_WORDS: usize = 22;
pub const GAUGE_KIND_NAME_BYTES: usize = 24;
/// 種類の `id` の範囲（0 は「選んでいない」）。
pub const GAUGE_KIND_ID_MAX: i32 = 65_535;
pub const HOST_INFO_BYTES: usize = 16;

pub const REQUEST_HEADER_BYTES: usize = 64;
pub const CANDIDATE_BYTES: usize = 32;
pub const MAX_CANDIDATES: usize = 16;

pub const RESPONSE_HEADER_BYTES: usize = 64;
pub const EDGE_BYTES: usize = 16;
pub const MAX_EDGES: usize = 8;

/// 判定の種類は `bmz-core` の 6 つで固定（PG, GR, GD, BAD, POOR, 空 POOR の順）。
pub const JUDGE_COUNT: usize = 6;
/// プロファイルの判定窓の数（PG, GR, GD, BAD, POOR）。
pub const WINDOW_COUNT: usize = 5;

pub const NO_DEADLINE: i64 = -1;
/// 条件つきのゲージ量のしきい値の上限（ゲージ 100% = 10000）。
pub const GAUGE_BELOW_MAX: i32 = 10_000;

// ---- 出来事の種類 ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum EventKind {
    /// 生の入力（鍵盤・皿）。プラグインが押下・離しに直す。
    RawInput = 1,
    Press = 2,
    Release = 3,
    /// ノーツの見逃しの時刻に達した。
    Miss = 4,
    /// LN / CN / HCN の終端に達した（離した・押し続けた・猶予切れ）。
    LongEnd = 5,
    /// LN / CN / HCN の一定間隔。
    Tick = 6,
    Mine = 7,
    /// 「次の締め切り」の時刻に達した（ノーツの変化は無い）。
    Deadline = 8,
}

impl EventKind {
    pub const ALL: [EventKind; 8] = [
        EventKind::RawInput,
        EventKind::Press,
        EventKind::Release,
        EventKind::Miss,
        EventKind::LongEnd,
        EventKind::Tick,
        EventKind::Mine,
        EventKind::Deadline,
    ];

    pub const fn bit(self) -> u32 {
        1 << (self as u32)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum NoteKind {
    Normal = 0,
    Ln = 1,
    Cn = 2,
    Hcn = 3,
    Mine = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum NoteState {
    Unjudged = 0,
    /// LN 系で始点を判定して押している途中。
    Holding = 1,
    Judged = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum RawInputKind {
    Down = 0,
    Up = 1,
    /// 皿などの連続入力。`Event::value` に符号つきの動き（向きと量）。
    Analog = 2,
}

pub mod event_flags {
    /// 出来事の時点でそのレーンを押している。
    pub const HOLDING: u32 = 1 << 0;
}

// ---- プロファイル（`bmz_init` の答え。64 語の i32）----

pub mod word {
    pub const ABI_VERSION: usize = 0;
    pub const RULE_REVISION: usize = 1;
    pub const CALLBACK_MASK: usize = 2;
    pub const TIME_MODE: usize = 3;
    pub const FPS_NUM: usize = 4;
    pub const FPS_DEN: usize = 5;
    pub const NOTE_ROUND: usize = 6;
    pub const INPUT_ROUND: usize = 7;
    pub const CAND_EARLY_US: usize = 8;
    pub const CAND_LATE_US: usize = 9;
    pub const CAND_MAX: usize = 10;
    pub const TIE_BREAK: usize = 11;
    pub const INCLUDE_JUDGED: usize = 12;
    pub const EARLY_BAD_CONSUMES: usize = 13;
    pub const EMPTY_POOR_FLAGS: usize = 14;
    /// 見逃しの時刻の決め方（`MissTimeMode`）。0 = 従来。
    pub const MISS_TIME_MODE: usize = 15;
    pub const WINDOWS: usize = 16; // 5 組 × (early, late) = 10 語（16..26）
    pub const LONG_END_WINDOWS: usize = 26; // 10 語（26..36）
    pub const GAUGE_DELTA: usize = 36; // 6 語（36..42）
    pub const GAUGE_INITIAL: usize = 42;
    pub const GAUGE_MIN: usize = 43;
    pub const GAUGE_MAX: usize = 44;
    pub const GAUGE_BORDER: usize = 45;
    pub const GAUGE_DEATH: usize = 46;
    /// `miss_time_mode = 2` のときの、ノーツの時刻から見逃しまでの時間（µs）。
    pub const MISS_AFTER_US: usize = 47;
    pub const SCORE_TABLE: usize = 48; // 6 語（48..54）
    pub const COMBO_BREAK_MASK: usize = 54;
    pub const COMBO_LN_MODE: usize = 55;
    pub const SCRATCH_MODE: usize = 56;
    pub const SCRATCH_STOP_US: usize = 57;
    pub const TICK_INTERVAL_US: usize = 58;
    pub const TICK_ORIGIN: usize = 59;
    pub const TICK_HOLD_MASK: usize = 60;
    pub const HCN_REPRESS_MODE: usize = 61;
    /// 候補の並び順（`CandidateOrder`）。0 = 従来（古い順）。
    pub const CANDIDATE_ORDER: usize = 62;
    /// Tick の位相（µs、符号つき）。Tick の時刻 = 基準 + 位相 + 間隔 × k。
    pub const TICK_PHASE_US: usize = 63;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeMode {
    /// 連続の時間（µs）。
    Continuous,
    /// 一定の fps の刻みに丸めてから判定する。
    Frame { fps_num: u32, fps_den: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    Floor,
    Nearest,
    Ceil,
}

/// 見逃しの時刻の決め方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissTimeMode {
    /// ノーツの時刻 + BAD の遅い側の窓を過ぎたとき（今までの動き）。
    AfterBadWindow,
    /// 入力を受け付けられなくなる最初の瞬間（`time_mode = 1` では、刻みの境目）。
    /// 丸めた「入力 − ノーツ」が BAD の遅い側の窓を超える最初の時刻。
    InputClosed,
    /// ノーツの時刻 + `miss_after_us`。
    Fixed(u32),
}

/// 入力に対して渡す候補の並び順。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateOrder {
    /// ノーツの時刻の古い順（今までの動き）。範囲の中の古い方から `candidate_max` 個。
    Oldest,
    /// 入力との距離（丸めた |入力 − ノーツ|）が近い順。範囲の中の近い方から `candidate_max` 個。
    /// 同じ距離は `tie_break` に従う。
    Nearest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Window {
    pub early_us: i32,
    pub late_us: i32,
}

/// プレイ開始時に 1 回だけ読む「規則の束」。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleProfile {
    pub rule_revision: u32,
    /// 立っている出来事の種類（`EventKind::bit`）だけプラグインを呼ぶ。立っていない種類は表で処理する。
    pub callback_mask: u32,
    pub time_mode: TimeMode,
    pub note_round: Rounding,
    pub input_round: Rounding,
    pub candidate_early_us: u32,
    pub candidate_late_us: u32,
    pub candidate_max: u32,
    pub candidate_order: CandidateOrder,
    pub miss_time_mode: MissTimeMode,
    /// 同じ距離のとき: false = 古い方、true = 新しい方。
    pub tie_prefers_newer: bool,
    pub include_judged: bool,
    pub early_bad_consumes: bool,
    pub empty_poor_on_no_candidate: bool,
    pub windows: [Window; WINDOW_COUNT],
    pub long_end_windows: [Window; WINDOW_COUNT],
    pub gauge_delta: [i32; JUDGE_COUNT],
    pub gauge_initial: i32,
    pub gauge_min: i32,
    pub gauge_max: i32,
    pub gauge_border: i32,
    pub gauge_death: bool,
    pub score_table: [i32; JUDGE_COUNT],
    pub combo_break_mask: u32,
    pub combo_ln_mode: u32,
    pub scratch_by_direction: bool,
    pub scratch_stop_us: u32,
    pub tick_interval_us: u32,
    /// `tick_origin` が 1（絶対時刻）または 2（絶対時刻 + frame の格子）。
    pub tick_origin_absolute: bool,
    /// `tick_origin = 2`：Tick の時刻を、次の刻みの境目（`time_mode = 1`）に切り上げる。
    pub tick_frame_grid: bool,
    pub tick_phase_us: i32,
    pub tick_hold_mask: u32,
    pub hcn_repress_event: bool,
    /// プラグインが宣言したゲージの種類（Issue #145）。空 = 宣言なし（今までの 1 本のゲージだけ）。
    pub gauge_kinds: Vec<GaugeKind>,
    /// `gauge_kinds` の既定の種類の添字（宣言が無いときは 0）。
    pub default_gauge_kind: usize,
}

/// ゲージの失敗の決め方（種類ごと）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GaugeFail {
    /// 失敗しない（回復型）。値は下限（`min`）までしか下がらない。
    Never,
    /// 値が 0 以下になったら失敗（生存型）。
    AtZero,
    /// 更新後の値がこの値（1/10000）**未満**なら 0 にして失敗する。ちょうどこの値なら続く。
    Below(i32),
}

/// プラグインが宣言するゲージの種類 1 つ（プレイヤーが選ぶ単位）。値は 1/10000（10000 = 100%）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GaugeKind {
    /// 記録と選択の保存に使う番号（1〜65535、プラグインの中で一意）。要求の位置 60 にも載る。
    pub id: u16,
    /// 選択肢に出す名前（UTF-8、24 バイトまで）。
    pub name: String,
    /// スキンがどの型のゲージとして見せるか（`GaugeType` の 0 = ASSIST EASY … 4 = EX-HARD）。
    /// クリアランプも、この型のランプになる。
    pub display: u8,
    pub initial: i32,
    pub min: i32,
    pub max: i32,
    /// クリアの値。曲の終わりに、失敗していなくてこの値以上ならクリア。
    pub border: i32,
    pub fail: GaugeFail,
    /// 表示の丸めの刻み（1/10000）。表示する値を刻みの倍数に切り捨てる。0 = 丸めない。
    pub display_step: i32,
    /// 判定ごとのゲージの増減（§1 の番号順、1/10000）。
    pub gauge_delta: [i32; JUDGE_COUNT],
}

impl RuleProfile {
    /// 種類の `id` から、宣言された種類を探す。
    pub fn gauge_kind(&self, id: u16) -> Option<&GaugeKind> {
        self.gauge_kinds.iter().find(|k| k.id == id)
    }

    /// 既定の種類（宣言があるときだけ）。
    pub fn default_gauge_kind(&self) -> Option<&GaugeKind> {
        self.gauge_kinds.get(self.default_gauge_kind)
    }
}

fn decode_gauge_kinds(
    area: &[u8],
    base: &[i32; PROFILE_WORDS],
) -> Result<(Vec<GaugeKind>, usize), PluginError> {
    let bad = PluginError::InvalidProfile;
    let rd = |i: usize| i32::from_le_bytes(area[i * 4..i * 4 + 4].try_into().unwrap());
    let count = rd(0);
    let default = rd(1);
    let used_words = if count > 0 {
        GAUGE_KIND_HEADER_WORDS + count as usize * GAUGE_KIND_WORDS
    } else {
        GAUGE_KIND_HEADER_WORDS
    };
    if !(0..=MAX_GAUGE_KINDS as i32).contains(&count) {
        return Err(bad("gauge kind count is out of range"));
    }
    // 使っていない語（見出しの予約と、宣言した種類のあとの領域）は 0。
    let header_ok = (2..GAUGE_KIND_HEADER_WORDS).all(|i| rd(i) == 0);
    let tail_ok = area[used_words * 4..].iter().all(|&b| b == 0);
    if !header_ok || !tail_ok {
        return Err(bad("reserved bytes in the gauge kind area are not zero"));
    }
    if count == 0 {
        if default != 0 {
            return Err(bad("default gauge kind needs gauge kinds"));
        }
        return Ok((Vec::new(), 0));
    }
    if !(0..count).contains(&default) {
        return Err(bad("default gauge kind is out of range"));
    }
    let mut kinds: Vec<GaugeKind> = Vec::with_capacity(count as usize);
    for i in 0..count as usize {
        let base_word = GAUGE_KIND_HEADER_WORDS + i * GAUGE_KIND_WORDS;
        let w = |j: usize| rd(base_word + j);
        let name_bytes = &area[base_word * 4..base_word * 4 + GAUGE_KIND_NAME_BYTES];
        let name_len = name_bytes.iter().position(|&b| b == 0).unwrap_or(GAUGE_KIND_NAME_BYTES);
        if name_bytes[name_len..].iter().any(|&b| b != 0) {
            return Err(bad("gauge kind name has bytes after its end"));
        }
        let name = std::str::from_utf8(&name_bytes[..name_len])
            .map_err(|_| bad("gauge kind name is not UTF-8"))?;
        if name.trim().is_empty() || name.chars().any(char::is_control) {
            return Err(bad("gauge kind name is empty or has control characters"));
        }
        let id = w(6);
        if !(1..=GAUGE_KIND_ID_MAX).contains(&id) {
            return Err(bad("gauge kind id must be 1..=65535"));
        }
        let display = w(7);
        if !(0..=4).contains(&display) {
            return Err(bad("gauge kind display type must be 0..=4"));
        }
        let (initial, min, max, border) = (w(8), w(9), w(10), w(11));
        if min < 0 || !(min <= initial && initial <= max) {
            return Err(bad("gauge kind needs 0 <= min <= initial <= max"));
        }
        if !(min..=max).contains(&border) {
            return Err(bad("gauge kind border is out of range"));
        }
        let fail_below = w(13);
        let fail = match w(12) {
            0 => GaugeFail::Never,
            1 => GaugeFail::AtZero,
            2 => GaugeFail::Below(fail_below),
            _ => return Err(bad("unknown gauge kind fail mode")),
        };
        match fail {
            GaugeFail::Never if fail_below != 0 => {
                return Err(bad("gauge kind fail_below needs fail mode 2"));
            }
            GaugeFail::AtZero if fail_below != 0 => {
                return Err(bad("gauge kind fail_below needs fail mode 2"));
            }
            GaugeFail::Below(x) if !(1..=initial).contains(&x) => {
                return Err(bad("gauge kind fail_below must be 1..=initial"));
            }
            _ => {}
        }
        if fail != GaugeFail::Never && min != 0 {
            return Err(bad("a failing gauge kind needs min = 0"));
        }
        let display_step = w(14);
        if !(0..=GAUGE_BELOW_MAX).contains(&display_step) {
            return Err(bad("gauge kind display_step must be 0..=10000"));
        }
        if w(21) != 0 {
            return Err(bad("reserved word in a gauge kind is not zero"));
        }
        let mut gauge_delta = [0; JUDGE_COUNT];
        for (k, d) in gauge_delta.iter_mut().enumerate() {
            *d = w(15 + k);
        }
        if kinds.iter().any(|o| o.id == id as u16 || o.name == name) {
            return Err(bad("gauge kind id or name is used twice"));
        }
        kinds.push(GaugeKind {
            id: id as u16,
            name: name.to_string(),
            display: display as u8,
            initial,
            min,
            max,
            border,
            fail,
            display_step,
            gauge_delta,
        });
    }
    // 古いホストは一覧を読まず、基本の語のゲージだけを使う。そのとき既定の種類と同じ動きになるよう、そろえさせる。
    let d = &kinds[default as usize];
    let same = base[word::GAUGE_INITIAL] == d.initial
        && base[word::GAUGE_MIN] == d.min
        && base[word::GAUGE_MAX] == d.max
        && base[word::GAUGE_BORDER] == d.border
        && (base[word::GAUGE_DEATH] == 1) == (d.fail != GaugeFail::Never)
        && base[word::GAUGE_DELTA..word::GAUGE_DELTA + JUDGE_COUNT] == d.gauge_delta;
    if !same {
        return Err(bad("gauge words must match the default gauge kind"));
    }
    Ok((kinds, default as usize))
}

impl RuleProfile {
    pub fn wants(&self, kind: EventKind) -> bool {
        self.callback_mask & kind.bit() != 0
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, PluginError> {
        if bytes.len() < PROFILE_BYTES {
            return Err(PluginError::InvalidProfile("short profile"));
        }
        // 基本の 64 語のあと（一覧の領域）。短い入力（テスト用）は、一覧なしとして読む。
        let mut kind_area = vec![0u8; PROFILE_AREA_BYTES - GAUGE_KINDS_OFFSET];
        let extra = &bytes[PROFILE_BYTES..bytes.len().min(PROFILE_AREA_BYTES)];
        kind_area[..extra.len()].copy_from_slice(extra);
        let mut w = [0i32; PROFILE_WORDS];
        for (i, v) in w.iter_mut().enumerate() {
            *v = i32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        }
        let bad = PluginError::InvalidProfile;
        if w[word::ABI_VERSION] != ABI_VERSION {
            return Err(bad("profile abi_version differs"));
        }
        let mask = w[word::CALLBACK_MASK];
        let all_bits: u32 = EventKind::ALL.iter().map(|k| k.bit()).sum();
        if mask < 0 || (mask as u32) & !all_bits != 0 {
            return Err(bad("callback_mask has unknown bits"));
        }
        let time_mode = match w[word::TIME_MODE] {
            0 => TimeMode::Continuous,
            1 => {
                if w[word::FPS_NUM] <= 0 || w[word::FPS_DEN] <= 0 {
                    return Err(bad("fps must be positive"));
                }
                TimeMode::Frame {
                    fps_num: w[word::FPS_NUM] as u32,
                    fps_den: w[word::FPS_DEN] as u32,
                }
            }
            _ => return Err(bad("unknown time_mode")),
        };
        let round = |v: i32| match v {
            0 => Ok(Rounding::Floor),
            1 => Ok(Rounding::Nearest),
            2 => Ok(Rounding::Ceil),
            _ => Err(bad("unknown rounding")),
        };
        let flag = |v: i32| match v {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(bad("flag must be 0 or 1")),
        };
        let nonneg = |v: i32| u32::try_from(v).map_err(|_| bad("negative value"));
        let cand_max = w[word::CAND_MAX];
        if !(1..=MAX_CANDIDATES as i32).contains(&cand_max) {
            return Err(bad("candidate_max must be 1..=16"));
        }
        let miss_time_mode = match w[word::MISS_TIME_MODE] {
            0 => MissTimeMode::AfterBadWindow,
            1 => MissTimeMode::InputClosed,
            2 => {
                let after = w[word::MISS_AFTER_US];
                if !(1..=10_000_000).contains(&after) {
                    return Err(bad("miss_after_us must be 1..=10000000"));
                }
                MissTimeMode::Fixed(after as u32)
            }
            _ => return Err(bad("unknown miss_time_mode")),
        };
        if w[word::MISS_TIME_MODE] != 2 && w[word::MISS_AFTER_US] != 0 {
            return Err(bad("miss_after_us needs miss_time_mode = 2"));
        }
        let candidate_order = match w[word::CANDIDATE_ORDER] {
            0 => CandidateOrder::Oldest,
            1 => CandidateOrder::Nearest,
            _ => return Err(bad("unknown candidate_order")),
        };
        let windows = decode_windows(&w[word::WINDOWS..word::WINDOWS + 10])?;
        let long_end_windows =
            decode_windows(&w[word::LONG_END_WINDOWS..word::LONG_END_WINDOWS + 10])?;
        let gauge = [w[word::GAUGE_MIN], w[word::GAUGE_INITIAL], w[word::GAUGE_MAX]];
        if !(gauge[0] <= gauge[1] && gauge[1] <= gauge[2]) {
            return Err(bad("gauge needs min <= initial <= max"));
        }
        if !(gauge[0]..=gauge[2]).contains(&w[word::GAUGE_BORDER]) {
            return Err(bad("gauge border is out of range"));
        }
        let judge_mask = w[word::COMBO_BREAK_MASK];
        if !(0..64).contains(&judge_mask) {
            return Err(bad("combo_break_mask has unknown bits"));
        }
        let ln_mode = w[word::COMBO_LN_MODE];
        if !(0..=3).contains(&ln_mode) {
            return Err(bad("unknown combo_ln_mode"));
        }
        let scratch = w[word::SCRATCH_MODE];
        if !(0..=1).contains(&scratch) {
            return Err(bad("unknown scratch_mode"));
        }
        let tick_hold = w[word::TICK_HOLD_MASK];
        if !(0..=3).contains(&tick_hold) {
            return Err(bad("tick_hold_mask has unknown bits"));
        }
        if w[word::TICK_ORIGIN] == 2 && time_mode == TimeMode::Continuous {
            return Err(bad("tick_origin 2 needs time_mode = 1"));
        }
        if w[word::TICK_PHASE_US].unsigned_abs() > 10_000_000 {
            return Err(bad("tick_phase_us is too large"));
        }
        let tick = nonneg(w[word::TICK_INTERVAL_US])?;
        if tick > 10_000_000 {
            return Err(bad("tick_interval_us is too large"));
        }
        let stop = nonneg(w[word::SCRATCH_STOP_US])?;
        if stop > 10_000_000 {
            return Err(bad("scratch_stop_us is too large"));
        }
        let cand_early = nonneg(w[word::CAND_EARLY_US])?;
        let cand_late = nonneg(w[word::CAND_LATE_US])?;
        if cand_early > 10_000_000 || cand_late > 10_000_000 {
            return Err(bad("candidate range is too large"));
        }
        let (gauge_kinds, default_gauge_kind) = decode_gauge_kinds(&kind_area, &w)?;
        let mut gauge_delta = [0; JUDGE_COUNT];
        gauge_delta.copy_from_slice(&w[word::GAUGE_DELTA..word::GAUGE_DELTA + JUDGE_COUNT]);
        let mut score_table = [0; JUDGE_COUNT];
        score_table.copy_from_slice(&w[word::SCORE_TABLE..word::SCORE_TABLE + JUDGE_COUNT]);
        Ok(Self {
            rule_revision: w[word::RULE_REVISION] as u32,
            callback_mask: mask as u32,
            time_mode,
            note_round: round(w[word::NOTE_ROUND])?,
            input_round: round(w[word::INPUT_ROUND])?,
            candidate_early_us: cand_early,
            candidate_late_us: cand_late,
            candidate_max: cand_max as u32,
            candidate_order,
            miss_time_mode,
            tie_prefers_newer: flag(w[word::TIE_BREAK])?,
            include_judged: flag(w[word::INCLUDE_JUDGED])?,
            early_bad_consumes: flag(w[word::EARLY_BAD_CONSUMES])?,
            empty_poor_on_no_candidate: flag(w[word::EMPTY_POOR_FLAGS])?,
            windows,
            long_end_windows,
            gauge_delta,
            gauge_initial: w[word::GAUGE_INITIAL],
            gauge_min: gauge[0],
            gauge_max: gauge[2],
            gauge_border: w[word::GAUGE_BORDER],
            gauge_death: flag(w[word::GAUGE_DEATH])?,
            score_table,
            combo_break_mask: judge_mask as u32,
            combo_ln_mode: ln_mode as u32,
            scratch_by_direction: scratch == 1,
            scratch_stop_us: stop,
            tick_interval_us: tick,
            tick_origin_absolute: match w[word::TICK_ORIGIN] {
                0 => false,
                1 | 2 => true,
                _ => return Err(bad("unknown tick_origin")),
            },
            tick_frame_grid: w[word::TICK_ORIGIN] == 2,
            tick_phase_us: w[word::TICK_PHASE_US],
            tick_hold_mask: tick_hold as u32,
            hcn_repress_event: flag(w[word::HCN_REPRESS_MODE])?,
            gauge_kinds,
            default_gauge_kind,
        })
    }
}

fn decode_windows(w: &[i32]) -> Result<[Window; WINDOW_COUNT], PluginError> {
    let mut out = [Window::default(); WINDOW_COUNT];
    let mut prev = Window::default();
    for (i, win) in out.iter_mut().enumerate() {
        let (early, late) = (w[i * 2], w[i * 2 + 1]);
        if early < 0 || late < 0 || early > 10_000_000 || late > 10_000_000 {
            return Err(PluginError::InvalidProfile("window is out of range"));
        }
        // 0 は「使わない」。使う窓は内側の窓より狭くならない。
        if (early, late) != (0, 0) && (early < prev.early_us || late < prev.late_us) {
            return Err(PluginError::InvalidProfile("windows must not shrink outward"));
        }
        *win = Window { early_us: early, late_us: late };
        if (early, late) != (0, 0) {
            prev = *win;
        }
    }
    Ok(out)
}

// ---- 出来事（ホスト → プラグイン）----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    pub kind: NoteKind,
    pub state: NoteState,
    pub note_time_us: i64,
    /// LN 系の終端の時刻。それ以外は 0。
    pub end_time_us: i64,
    /// 丸めた後の「入力 − ノーツ」（µs）。負が早い。
    pub delta_us: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub kind: EventKind,
    pub lane: Lane,
    pub time_us: i64,
    /// LongEnd: 始点を押した時刻 / Tick: 数え始めの時刻 / ほかは 0。
    pub aux_time_us: i64,
    /// RawInput の種類。
    pub raw_kind: RawInputKind,
    /// RawInput(Analog): 符号つきの動き / Tick: 何番目か。
    pub value: i32,
    /// 譜面の総判定数（LN / CN / HCN の始点と終点を別々に数えた数。ホストが付ける。要求の位置 32。未設定は 0）。
    pub total_judgments: u32,
    /// 1/10000 単位（10000 = 100%）。
    pub gauge: i32,
    pub score: i64,
    pub holding: bool,
    /// 譜面の総ノーツ数（ホストが付ける。要求の位置 56）。
    pub total_notes: u32,
    /// プレイヤーが選んだゲージの種類の `id`（要求の位置 60。0 = 選んでいない）。
    pub gauge_kind: u32,
    pub candidates: Vec<Candidate>,
}

impl Event {
    pub fn new(kind: EventKind, lane: Lane, time_us: i64) -> Self {
        Self {
            kind,
            lane,
            time_us,
            aux_time_us: 0,
            raw_kind: RawInputKind::Down,
            value: 0,
            total_judgments: 0,
            gauge: 0,
            score: 0,
            holding: false,
            total_notes: 0,
            gauge_kind: 0,
            candidates: Vec::new(),
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>, PluginError> {
        if self.candidates.len() > MAX_CANDIDATES {
            return Err(PluginError::TooManyCandidates(self.candidates.len()));
        }
        let mut b = vec![0u8; REQUEST_HEADER_BYTES + self.candidates.len() * CANDIDATE_BYTES];
        put_u32(&mut b, 0, self.kind as u32);
        put_u32(&mut b, 4, self.lane.index() as u32);
        put_i64(&mut b, 8, self.time_us);
        put_i64(&mut b, 16, self.aux_time_us);
        put_u32(&mut b, 24, self.raw_kind as u32);
        put_i32(&mut b, 28, self.value);
        put_u32(&mut b, 32, self.total_judgments);
        put_i32(&mut b, 36, self.gauge);
        put_i64(&mut b, 40, self.score);
        let mut flags = 0;
        if self.holding {
            flags |= event_flags::HOLDING;
        }
        put_u32(&mut b, 48, flags);
        put_u32(&mut b, 52, self.candidates.len() as u32);
        put_u32(&mut b, 56, self.total_notes);
        put_u32(&mut b, 60, self.gauge_kind);
        for (i, c) in self.candidates.iter().enumerate() {
            let o = REQUEST_HEADER_BYTES + i * CANDIDATE_BYTES;
            put_u32(&mut b, o, c.kind as u32);
            put_u32(&mut b, o + 4, c.state as u32);
            put_i64(&mut b, o + 8, c.note_time_us);
            put_i64(&mut b, o + 16, c.end_time_us);
            put_i32(&mut b, o + 24, c.delta_us);
        }
        Ok(b)
    }
}

// ---- 答え（プラグイン → ホスト）----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteEffect {
    /// ノーツをそのままにする。
    Keep,
    /// ノーツを判定済みにして消す。
    Consume,
    /// LN 系の始点を受け付けて「押している途中」にする。
    Hold,
    /// LN 系を失敗にする（離した・猶予切れ）。
    Fail,
    /// 判定済みにして消すが、LN 系の始点でも「押している途中」にしない（終端の判定なし）。
    /// そのあとの押下は普通に判定する。LN 系の始点以外では `Consume` と同じ。
    ConsumeNoHold,
    /// `ConsumeNoHold` と同じく保持も終端の判定もないが、Tick と HCN の押し直しは続ける（Issue #123）。
    /// 離している状態として一定間隔の判定が続き、押し直せば押している状態に戻る。
    /// LN 系の始点以外では `Consume` と同じ。
    ConsumeUnheld,
}

/// 答えのゲージの増減（`flags` の bit0）の読み方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GaugeScale {
    /// 値そのものが増減（1/10000）。
    #[default]
    Absolute,
    /// 値は「今のゲージ値」への割合（1/10000）。増減 = 今の値 × 値 / 10000。
    OfCurrent,
    /// 値は「残り（最大 − 今の値）」への割合（1/10000）。増減 = 残り × 値 / 10000。
    OfRemaining,
}

/// 「今のゲージがしきい値より下なら、量を変える」（Issue #123、flags の bit5）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GaugeBelow {
    /// しきい値（ゲージの値、1/10000）。今の値がこれより小さいとき `delta` を使う。
    pub threshold: i32,
    /// しきい値より下のときの量。読み方は `GaugeBasis::scale`（上のときの量と同じ）。
    pub delta: i32,
}

/// 答えのゲージの増減の読み方と条件。今のゲージ値は要求に載せず、ホストが適用するときの値で決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GaugeBasis {
    pub scale: GaugeScale,
    pub below: Option<GaugeBelow>,
}

impl GaugeBasis {
    pub fn new(scale: GaugeScale) -> Self {
        Self { scale, below: None }
    }

    /// 今のゲージ値（1/10000）と最大（1/10000）から、増減（1/10000）を整数で決める（0 方向へ丸め）。
    pub fn resolve(self, delta: i32, value: i64, max: i64) -> i64 {
        let delta = match self.below {
            Some(below) if value < i64::from(below.threshold) => below.delta,
            _ => delta,
        };
        match self.scale {
            GaugeScale::Absolute => i64::from(delta),
            GaugeScale::OfCurrent => value * i64::from(delta) / 10_000,
            GaugeScale::OfRemaining => (max - value).max(0) * i64::from(delta) / 10_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComboOp {
    /// プロファイルの `combo_break_mask` に従う。
    Default,
    Increment,
    Hold,
    Break,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    /// 候補の添字。`None` は特定のノーツに結びつかない判定（空 POOR など）。
    pub candidate: Option<usize>,
    pub judge: Judge,
    pub timing: Option<TimingSide>,
    pub note_effect: NoteEffect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputEdge {
    pub lane: Lane,
    pub press: bool,
    pub time_us: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// `None` は「何も判定しない」。
    pub verdict: Option<Verdict>,
    pub combo_op: ComboOp,
    /// `Some` のときは表の値の代わりに使う（1/10000 単位）。
    pub gauge_delta: Option<i32>,
    /// `Some` のときは表の値の代わりに使う（1/1000 点）。
    pub score_delta: Option<i64>,
    /// `gauge_delta` の読み方（flags の bit3〜4）。
    pub gauge_basis: GaugeBasis,
    /// Miss の答えで、LN 系の始点の見逃しに、ホストが終端の判定（POOR）を足さない。
    pub skip_tail: bool,
    /// 次にプラグインを呼んでほしい時刻（絶対時刻 µs）。`None` は「表から計算した締め切りだけ」。
    pub next_deadline_us: Option<i64>,
    /// RawInput から作った押下・離し。
    pub edges: Vec<InputEdge>,
}

impl Response {
    pub fn decode(bytes: &[u8], event: &Event) -> Result<Self, PluginError> {
        let bad = PluginError::InvalidResponse;
        if bytes.len() < RESPONSE_HEADER_BYTES {
            return Err(bad("short response"));
        }
        let action = get_u32(bytes, 0);
        let verdict = match action {
            0 => None,
            1 => {
                let cand = get_i32(bytes, 4);
                let candidate = match cand {
                    -1 => None,
                    c if (c as usize) < event.candidates.len() && c >= 0 => Some(c as usize),
                    _ => return Err(bad("candidate index is out of range")),
                };
                let judge = match get_u32(bytes, 8) {
                    0 => Judge::PGreat,
                    1 => Judge::Great,
                    2 => Judge::Good,
                    3 => Judge::Bad,
                    4 => Judge::Poor,
                    5 => Judge::EmptyPoor,
                    _ => return Err(bad("unknown judge")),
                };
                let timing = match get_u32(bytes, 12) {
                    0 => None,
                    1 => Some(TimingSide::Fast),
                    2 => Some(TimingSide::Slow),
                    _ => return Err(bad("unknown timing")),
                };
                let note_effect = match get_u32(bytes, 16) {
                    0 => NoteEffect::Keep,
                    1 => NoteEffect::Consume,
                    2 => NoteEffect::Hold,
                    3 => NoteEffect::Fail,
                    4 => NoteEffect::ConsumeNoHold,
                    5 => NoteEffect::ConsumeUnheld,
                    _ => return Err(bad("unknown note_effect")),
                };
                if candidate.is_none() && note_effect != NoteEffect::Keep {
                    return Err(bad("note_effect needs a candidate"));
                }
                Some(Verdict { candidate, judge, timing, note_effect })
            }
            _ => return Err(bad("unknown action")),
        };
        let combo_op = match get_u32(bytes, 20) {
            0 => ComboOp::Default,
            1 => ComboOp::Increment,
            2 => ComboOp::Hold,
            3 => ComboOp::Break,
            _ => return Err(bad("unknown combo_op")),
        };
        let flags = get_u32(bytes, 28);
        if flags & !0b111111 != 0 {
            return Err(bad("unknown response flags"));
        }
        let scale = match (flags >> 3) & 3 {
            0 => GaugeScale::Absolute,
            1 => GaugeScale::OfCurrent,
            2 => GaugeScale::OfRemaining,
            _ => return Err(bad("unknown gauge basis")),
        };
        if flags & 1 == 0 && (scale != GaugeScale::Absolute || flags & 0b100000 != 0) {
            return Err(bad("gauge basis needs the gauge flag"));
        }
        // bytes 52〜59 = 条件つきのゲージ量（flags の bit5）。60〜63 は予約。
        let below = if flags & 0b100000 != 0 {
            let threshold = get_i32(bytes, 52);
            if !(0..=GAUGE_BELOW_MAX).contains(&threshold) {
                return Err(bad("gauge threshold is out of range"));
            }
            Some(GaugeBelow { threshold, delta: get_i32(bytes, 56) })
        } else {
            if bytes[52..60].iter().any(|&b| b != 0) {
                return Err(bad("reserved bytes are not zero"));
            }
            None
        };
        if bytes[60..64].iter().any(|&b| b != 0) {
            return Err(bad("reserved bytes are not zero"));
        }
        let gauge_basis = GaugeBasis { scale, below };
        let next = get_i64(bytes, 40);
        let next_deadline_us = if next == NO_DEADLINE {
            None
        } else if next < event.time_us {
            return Err(bad("next_deadline is in the past"));
        } else {
            Some(next)
        };
        let edge_count = get_u32(bytes, 48) as usize;
        if edge_count > MAX_EDGES {
            return Err(bad("too many input edges"));
        }
        if bytes.len() < RESPONSE_HEADER_BYTES + edge_count * EDGE_BYTES {
            return Err(bad("short response"));
        }
        let mut edges = Vec::with_capacity(edge_count);
        for i in 0..edge_count {
            let o = RESPONSE_HEADER_BYTES + i * EDGE_BYTES;
            let lane = Lane::ALL
                .get(get_u32(bytes, o) as usize)
                .copied()
                .ok_or_else(|| bad("edge lane is out of range"))?;
            let press = match get_u32(bytes, o + 4) {
                0 => true,
                1 => false,
                _ => return Err(bad("unknown edge kind")),
            };
            edges.push(InputEdge { lane, press, time_us: get_i64(bytes, o + 8) });
        }
        Ok(Self {
            verdict,
            combo_op,
            gauge_delta: (flags & 1 != 0).then(|| get_i32(bytes, 24)),
            score_delta: (flags & 2 != 0).then(|| get_i64(bytes, 32)),
            gauge_basis,
            skip_tail: flags & 4 != 0,
            next_deadline_us,
            edges,
        })
    }
}

fn put_u32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn put_i32(b: &mut [u8], o: usize, v: i32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn put_i64(b: &mut [u8], o: usize, v: i64) {
    b[o..o + 8].copy_from_slice(&v.to_le_bytes());
}
fn get_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn get_i32(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn get_i64(b: &[u8], o: usize) -> i64 {
    i64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}
