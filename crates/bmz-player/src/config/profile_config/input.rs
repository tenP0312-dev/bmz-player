use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UiInputConfig {
    /// UI action binding schema version. Missing values are migrated on load.
    #[serde(default)]
    pub version: u32,
    #[serde(default = "default_ui_bindings")]
    pub bindings: Vec<BindingConfigEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PlayModeInputConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inherit: Option<String>,
    #[serde(default)]
    pub bindings: Vec<BindingConfigEntry>,
    /// 8K の論理キーごとのハイスピード操作方向 override。
    ///
    /// 未指定のキーはプレイ側のモード既定方向を使う。8K 以外では保存されない
    /// 想定だが、profile の前方互換性のため入力設定型では値を保持する。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hispeed: BTreeMap<LaneConfig, HispeedDirectionConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileInputConfig {
    /// 旧 profile の読込互換用。入力動作には使用せず、保存時は出力しない。
    #[serde(default, skip_serializing)]
    pub scratch_mode: ScratchInputMode,
    #[serde(default)]
    pub select_input_mode: SelectInputModeConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_key: Option<String>,
    #[serde(default)]
    pub ui: UiInputConfig,
    #[serde(default)]
    pub play: BTreeMap<String, PlayModeInputConfig>,
    /// 旧 `[[input.bindings]]` (lane + action 混在)。読込時のみ。保存時は出力しない。
    #[serde(default, rename = "bindings", skip_serializing)]
    pub legacy_bindings: Vec<BindingConfigEntry>,
    /// 旧profileの共通アナログ感度。読込時に1P/2Pへ移行し、保存時は出力しない。
    #[serde(default, rename = "analog_scratch_sensitivity", skip_serializing)]
    pub legacy_analog_scratch_sensitivity: Option<f32>,
    /// 旧アナログ皿の壁時計タイムアウト。読込互換だけに残し、保存時は出力しない。
    #[serde(default = "default_analog_scratch_timeout_ms", skip_serializing)]
    pub analog_scratch_timeout_ms: u32,
    /// 旧profileの共通停止閾値。読込時に1P/2Pへ移行し、保存時は出力しない。
    #[serde(default, rename = "analog_scratch_threshold", skip_serializing)]
    pub legacy_analog_scratch_threshold: Option<u32>,
    /// 論理1Pコントローラー (`gamepad1`) のスクラッチ設定。
    #[serde(default)]
    pub gamepad1: GamepadScratchConfig,
    /// 論理2Pコントローラー (`gamepad2`) のスクラッチ設定。
    #[serde(default)]
    pub gamepad2: GamepadScratchConfig,
    /// 選曲画面でアナログスクラッチ何 tick ごとにカーソルを 1 つ動かすか (beatoraja の analogTicksPerScroll)。
    #[serde(default = "default_analog_ticks_per_scroll")]
    pub analog_ticks_per_scroll: u32,
    /// 選曲・リザルトでアナログ皿の回転量でスクロールするか（beatoraja の analogScroll）。
    /// OFF のときは、アナログ皿の回転を方向ボタンの押下として扱う。既定は ON。
    #[serde(default = "default_analog_scroll")]
    pub analog_scroll: bool,
    /// ON のとき、機能かレーンを割り当てたテンキー（Numpad0〜9）を数字キーと別のキーにする。
    /// 割り当ての無いテンキーは、数字キーと同じ操作のまま。既定は OFF。
    #[serde(default)]
    pub separate_numpad: bool,
    /// マウスで皿を回す。効くのはプレイ中だけ。既定は OFF。
    #[serde(default)]
    pub mouse_scratch: MouseScratchMode,
    /// 押し始め・折り返しに必要な移動量（論理ピクセル）。
    #[serde(default = "default_mouse_scratch_distance")]
    pub mouse_scratch_distance: u32,
    /// この時間動かさなければ皿を離す。
    #[serde(default = "default_mouse_scratch_stop_ms")]
    pub mouse_scratch_stop_ms: u32,
    /// プレイ中のレーンカバー操作キー (↑↓) を1回押したときの変化量。1/1000 単位。
    #[serde(default = "default_lane_cover_step")]
    pub lane_cover_step: u32,
    /// レーンカバー操作キーを押し続けてから連続変化を始めるまでの時間。
    #[serde(default = "default_lane_cover_hold_delay_ms")]
    pub lane_cover_hold_delay_ms: u32,
    /// 連続変化中に1/60秒ごとに加える変化量。1/1000 単位。
    #[serde(default = "default_lane_cover_hold_step")]
    pub lane_cover_hold_step: u32,
    /// プレイ中のマウスホイール1ノッチでレーンカバーを動かす量。1/1000 単位。
    #[serde(default = "default_lane_cover_wheel_step")]
    pub lane_cover_wheel_step: u32,
    /// Release 直後に同じキーボードキーから届く Press を無視する時間。
    ///
    /// 0 はフィルタ無効。物理スイッチの Release 側チャタリングを対象とし、
    /// Press 自体や Release の判定時刻は遅延させない。
    #[serde(default = "default_keyboard_release_bounce_ms")]
    pub keyboard_release_bounce_ms: u32,
    /// Release 直後に同じコントローラーボタンから届く Press を無視する時間。
    ///
    /// 0 はフィルタ無効。
    #[serde(default = "default_controller_release_bounce_ms")]
    pub controller_release_bounce_ms: u32,
    /// プレイ中の E2 hold + 鍵盤による緑数字の増減を、鍵盤の HS 方向と逆にするか。
    ///
    /// OFF は beatoraja 0.8.9 (白鍵で緑数字を下げる)、ON は 0.8.7 以前 (白鍵で上げる) と同じ向き。
    /// E2 + 皿、E1 + 鍵盤の HS 操作には影響しない。
    #[serde(default)]
    pub invert_e2_key_green_number: bool,
}

impl ProfileInputConfig {
    pub(super) fn persisted_eq(&self, other: &Self) -> bool {
        let Self {
            scratch_mode: _,
            select_input_mode,
            start_key,
            ui,
            play,
            legacy_bindings: _,
            legacy_analog_scratch_sensitivity: _,
            analog_scratch_timeout_ms: _,
            legacy_analog_scratch_threshold: _,
            gamepad1,
            gamepad2,
            analog_ticks_per_scroll,
            analog_scroll,
            separate_numpad,
            mouse_scratch,
            mouse_scratch_distance,
            mouse_scratch_stop_ms,
            lane_cover_step,
            lane_cover_hold_delay_ms,
            lane_cover_hold_step,
            lane_cover_wheel_step,
            keyboard_release_bounce_ms,
            controller_release_bounce_ms,
            invert_e2_key_green_number,
        } = self;
        *select_input_mode == other.select_input_mode
            && *start_key == other.start_key
            && *ui == other.ui
            && *play == other.play
            && gamepad1.persisted_eq(&other.gamepad1)
            && gamepad2.persisted_eq(&other.gamepad2)
            && *analog_ticks_per_scroll == other.analog_ticks_per_scroll
            && *analog_scroll == other.analog_scroll
            && *separate_numpad == other.separate_numpad
            && *mouse_scratch == other.mouse_scratch
            && *mouse_scratch_distance == other.mouse_scratch_distance
            && *mouse_scratch_stop_ms == other.mouse_scratch_stop_ms
            && *lane_cover_step == other.lane_cover_step
            && *lane_cover_hold_delay_ms == other.lane_cover_hold_delay_ms
            && *lane_cover_hold_step == other.lane_cover_hold_step
            && *lane_cover_wheel_step == other.lane_cover_wheel_step
            && *keyboard_release_bounce_ms == other.keyboard_release_bounce_ms
            && *controller_release_bounce_ms == other.controller_release_bounce_ms
            && *invert_e2_key_green_number == other.invert_e2_key_green_number
    }
}

impl GamepadScratchConfig {
    fn persisted_eq(&self, other: &Self) -> bool {
        let Self {
            analog_scratch,
            analog_scratch_sensitivity,
            analog_scratch_threshold,
            analog_scratch_rotation_scale,
        } = self;
        *analog_scratch == other.analog_scratch
            && super::schema::persisted_f32_eq(
                *analog_scratch_sensitivity,
                other.analog_scratch_sensitivity,
            )
            && *analog_scratch_threshold == other.analog_scratch_threshold
            && super::schema::persisted_f32_eq(
                *analog_scratch_rotation_scale,
                other.analog_scratch_rotation_scale,
            )
    }
}

pub const RELEASE_BOUNCE_MS_MAX: u32 = 100;

fn default_rotation_scale() -> f32 {
    1.0
}

fn default_analog_scratch_sensitivity() -> f32 {
    1.0
}

fn default_analog_scratch_timeout_ms() -> u32 {
    500
}

pub fn default_analog_scratch_threshold() -> u32 {
    100
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GamepadScratchConfig {
    /// trueは回転差分方式、falseはbeatorajaのANALOG SCRATCH OFF相当の端点方式。
    #[serde(default = "default_true")]
    pub analog_scratch: bool,
    #[serde(default = "default_analog_scratch_sensitivity")]
    pub analog_scratch_sensitivity: f32,
    /// beatoraja の analogScratchThreshold 相当。既定は Version2 向けの100。
    #[serde(default = "default_analog_scratch_threshold")]
    pub analog_scratch_threshold: u32,
    #[serde(default = "default_rotation_scale")]
    pub analog_scratch_rotation_scale: f32,
}

impl Default for GamepadScratchConfig {
    fn default() -> Self {
        Self {
            analog_scratch: true,
            analog_scratch_sensitivity: default_analog_scratch_sensitivity(),
            analog_scratch_threshold: default_analog_scratch_threshold(),
            analog_scratch_rotation_scale: default_rotation_scale(),
        }
    }
}

fn default_true() -> bool {
    true
}

/// テンキーの数字キー（`Numpad0`〜`Numpad9`）の数字部分。
pub fn numpad_digit(control: &str) -> Option<&str> {
    control
        .strip_prefix("Numpad")
        .filter(|digit| digit.len() == 1 && digit.bytes().all(|byte| byte.is_ascii_digit()))
}

impl ProfileInputConfig {
    /// 数字キーと別のキーとして扱うテンキー。[`Self::separate_numpad`] が OFF なら空。
    pub fn separated_numpad_keys(&self) -> Vec<String> {
        if !self.separate_numpad {
            return Vec::new();
        }
        let actions = self.ui.bindings.iter().filter(|entry| entry.action.is_some());
        let lanes = self
            .play
            .values()
            .flat_map(|mode| mode.bindings.iter())
            .filter(|entry| entry.lane.is_some() || entry.action.is_some());
        let mut keys: Vec<String> = actions
            .chain(lanes)
            .filter(|entry| entry.device.trim().eq_ignore_ascii_case("keyboard"))
            .filter(|entry| numpad_digit(&entry.control).is_some())
            .map(|entry| entry.control.clone())
            .collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }
}

/// マウスのどの向きの移動で皿を回すか。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum MouseScratchMode {
    #[default]
    Off,
    /// 上下の移動。上が皿の Up。
    Vertical,
    /// 左右の移動。右が皿の Up。
    Horizontal,
}

impl MouseScratchMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Vertical, Self::Horizontal];

    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Vertical => "VERTICAL",
            Self::Horizontal => "HORIZONTAL",
        }
    }
}

pub const MOUSE_SCRATCH_DISTANCE_MIN: u32 = 1;
pub const MOUSE_SCRATCH_DISTANCE_MAX: u32 = 100;
pub const MOUSE_SCRATCH_STOP_MS_MIN: u32 = 30;
pub const MOUSE_SCRATCH_STOP_MS_MAX: u32 = 500;

pub const fn default_mouse_scratch_distance() -> u32 {
    12
}

pub const fn default_mouse_scratch_stop_ms() -> u32 {
    150
}

fn default_analog_scroll() -> bool {
    true
}

fn default_analog_ticks_per_scroll() -> u32 {
    3
}

pub const LANE_COVER_STEP_MIN: u32 = 1;
pub const LANE_COVER_STEP_MAX: u32 = 1000;
pub const LANE_COVER_HOLD_DELAY_MS_MAX: u32 = 1000;
pub const LANE_COVER_HOLD_STEP_MIN: u32 = 1;
pub const LANE_COVER_HOLD_STEP_MAX: u32 = 100;
pub const LANE_COVER_WHEEL_STEP_MIN: u32 = 1;
pub const LANE_COVER_WHEEL_STEP_MAX: u32 = 1000;

pub const fn default_lane_cover_step() -> u32 {
    10
}

pub const fn default_lane_cover_hold_delay_ms() -> u32 {
    300
}

pub const fn default_lane_cover_hold_step() -> u32 {
    3
}

/// beatoraja `ControlInputProcessor` のホイール1ノッチ (0.005) 相当。
pub const fn default_lane_cover_wheel_step() -> u32 {
    5
}

fn default_keyboard_release_bounce_ms() -> u32 {
    0
}

fn default_controller_release_bounce_ms() -> u32 {
    0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindingConfigEntry {
    pub device: String,
    pub control: String,
    /// キーボードの主 / 副スロット。旧 profile の未指定 entry は表示側で
    /// 従来の配列順へフォールバックする。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyboard_slot: Option<KeyboardBindingSlotConfig>,
    /// キーコンフィグの8枠の中の位置（0 始まり）。未指定の entry は空いた枠へ順に並べる。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane: Option<LaneConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<InputActionConfig>,
    /// スクラッチレーンの回転方向。コントロール名からの推測 (`+`/`-` 等) に
    /// 依存せず方向を確定させるため、キーコンフィグで設定した entry に保存する。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scratch: Option<ScratchDirectionConfig>,
}

/// キーボードバインドの表示・編集スロット。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyboardBindingSlotConfig {
    Primary,
    Secondary,
}

/// スクラッチバインドの方向タグ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScratchDirectionConfig {
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum InputActionConfig {
    PlayHispeedDown,
    PlayHispeedUp,
    PlayLaneCoverUp,
    PlayLaneCoverDown,
    PlayVisualOffsetUp,
    PlayVisualOffsetDown,
    PlayVisualOffsetAutoAdjust,
    E1,
    /// Deprecated compatibility value. Runtime selection uses play-lane bindings.
    #[serde(rename = "Enter")]
    SelectEnter,
    E2,
    E3,
    E4,
    #[serde(rename = "OptionArrange")]
    SelectOptionArrange,
    #[serde(rename = "OptionGauge")]
    SelectOptionGauge,
    #[serde(rename = "OptionAssist")]
    SelectOptionAssist,
    /// Deprecated compatibility value. Runtime BGA selection uses KEY1.
    #[serde(rename = "OptionBga")]
    SelectOptionBga,
    #[serde(rename = "OpenFolder")]
    SelectOpenFolder,
    #[serde(rename = "Reload")]
    SelectReload,
    #[serde(rename = "AutoplayFolder")]
    SelectAutoplayFolder,
    SelectExportVideo,
    #[serde(rename = "OpenIr")]
    SelectOpenIr,
    #[serde(rename = "OpenKeyConfig")]
    SelectOpenKeyConfig,
    Screenshot,
    OpenRandomTrainer,
    #[serde(rename = "RivalCycle")]
    SelectRivalCycle,
    #[serde(rename = "OpenDocuments")]
    SelectOpenDocuments,
    #[serde(rename = "FavoriteSong")]
    SelectFavoriteSong,
    #[serde(rename = "FavoriteChart")]
    SelectFavoriteChart,
    #[serde(rename = "SameFolder")]
    SelectSameFolder,
    #[serde(rename = "ModeFilter")]
    SelectModeFilter,
    #[serde(rename = "Sort")]
    SelectSort,
    #[serde(rename = "LnMode")]
    SelectLnMode,
    #[serde(rename = "DifficultyFilter")]
    SelectDifficultyFilter,
    #[serde(rename = "ReplayCycle")]
    SelectReplayCycle,
    #[serde(rename = "ReplayPlay")]
    SelectReplayPlay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
pub enum ScratchInputMode {
    #[default]
    Normal,
    AnyDirection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SelectInputModeConfig {
    #[default]
    #[serde(rename = "7K14K")]
    Key7Key14,
    #[serde(rename = "9K")]
    Key9,
}

impl SelectInputModeConfig {
    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Key7Key14 => "7K/14K",
            Self::Key9 => "9K",
        }
    }
}

pub use bmz_core::lane::Lane as LaneConfig;
