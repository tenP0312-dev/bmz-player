//! タイトル → モード選択。
//!
//! 起動すると「タイトル → モード選択 → 各モード（選曲 → プレイ）」の順に進む。
//! 画面は BMZ が自前で描く最小のもので（`front_menu_ui`）、スキンは使わない。
//! 選曲・プレイ側の状態はそのまま持ち続け、モード選択で「通常プレイ」を選んだときに
//! 今の選曲画面へ入る。選曲画面からはクイックメニューや Escape 長押しで戻ってくる。
//!
//! 操作の決まりは設定フォルダ・クイックメニューと同じ。
//! - キーボード: ↑↓ で選択、Enter で決定、Escape で戻る。
//! - コントローラー: 皿・鍵盤で上下、奇数鍵で決定、偶数鍵・E2・E4 で戻る。E4 の短押しはクイックメニュー。
//!   モード選択の偶数鍵だけは、短押しで項目の「終了」と同じ確認を出し、長押しで確認なしに終了する。
//! - マウス: クリックで決定。
//!
//! 直接起動（譜面・コースの CLI 起動、Viewer、`--smoke-*` など）や、設定で
//! `skip_title` を有効にした場合は、起動時にこの画面を通らない（`AppOptions::starts_at_title`）。

use super::quick_menu::{
    AnalogStepper, QuickMenu, QuickMenuContext, QuickMenuInput, quick_menu_input_for,
    quick_menu_keyboard_input,
};
use super::system_button::{SystemButtonScreen, SystemInput, classify_system_input};
use super::*;

/// 編集の専用画面の開き方。
enum NonstopEditorEntry {
    /// 空のセットを新しく作る。
    New,
    /// おまかせ生成で作って、保存する。
    Auto,
    /// 保存したセットを開く（保存名）。
    Edit(String),
}

/// いま出している画面。選曲以降へ進んだら `None`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FrontStage {
    Title,
    ModeSelect,
    /// 「プラグイン」モードで、使う判定プラグインを選ぶ（2つ以上あるとき）。
    PluginSelect,
    /// 「ノンストップミックス」で、保存済みのセットを選ぶ。
    NonstopSelect,
    /// 選んだセットの詳細。プレイ・オートで通し再生を決める。
    NonstopDetail,
    /// BMS-IR のセットの一覧（ノンストップミックスの先頭の行から入る）。
    IrSets,
    /// 選んだ BMS-IR のセットの詳細。取り込んで遊ぶ・取り込むだけ・ランキング。
    IrDetail,
    /// 「設定」の専用画面。中身は egui の BMZ メニュー（全画面）で、ここでは戻り先だけ持つ。
    Settings,
    /// ノンストップミックスの編集の専用画面。設定の専用画面と同じ全画面の入れ物で、
    /// 編集画面（`nonstop_editor`）を開く。閉じるとセットの一覧へ戻る。
    NonstopEditor,
}

impl FrontStage {
    /// カーソルで項目を選ぶ一覧の画面か。
    pub(super) const fn is_list(self) -> bool {
        !matches!(self, Self::Title | Self::Settings | Self::NonstopEditor)
    }
}

/// 一覧に1度に出す行数。これを超えるときは、カーソルに合わせて窓をずらす。
const LIST_WINDOW: usize = 7;
/// セットの詳細の先頭にある操作の行（`NonstopAction` の数）。曲の行はその後ろ。
const NONSTOP_DETAIL_ACTIONS: usize = NonstopAction::ALL.len();
/// セットの一覧の先頭にある行。「IR のセット」「新しく作る」「おまかせで作る」の順。
const NONSTOP_IR_ROWS: usize = 1;
const NONSTOP_TOP_ROWS: usize = 3;
/// 「新しく作る」の行の番号。
const NONSTOP_ROW_CREATE: usize = 1;
/// 「おまかせで作る」の行の番号。
const NONSTOP_ROW_AUTO_CREATE: usize = 2;

/// セットの詳細の操作の行。並びはそのまま行の番号。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NonstopAction {
    Play,
    Auto,
    Edit,
    Duplicate,
    Delete,
}

impl NonstopAction {
    pub(super) const ALL: [Self; 5] =
        [Self::Play, Self::Auto, Self::Edit, Self::Duplicate, Self::Delete];

    pub(super) fn at(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }
}
use super::front_menu_ir::{IR_DETAIL_ACTIONS, RANKING_ROWS, RankingState};

/// モード選択に並べる項目。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FrontMode {
    Normal,
    Course,
    Arena,
    /// 判定プラグインで遊ぶ。判定プラグインはここだけで使う（Issue #143）。
    Plugin,
    /// 保存済みのセットを、曲をつないで通しで遊ぶ。
    Nonstop,
    Settings,
    /// 選曲の設定フォルダの IR（ログイン・新規登録）を開く。コントローラーだけで操作できる。
    Ir,
    Exit,
}

impl FrontMode {
    pub(super) const ALL: [Self; 8] = [
        Self::Normal,
        Self::Course,
        Self::Arena,
        Self::Plugin,
        Self::Nonstop,
        Self::Settings,
        Self::Ir,
        Self::Exit,
    ];

    /// アリーナは feature `arena` があるビルドだけ選べる。
    /// プラグインは `data/judges/` に1つもないと選べない（`FrontMenuRuntime::is_available`）。
    pub(super) const fn available(self) -> bool {
        match self {
            Self::Arena => crate::arena::MODE_AVAILABLE,
            _ => true,
        }
    }

    /// 選べないときに右へ出す文言のキー。
    pub(super) const fn unavailable_key(self) -> &'static str {
        match self {
            Self::Arena => "front-mode-arena-not-in-build",
            Self::Plugin => "front-mode-plugin-none",
            Self::Nonstop => "front-mode-nonstop-none",
            _ => "front-mode-unavailable",
        }
    }

    pub(super) const fn label_key(self) -> &'static str {
        match self {
            Self::Normal => "front-mode-normal",
            Self::Course => "front-mode-course",
            Self::Arena => "front-mode-arena",
            Self::Plugin => "front-mode-plugin",
            Self::Nonstop => "front-mode-nonstop",
            Self::Settings => "front-mode-settings",
            Self::Ir => "front-mode-ir",
            Self::Exit => "front-mode-exit",
        }
    }

    pub(super) const fn description_key(self) -> &'static str {
        match self {
            Self::Normal => "front-mode-normal-description",
            Self::Course => "front-mode-course-description",
            Self::Arena => "front-mode-arena-description",
            Self::Plugin => "front-mode-plugin-description",
            Self::Nonstop => "front-mode-nonstop-description",
            Self::Settings => "front-mode-settings-description",
            Self::Ir => "front-mode-ir-description",
            Self::Exit => "front-mode-exit-description",
        }
    }
}

/// タイトル・モード選択で受ける操作。入力元（キーボード・コントローラー・マウス）に依らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FrontInput {
    Up,
    Down,
    /// 決定。タイトルでは何を押しても進むので、ここへまとめる。
    Confirm,
    Back,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FrontCommand {
    None,
    /// カーソルが動いた。
    Moved,
    /// 画面が変わった（タイトル ⇄ モード選択）。
    StageChanged,
    /// 項目を決定した。
    Run(FrontMode),
    /// プラグインの選択画面で、`plugin_ids` の何番目かを決定した。
    RunPlugin(usize),
    /// セットの一覧で、何番目のセットを開くか（詳細へ進む）。
    OpenNonstopSet(usize),
    /// セットの詳細で、プレイ（`auto: false`）かオートで通し再生（`auto: true`）を決定した。
    RunNonstop {
        set: usize,
        auto: bool,
    },
    /// セットの一覧の「新しく作る」。空のセットを編集画面で開く。
    CreateNonstopSet,
    /// セットの一覧の「おまかせで作る」。おまかせ生成で作って保存し、詳細を開く。
    AutoCreateNonstopSet,
    /// セットの詳細の「編集」「複製」「削除」。
    ManageNonstop {
        set: usize,
        action: NonstopAction,
    },
    /// セットの一覧の先頭の「IR のセット」を決定した。
    OpenIrSets,
    /// IR のセットの一覧で、何番目のセットを開くか。
    OpenIrSet(usize),
    /// IR のセットの詳細で、取り込んで遊ぶ（`play: true`）か取り込むだけ（`false`）を決定した。
    RunIr {
        play: bool,
    },
}

/// タイトル・モード選択の状態。
/// モード選択で偶数鍵（黒鍵）を押し続けている状態。
/// 短く離せば項目の「終了」と同じ確認、`exit_hold_ms` 以上押し続けるとBMZ Playerを終了する。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct BlackKeyHold {
    held: Option<(bmz_core::lane::Lane, Instant)>,
    /// 押し切って終了を要求した。離したときに「戻る」を重ねて出さない。
    fired: bool,
}

/// 偶数鍵を離したときの扱い。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BlackKeyRelease {
    /// 押している鍵ではない、または終了済み。何もしない。
    Ignore,
    /// 短押し。
    ShortPress,
}

impl BlackKeyHold {
    pub(super) fn is_black(lane: bmz_core::lane::Lane) -> bool {
        use bmz_core::lane::Lane;
        matches!(lane, Lane::Key2 | Lane::Key4 | Lane::Key6)
    }

    pub(super) fn is_active(&self) -> bool {
        self.held.is_some()
    }

    /// 押し始める。すでにほかの鍵を押していれば、最初の鍵だけを数える。
    pub(super) fn press(&mut self, lane: bmz_core::lane::Lane, now: Instant) {
        if self.held.is_none() {
            self.held = Some((lane, now));
            self.fired = false;
        }
    }

    pub(super) fn release(&mut self, lane: bmz_core::lane::Lane) -> BlackKeyRelease {
        match self.held {
            Some((held, _)) if held == lane => {
                self.held = None;
                if std::mem::take(&mut self.fired) {
                    BlackKeyRelease::Ignore
                } else {
                    BlackKeyRelease::ShortPress
                }
            }
            _ => BlackKeyRelease::Ignore,
        }
    }

    /// 押し切ったら一度だけ true。
    pub(super) fn poll_due(&mut self, now: Instant, hold: Duration) -> bool {
        match self.held {
            Some((_, started)) if !self.fired && now.saturating_duration_since(started) >= hold => {
                self.fired = true;
                true
            }
            _ => false,
        }
    }

    /// 長押しの進み具合（0.0〜1.0）。押していない・押し切った後は `None`。
    pub(super) fn progress(&self, now: Instant, hold: Duration) -> Option<f32> {
        let (_, started) = self.held?;
        if self.fired || hold.is_zero() {
            return None;
        }
        let elapsed = now.saturating_duration_since(started).as_secs_f32();
        Some((elapsed / hold.as_secs_f32()).clamp(0.0, 1.0))
    }

    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}

#[derive(Debug, Default)]
pub(super) struct FrontMenuRuntime {
    pub(super) black_hold: BlackKeyHold,
    /// 押している間の繰り返し。
    pub(super) hold: super::front_hold::FrontHold,
    stage: Option<FrontStage>,
    cursor: usize,
    /// タイトルから始めた。モード選択から Escape でタイトルへ戻れる。
    has_title: bool,
    /// 直前の操作で入れなかった理由の翻訳キー。カーソルを動かすか画面が変わると消える。
    notice: Option<&'static str>,
    analog: AnalogStepper,
    /// `data/judges/` にある判定プラグインの id（id 順）。モード選択へ入るたびに読み直す。
    plugin_ids: Vec<String>,
    /// 保存済みのノンストップミックスのセット（新しい順）。モード選択へ入るたびに読み直す。
    nonstop_sets: Vec<crate::nonstop_menu::NonstopSetEntry>,
    /// セットの詳細で開いているセット（`nonstop_sets` の何番目か）。
    nonstop_open: usize,
    /// 詳細の「削除」を1度決定した（もう一度決定で削除する。動かす・戻ると取り消す）。
    delete_armed: bool,
    /// アリーナに接続中か。接続中はノンストップミックスを遊べない。
    arena_open: bool,
    /// BMS-IR のセット（一覧・詳細・取り込み）。
    pub(super) ir: super::front_menu_ir::FrontIr,
    /// 一覧の窓の先頭の行。
    scroll: usize,
    /// スキンのタイマー用。画面に入った時刻、カーソルが動いた時刻、決定した時刻。
    /// 見た目だけに使い、操作の判断には使わない。
    entered_at: Option<Instant>,
    cursor_moved_at: Option<Instant>,
    decided_at: Option<Instant>,
}

impl FrontMenuRuntime {
    pub(super) fn starting_at_title(start_at_title: bool) -> Self {
        Self {
            black_hold: BlackKeyHold::default(),
            hold: Default::default(),
            stage: start_at_title.then_some(FrontStage::Title),
            cursor: 0,
            has_title: start_at_title,
            notice: None,
            analog: AnalogStepper::default(),
            plugin_ids: Vec::new(),
            nonstop_sets: Vec::new(),
            nonstop_open: 0,
            delete_armed: false,
            arena_open: false,
            ir: Default::default(),
            scroll: 0,
            entered_at: start_at_title.then(Instant::now),
            cursor_moved_at: None,
            decided_at: None,
        }
    }

    /// 画面（タイトル / モード選択 / プラグイン選択）が変わった。スキンのタイマーを数え直す。
    fn restart_timers(&mut self) {
        self.entered_at = Some(Instant::now());
        self.cursor_moved_at = None;
        self.decided_at = None;
    }

    /// 項目を決定した。スキンの「決定した時刻」タイマーを動かす。
    pub(super) fn mark_decided(&mut self) {
        self.decided_at = Some(Instant::now());
    }

    /// スキンのタイマー値（ms）。画面に入ってから・カーソルが動いてから・決定してから。
    pub(super) fn timer_values(&self, now: Instant) -> (i32, Option<i32>, Option<i32>) {
        let since = |at: Instant| {
            i32::try_from(now.saturating_duration_since(at).as_millis()).unwrap_or(i32::MAX)
        };
        (
            self.entered_at.map_or(0, since),
            self.cursor_moved_at.map(since),
            self.decided_at.map(since),
        )
    }

    pub(super) fn plugin_ids(&self) -> &[String] {
        &self.plugin_ids
    }

    /// 見つかった判定プラグインを覚える。
    pub(super) fn set_plugin_ids(&mut self, ids: Vec<String>) {
        self.plugin_ids = ids;
    }

    pub(super) fn nonstop_sets(&self) -> &[crate::nonstop_menu::NonstopSetEntry] {
        &self.nonstop_sets
    }

    /// 保存済みのセットと、アリーナの接続状態を覚える。
    pub(super) fn set_nonstop_sets(
        &mut self,
        sets: Vec<crate::nonstop_menu::NonstopSetEntry>,
        arena_open: bool,
    ) {
        self.nonstop_sets = sets;
        self.arena_open = arena_open;
    }

    pub(super) fn open_nonstop_set(&self) -> Option<&crate::nonstop_menu::NonstopSetEntry> {
        self.nonstop_sets.get(self.nonstop_open)
    }

    /// 項目を選べるか。プラグイン・ノンストップミックスは、対象が1つも見つからないと選べない。
    /// ノンストップミックスは、アリーナに接続している間も選べない。
    pub(super) fn is_available(&self, mode: FrontMode) -> bool {
        mode.available()
            && match mode {
                FrontMode::Plugin => !self.plugin_ids.is_empty(),
                // 先頭の「IR のセット」があるので、保存済みのセットが無くても入れる。
                FrontMode::Nonstop => !self.arena_open,
                _ => true,
            }
    }

    /// 選べないモードの理由の翻訳キー。
    pub(super) fn unavailable_key(&self, mode: FrontMode) -> &'static str {
        if mode == FrontMode::Nonstop && self.arena_open {
            "front-mode-nonstop-arena"
        } else {
            mode.unavailable_key()
        }
    }

    /// セットの詳細で、操作の行が選べるか。プレイ・オートは遊べるセットだけ、編集・複製は読めたセットだけ。
    /// 削除は、読めないセットでもできる。
    fn nonstop_action_available(&self, action: NonstopAction) -> bool {
        let Some(set) = self.open_nonstop_set() else {
            return false;
        };
        match action {
            NonstopAction::Play | NonstopAction::Auto => !self.arena_open && set.playable(),
            NonstopAction::Edit | NonstopAction::Duplicate => set.plan.is_some(),
            NonstopAction::Delete => true,
        }
    }

    /// カーソルを動かす一覧の項目数。
    fn item_count(&self) -> usize {
        match self.stage {
            Some(FrontStage::PluginSelect) => self.plugin_ids.len(),
            // 先頭は「IR のセット」。保存済みのセットはその次から。
            Some(FrontStage::NonstopSelect) => self.nonstop_sets.len() + NONSTOP_TOP_ROWS,
            Some(FrontStage::NonstopDetail) => {
                NONSTOP_DETAIL_ACTIONS + self.open_nonstop_set().map_or(0, |set| set.songs.len())
            }
            Some(FrontStage::IrSets) => self.ir.rows().len(),
            Some(FrontStage::IrDetail) => self.ir_detail_rows(),
            _ => FrontMode::ALL.len(),
        }
    }

    /// 一覧の `index` 行（0始まり）にカーソルを置けるか。
    fn selectable(&self, index: usize) -> bool {
        match self.stage {
            Some(FrontStage::ModeSelect) => {
                FrontMode::ALL.get(index).is_some_and(|mode| self.is_available(*mode))
            }
            Some(FrontStage::PluginSelect) => index < self.plugin_ids.len(),
            Some(FrontStage::NonstopSelect) => index < self.nonstop_sets.len() + NONSTOP_TOP_ROWS,
            Some(FrontStage::IrSets) => index < self.ir.rows().len(),
            Some(FrontStage::IrDetail) => {
                index < IR_DETAIL_ACTIONS && self.ir_actions_available(index)
            }
            // 詳細は、操作の行だけ選べる。曲の行は見るだけ。
            Some(FrontStage::NonstopDetail) => {
                NonstopAction::at(index).is_some_and(|action| self.nonstop_action_available(action))
            }
            _ => false,
        }
    }

    /// カーソルが窓の中に入るよう、窓の先頭の行を直す。
    fn sync_scroll(&mut self) {
        let count = self.item_count();
        if self.cursor < self.scroll {
            self.scroll = self.cursor;
        } else if self.cursor >= self.scroll + LIST_WINDOW {
            self.scroll = self.cursor + 1 - LIST_WINDOW;
        }
        self.scroll = self.scroll.min(count.saturating_sub(LIST_WINDOW));
    }

    /// 窓に出す行の範囲。
    pub(super) fn window(&self) -> std::ops::Range<usize> {
        let count = self.item_count();
        let start = self.scroll.min(count);
        start..(start + LIST_WINDOW).min(count)
    }

    /// セットを選ぶ画面を出す。`last` が見つかればそこへカーソルを置く。
    pub(super) fn show_nonstop_select(&mut self, last: Option<&str>) {
        self.stage = Some(FrontStage::NonstopSelect);
        self.delete_armed = false;
        self.cursor = last
            .and_then(|id| self.nonstop_sets.iter().position(|set| set.id == id))
            .map_or(0, |index| index + NONSTOP_TOP_ROWS);
        self.scroll = 0;
        self.sync_scroll();
        self.notice = None;
        self.analog.reset();
        self.restart_timers();
    }

    /// セットの詳細を出す。遊べるセットはプレイの行に、遊べないセットは選べる最初の操作の行にカーソルを置く。
    pub(super) fn show_nonstop_detail(&mut self, set: usize) {
        self.nonstop_open = set;
        self.stage = Some(FrontStage::NonstopDetail);
        self.delete_armed = false;
        self.cursor = (0..NONSTOP_DETAIL_ACTIONS).find(|i| self.selectable(*i)).unwrap_or(0);
        self.scroll = 0;
        self.notice = None;
        self.analog.reset();
        self.restart_timers();
    }

    /// IR のセットの詳細の行数（操作 + 曲 + ランキング）。
    fn ir_detail_rows(&self) -> usize {
        let Some(row) = self.ir.open_row() else {
            return 0;
        };
        IR_DETAIL_ACTIONS + row.summary.tracks.len() + self.ir_ranking_rows()
    }

    /// ランキングの行数。取得中・失敗・空のときも1行の説明を出す。
    pub(super) fn ir_ranking_rows(&self) -> usize {
        match &self.ir.ranking {
            RankingState::Loaded(list) => list.len().clamp(1, RANKING_ROWS),
            _ => 1,
        }
    }

    /// IR のセットの詳細の操作の行が選べるか。
    fn ir_actions_available(&self, index: usize) -> bool {
        let Some(row) = self.ir.open_row() else {
            return false;
        };
        if self.arena_open || self.ir.is_busy() {
            return false;
        }
        match index {
            0 => row.all_present(),
            _ => row.imported_as.is_none(),
        }
    }

    /// IR のセットの一覧を出す。
    pub(super) fn show_ir_sets(&mut self) {
        self.stage = Some(FrontStage::IrSets);
        self.cursor = 0;
        self.scroll = 0;
        self.notice = None;
        self.analog.reset();
        self.restart_timers();
    }

    /// IR のセットの詳細を出す。
    pub(super) fn show_ir_detail(&mut self, set: usize) {
        self.ir.open = set;
        self.ir.ranking = RankingState::Idle;
        self.ir.error = None;
        self.ir.last_import_missing = None;
        self.stage = Some(FrontStage::IrDetail);
        self.scroll = 0;
        self.cursor = (0..IR_DETAIL_ACTIONS).find(|i| self.ir_actions_available(*i)).unwrap_or(0);
        self.notice = None;
        self.analog.reset();
        self.restart_timers();
    }

    /// プラグインを選ぶ画面を出す。`last` が見つかればそこへカーソルを置く。
    pub(super) fn show_plugin_select(&mut self, last: Option<&str>) {
        self.stage = Some(FrontStage::PluginSelect);
        self.cursor = last.and_then(|id| self.plugin_ids.iter().position(|v| v == id)).unwrap_or(0);
        self.notice = None;
        self.analog.reset();
        self.restart_timers();
    }

    pub(super) fn stage(&self) -> Option<FrontStage> {
        self.stage
    }

    pub(super) fn is_active(&self) -> bool {
        self.stage.is_some()
    }

    pub(super) fn cursor(&self) -> usize {
        self.cursor
    }

    pub(super) fn notice(&self) -> Option<&'static str> {
        self.notice
    }

    pub(super) fn set_notice(&mut self, key: &'static str) {
        self.notice = Some(key);
    }

    /// 設定の専用画面へ入る。カーソルは「設定」に置いたまま、戻ればそこへ帰る。
    pub(super) fn show_settings(&mut self) {
        self.stage = Some(FrontStage::Settings);
        self.notice = None;
        self.analog.reset();
    }

    /// ノンストップミックスの編集の専用画面へ入る。閉じれば `show_nonstop_select` で一覧へ戻る。
    pub(super) fn show_nonstop_editor(&mut self) {
        self.stage = Some(FrontStage::NonstopEditor);
        self.notice = None;
        self.delete_armed = false;
        self.analog.reset();
    }

    /// 設定の専用画面からモード選択へ戻る。カーソルは「設定」に置く。
    pub(super) fn close_settings(&mut self) {
        self.show_mode_select();
        self.cursor =
            FrontMode::ALL.iter().position(|mode| *mode == FrontMode::Settings).unwrap_or(0);
    }

    /// 選曲画面などからモード選択へ戻る。カーソルは「通常プレイ」へ置く。
    pub(super) fn show_mode_select(&mut self) {
        self.stage = Some(FrontStage::ModeSelect);
        self.cursor = 0;
        self.scroll = 0;
        self.notice = None;
        self.analog.reset();
        self.restart_timers();
    }

    /// モード選択を抜けて選曲へ進む。
    pub(super) fn leave(&mut self) {
        self.stage = None;
        self.notice = None;
        self.analog.reset();
    }

    /// 選べる項目だけを巡るようにカーソルを動かす。動いたら true。
    pub(super) fn move_cursor(&mut self, steps: i32) -> bool {
        if !self.stage.is_some_and(FrontStage::is_list) || steps == 0 {
            return false;
        }
        let before = self.cursor;
        self.notice = None;
        self.delete_armed = false;
        let direction = steps.signum();
        let count = self.item_count() as i32;
        if count == 0 {
            return false;
        }
        for _ in 0..steps.unsigned_abs() {
            let mut next = self.cursor as i32;
            // 選べない項目は飛ばす。選べる項目が1つもなければ動かさない。
            for _ in 0..count {
                next = (next + direction).rem_euclid(count);
                if self.selectable(next as usize) {
                    self.cursor = next as usize;
                    break;
                }
            }
        }
        if self.cursor != before {
            self.cursor_moved_at = Some(Instant::now());
            self.decided_at = None;
        }
        self.sync_scroll();
        self.cursor != before
    }

    pub(super) fn handle(&mut self, input: FrontInput) -> FrontCommand {
        match self.stage {
            None => FrontCommand::None,
            Some(FrontStage::Title) => {
                // タイトルは「ボタンを押してください」。何を押しても進む。
                self.stage = Some(FrontStage::ModeSelect);
                self.cursor = 0;
                self.notice = None;
                self.analog.reset();
                self.restart_timers();
                FrontCommand::StageChanged
            }
            Some(FrontStage::ModeSelect) => match input {
                FrontInput::Up => self.moved(-1),
                FrontInput::Down => self.moved(1),
                FrontInput::Confirm => {
                    let mode = FrontMode::ALL[self.cursor.min(FrontMode::ALL.len() - 1)];
                    if self.is_available(mode) {
                        FrontCommand::Run(mode)
                    } else {
                        FrontCommand::None
                    }
                }
                FrontInput::Back if self.has_title => {
                    self.stage = Some(FrontStage::Title);
                    self.notice = None;
                    self.analog.reset();
                    self.restart_timers();
                    FrontCommand::StageChanged
                }
                FrontInput::Back => FrontCommand::None,
            },
            Some(FrontStage::PluginSelect) => match input {
                FrontInput::Up => self.moved(-1),
                FrontInput::Down => self.moved(1),
                FrontInput::Confirm if self.cursor < self.plugin_ids.len() => {
                    FrontCommand::RunPlugin(self.cursor)
                }
                FrontInput::Confirm => FrontCommand::None,
                FrontInput::Back => {
                    // モード選択へ戻る。カーソルは「プラグイン」に置く。
                    self.show_mode_select();
                    self.cursor = FrontMode::ALL
                        .iter()
                        .position(|mode| *mode == FrontMode::Plugin)
                        .unwrap_or(0);
                    FrontCommand::StageChanged
                }
            },
            Some(FrontStage::NonstopSelect) => match input {
                FrontInput::Up => self.moved(-1),
                FrontInput::Down => self.moved(1),
                FrontInput::Confirm => self.nonstop_row_command(self.cursor),
                FrontInput::Back => {
                    // モード選択へ戻る。カーソルは「ノンストップミックス」に置く。
                    self.show_mode_select();
                    self.cursor = FrontMode::ALL
                        .iter()
                        .position(|mode| *mode == FrontMode::Nonstop)
                        .unwrap_or(0);
                    FrontCommand::StageChanged
                }
            },
            Some(FrontStage::Settings) => match input {
                FrontInput::Back => {
                    self.close_settings();
                    FrontCommand::StageChanged
                }
                _ => FrontCommand::None,
            },
            // 編集の専用画面は egui が描く。閉じる操作は egui 側（`sync_front_nonstop_editor`）で受ける。
            Some(FrontStage::NonstopEditor) => FrontCommand::None,
            Some(FrontStage::NonstopDetail) => match input {
                FrontInput::Up => self.moved(-1),
                FrontInput::Down => self.moved(1),
                FrontInput::Confirm => self.nonstop_detail_command(self.cursor),
                // 削除を決定したあとの「戻る」は、取り消すだけ（詳細に留まる）。
                FrontInput::Back if std::mem::take(&mut self.delete_armed) => FrontCommand::Moved,
                FrontInput::Back => {
                    // セットの一覧へ戻る。カーソルは開いていたセットに置く。
                    let last = self.open_nonstop_set().map(|set| set.id.clone());
                    self.show_nonstop_select(last.as_deref());
                    FrontCommand::StageChanged
                }
            },
            Some(FrontStage::IrSets) => match input {
                FrontInput::Up => self.moved(-1),
                FrontInput::Down => self.moved(1),
                FrontInput::Confirm if self.cursor < self.ir.rows().len() => {
                    FrontCommand::OpenIrSet(self.cursor)
                }
                FrontInput::Confirm => FrontCommand::None,
                FrontInput::Back => {
                    // セットの一覧へ戻る。カーソルは「IR のセット」に置く。
                    self.show_nonstop_select(None);
                    FrontCommand::StageChanged
                }
            },
            Some(FrontStage::IrDetail) => match input {
                FrontInput::Up => self.moved(-1),
                FrontInput::Down => self.moved(1),
                FrontInput::Confirm if self.selectable(self.cursor) => {
                    FrontCommand::RunIr { play: self.cursor == 0 }
                }
                FrontInput::Confirm => FrontCommand::None,
                FrontInput::Back => {
                    let open = self.ir.open;
                    self.show_ir_sets();
                    self.cursor = open.min(self.ir.rows().len().saturating_sub(1));
                    self.sync_scroll();
                    FrontCommand::StageChanged
                }
            },
        }
    }

    /// マウスで項目をクリックした。
    pub(super) fn click(&mut self, index: usize) -> FrontCommand {
        match self.stage {
            None => FrontCommand::None,
            Some(FrontStage::Title) => self.handle(FrontInput::Confirm),
            Some(FrontStage::Settings | FrontStage::NonstopEditor) => FrontCommand::None,
            Some(FrontStage::ModeSelect) => {
                let Some(mode) = FrontMode::ALL.get(index).copied() else {
                    return FrontCommand::None;
                };
                if !self.is_available(mode) {
                    return FrontCommand::None;
                }
                self.cursor = index;
                FrontCommand::Run(mode)
            }
            Some(FrontStage::PluginSelect) => {
                if index >= self.plugin_ids.len() {
                    return FrontCommand::None;
                }
                self.cursor = index;
                FrontCommand::RunPlugin(index)
            }
            Some(FrontStage::NonstopSelect) => {
                let index = self.scroll + index;
                if index >= self.nonstop_sets.len() + NONSTOP_TOP_ROWS {
                    return FrontCommand::None;
                }
                self.cursor = index;
                self.nonstop_row_command(index)
            }
            Some(FrontStage::IrSets) => {
                let index = self.scroll + index;
                if index >= self.ir.rows().len() {
                    return FrontCommand::None;
                }
                self.cursor = index;
                FrontCommand::OpenIrSet(index)
            }
            Some(FrontStage::IrDetail) => {
                let index = self.scroll + index;
                if !self.selectable(index) {
                    return FrontCommand::None;
                }
                self.cursor = index;
                FrontCommand::RunIr { play: index == 0 }
            }
            Some(FrontStage::NonstopDetail) => {
                let index = self.scroll + index;
                if !self.selectable(index) {
                    return FrontCommand::None;
                }
                self.cursor = index;
                self.nonstop_detail_command(index)
            }
        }
    }

    /// スキンの部品のクリック（image `act` のBMZ event）を、同じ入力をしたときの動きにする。
    /// `None` は部品の外のクリックで、タイトルでは「どれを押しても進む」ので決定になる。
    pub(super) fn skin_event(&mut self, event: Option<i32>) -> FrontCommand {
        use bmz_render::skin::{
            SKIN_EVENT_BMZ_FRONT_BACK, SKIN_EVENT_BMZ_FRONT_CONFIRM,
            SKIN_EVENT_BMZ_FRONT_ITEM_BASE, SKIN_EVENT_BMZ_FRONT_ITEM_LAST,
        };
        let title = self.stage == Some(FrontStage::Title);
        match event {
            Some(id @ SKIN_EVENT_BMZ_FRONT_ITEM_BASE..=SKIN_EVENT_BMZ_FRONT_ITEM_LAST) => {
                if title {
                    self.handle(FrontInput::Confirm)
                } else {
                    self.click((id - SKIN_EVENT_BMZ_FRONT_ITEM_BASE) as usize)
                }
            }
            Some(SKIN_EVENT_BMZ_FRONT_CONFIRM) => self.handle(FrontInput::Confirm),
            Some(SKIN_EVENT_BMZ_FRONT_BACK) => self.handle(FrontInput::Back),
            _ if title => self.handle(FrontInput::Confirm),
            _ => FrontCommand::None,
        }
    }

    /// マウスが項目の上にある。選べる項目ならカーソルを合わせる。
    pub(super) fn hover(&mut self, index: usize) {
        // 一覧の窓は、描画した行の番号で報告される。
        let index = match self.stage {
            Some(
                FrontStage::NonstopSelect
                | FrontStage::NonstopDetail
                | FrontStage::IrSets
                | FrontStage::IrDetail,
            ) => self.scroll + index,
            _ => index,
        };
        if self.selectable(index) {
            if self.cursor != index {
                self.cursor_moved_at = Some(Instant::now());
                self.decided_at = None;
                self.delete_armed = false;
            }
            self.cursor = index;
            self.sync_scroll();
        }
    }

    /// セットの一覧の `index` 行を決定したときの動き。
    fn nonstop_row_command(&self, index: usize) -> FrontCommand {
        if index < NONSTOP_IR_ROWS {
            FrontCommand::OpenIrSets
        } else if index == NONSTOP_ROW_CREATE {
            FrontCommand::CreateNonstopSet
        } else if index == NONSTOP_ROW_AUTO_CREATE {
            FrontCommand::AutoCreateNonstopSet
        } else if index - NONSTOP_TOP_ROWS < self.nonstop_sets.len() {
            FrontCommand::OpenNonstopSet(index - NONSTOP_TOP_ROWS)
        } else {
            FrontCommand::None
        }
    }

    /// セットの詳細の `index` 行を決定したときの動き。削除は2回目の決定で実行する。
    fn nonstop_detail_command(&mut self, index: usize) -> FrontCommand {
        let Some(action) = NonstopAction::at(index).filter(|_| self.selectable(index)) else {
            return FrontCommand::None;
        };
        let set = self.nonstop_open;
        match action {
            NonstopAction::Play => FrontCommand::RunNonstop { set, auto: false },
            NonstopAction::Auto => FrontCommand::RunNonstop { set, auto: true },
            NonstopAction::Delete if !self.delete_armed => {
                self.delete_armed = true;
                FrontCommand::Moved
            }
            NonstopAction::Delete => {
                self.delete_armed = false;
                FrontCommand::ManageNonstop { set, action }
            }
            NonstopAction::Edit | NonstopAction::Duplicate => {
                FrontCommand::ManageNonstop { set, action }
            }
        }
    }

    /// 削除の確認待ちか（詳細の「削除」の行に、もう一度決定する案内を出す）。
    pub(super) fn delete_armed(&self) -> bool {
        self.delete_armed
    }

    fn moved(&mut self, steps: i32) -> FrontCommand {
        if self.move_cursor(steps) { FrontCommand::Moved } else { FrontCommand::None }
    }
}

/// キーボード・コントローラーの解決済み入力を、タイトル・モード選択の操作へ変える。
/// 鍵盤・皿の決まりはクイックメニューと同じ（皿で上下、奇数鍵で決定、偶数鍵・E2・E4で戻る）。
/// 画面下の操作の案内。偶数鍵は、モード選択では「終了」の確認、その先の一覧では
/// 1つ前へ戻る。
fn front_hint_key(stage: FrontStage) -> &'static str {
    match stage {
        FrontStage::Title | FrontStage::ModeSelect => "front-mode-hint",
        _ => "front-list-hint",
    }
}

/// モード選択の項目の名前と説明。IR はログインの状態を名前と説明に出す。
fn front_mode_texts(
    text: &Localizer,
    mode: FrontMode,
    ir_account: Option<&str>,
) -> (String, String) {
    match (mode, ir_account) {
        (FrontMode::Ir, Some(name)) => {
            let mut args = FluentArgs::new();
            args.set("name", name);
            (
                text.text("front-mode-ir-signed-in"),
                text.format("front-mode-ir-signed-in-description", &args),
            )
        }
        _ => (text.text(mode.label_key()), text.text(mode.description_key())),
    }
}

/// 設定フォルダの IR までの経路（設定 → IR タブ → IR）を、今の一覧の上に積む。
fn push_ir_settings_path(
    folder_stack: &mut Vec<String>,
    selected_index_stack: &mut Vec<usize>,
    selected_index: usize,
) {
    use crate::config::settings_catalog::SettingsTab;
    use crate::screens::settings_model::{CONFIG_IR_PATH, CONFIG_ROOT_PATH, tab_path};

    // すでに設定フォルダの中なら、その手前まで戻してから積み直す。
    let mut back_index = selected_index;
    if let Some(start) = folder_stack.iter().position(|path| path.starts_with(CONFIG_ROOT_PATH)) {
        back_index = selected_index_stack.get(start).copied().unwrap_or(0);
        folder_stack.truncate(start);
        selected_index_stack.truncate(start);
    }
    // 戻ったときのカーソル（0 行目は「閉じる」「戻る」）。
    let tab_row = 1 + SettingsTab::ALL.iter().position(|tab| *tab == SettingsTab::Ir).unwrap_or(0);
    folder_stack.extend([
        CONFIG_ROOT_PATH.to_string(),
        tab_path(SettingsTab::Ir),
        CONFIG_IR_PATH.to_string(),
    ]);
    selected_index_stack.extend([back_index, tab_row, 1]);
}

/// 設定画面の見本のタイトル・モード選択の項目。IR のアカウント名やアリーナの有無は
/// 使わず、すべて選べる状態にする。
pub(super) fn preview_front_items(text: &Localizer) -> Vec<bmz_render::scene::FrontItemSnapshot> {
    FrontMode::ALL
        .iter()
        .take(bmz_render::skin::SKIN_FRONT_ITEM_COUNT)
        .map(|mode| {
            let (label, description) = front_mode_texts(text, *mode, None);
            bmz_render::scene::FrontItemSnapshot {
                label,
                description,
                available: true,
                status: None,
            }
        })
        .collect()
}

pub(super) fn front_input_for(
    standard: Option<StandardKey>,
    system: SystemInput,
) -> Option<FrontInput> {
    match standard {
        Some(StandardKey::ArrowUp) => return Some(FrontInput::Up),
        Some(StandardKey::ArrowDown) => return Some(FrontInput::Down),
        Some(StandardKey::Enter) => return Some(FrontInput::Confirm),
        Some(StandardKey::Escape) => return Some(FrontInput::Back),
        _ => {}
    }
    match quick_menu_input_for(system)? {
        QuickMenuInput::Up => Some(FrontInput::Up),
        QuickMenuInput::Down => Some(FrontInput::Down),
        QuickMenuInput::Run => Some(FrontInput::Confirm),
        QuickMenuInput::Close => Some(FrontInput::Back),
    }
}

impl WinitApp {
    pub(super) fn front_active(&self) -> bool {
        self.front.is_active()
    }

    /// 今の画面に使うスキンの種類。プラグイン選択はスキン化しない（常にBMZの画面）。
    fn front_skin_kind(&self) -> Option<SkinKind> {
        match self.front.stage()? {
            FrontStage::Title => Some(SkinKind::Title),
            FrontStage::ModeSelect => Some(SkinKind::ModeSelect),
            FrontStage::PluginSelect
            | FrontStage::NonstopSelect
            | FrontStage::NonstopDetail
            | FrontStage::IrSets
            | FrontStage::IrDetail
            | FrontStage::Settings
            | FrontStage::NonstopEditor => None,
        }
    }

    /// 今の画面をスキンで描くか。スキンが無い・読めない・合わないときは false で、
    /// BMZが描く画面（egui）にフォールバックする。
    pub(super) fn front_skin_installed(&self) -> bool {
        match self.front_skin_kind() {
            Some(SkinKind::Title) => self.renderer.has_title_skin(),
            Some(SkinKind::ModeSelect) => self.renderer.has_mode_select_skin(),
            _ => false,
        }
    }

    /// スキンを読み込み中か。読み込み中はBMZの画面を出さず、背景だけを描く（画面のちらつき防止）。
    /// 読み込みが失敗・終了すれば解除され、フォールバックの画面が出る。
    fn front_skin_loading(&self) -> bool {
        self.front_skin_kind().is_some_and(|kind| self.skin.skin_pipeline.is_pending(kind))
    }

    /// スキンへ渡すタイトル・モード選択の値。
    pub(super) fn front_screen_state(&self) -> bmz_render::scene::FrontScreenState {
        let Some(panel) = self.front_panel_data() else {
            return Default::default();
        };
        let (enter_ms, cursor_moved_ms, decided_ms) = self.front.timer_values(Instant::now());
        bmz_render::scene::FrontScreenState {
            skinned: self.front_skin_installed(),
            mode_select: panel.mode_select,
            version: panel.version,
            heading: panel.heading,
            press_any: panel.press_any,
            hint: panel.hint,
            notice: panel.notice,
            items: panel
                .items
                .into_iter()
                .take(bmz_render::skin::SKIN_FRONT_ITEM_COUNT)
                .map(|item| bmz_render::scene::FrontItemSnapshot {
                    label: item.label,
                    description: item.description,
                    available: item.available,
                    status: item.status,
                })
                .collect(),
            cursor: panel.cursor,
            enter_ms,
            cursor_moved_ms,
            decided_ms,
        }
    }

    /// egui へ渡すタイトル・モード選択の表示内容。スキンで描くときは `None`。
    pub(super) fn front_menu_panel(&self) -> Option<crate::front_menu_ui::FrontMenuPanel> {
        if self.front_skin_installed() || self.front_skin_loading() {
            return None;
        }
        self.front_panel_data()
    }

    fn front_panel_data(&self) -> Option<crate::front_menu_ui::FrontMenuPanel> {
        let stage = self.front.stage()?;
        if matches!(stage, FrontStage::Settings | FrontStage::NonstopEditor) {
            // 設定・編集の画面は egui の BMZ メニュー（全画面）が描くので、一覧は出さない。
            return None;
        }
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let mut args = FluentArgs::new();
        args.set("version", env!("CARGO_PKG_VERSION"));
        let mut heading = text.text("front-mode-title");
        let mut notice = self.front.notice().map(|key| text.text(key));
        let (items, cursor): (Vec<_>, usize) = match stage {
            FrontStage::PluginSelect => {
                heading = text.text("front-plugin-title");
                let items = self
                    .front
                    .plugin_ids()
                    .iter()
                    .map(|id| crate::front_menu_ui::FrontMenuPanelItem {
                        label: id.clone(),
                        description: text.text("front-plugin-item-description"),
                        available: true,
                        status: None,
                    })
                    .collect();
                (items, self.front.cursor())
            }
            FrontStage::NonstopSelect => {
                heading = text.text("front-nonstop-title");
                let window = self.front.window();
                let top =
                    |label: &str, description: &str| crate::front_menu_ui::FrontMenuPanelItem {
                        label: text.text(label),
                        description: text.text(description),
                        available: true,
                        status: None,
                    };
                let mut all = vec![
                    top("front-nonstop-ir", "front-nonstop-ir-description"),
                    top("front-nonstop-create", "front-nonstop-create-description"),
                    top("front-nonstop-auto-create", "front-nonstop-auto-create-description"),
                ];
                all.extend(
                    self.front.nonstop_sets().iter().map(|set| nonstop_set_item(&text, set)),
                );
                let items = all[window.clone()].to_vec();
                (items, self.front.cursor().saturating_sub(window.start))
            }
            FrontStage::IrSets => {
                heading = text.text("front-ir-title");
                let window = self.front.window();
                match &self.front.ir.list {
                    super::front_menu_ir::IrList::Loading | super::front_menu_ir::IrList::Idle => {
                        notice = notice.or_else(|| Some(text.text("front-ir-loading")));
                    }
                    super::front_menu_ir::IrList::Failed(error) => {
                        notice =
                            notice.or_else(|| Some(text.text(crate::nonstop_ir::error_key(error))));
                    }
                    super::front_menu_ir::IrList::Loaded { rows, .. } if rows.is_empty() => {
                        notice = notice.or_else(|| Some(text.text("front-ir-empty")));
                    }
                    super::front_menu_ir::IrList::Loaded { .. } => {}
                }
                let items = self.front.ir.rows()[window.clone()]
                    .iter()
                    .map(|row| ir_set_item(&text, row))
                    .collect();
                (items, self.front.cursor().saturating_sub(window.start))
            }
            FrontStage::IrDetail => {
                let window = self.front.window();
                let row = self.front.ir.open_row();
                heading = row.map_or_else(String::new, |row| row.summary.name.clone());
                notice = notice.or_else(|| ir_detail_notice(&text, &self.front));
                let items = window
                    .clone()
                    .filter_map(|index| {
                        row.map(|row| ir_detail_item(&text, &self.front, row, index))
                    })
                    .collect();
                (items, self.front.cursor().saturating_sub(window.start))
            }
            FrontStage::NonstopDetail => {
                let window = self.front.window();
                let set = self.front.open_nonstop_set();
                heading = set.map_or_else(String::new, |set| set.name.clone());
                if let Some(set) = set {
                    notice = notice.or_else(|| nonstop_detail_notice(&text, set));
                }
                let items = (window.clone())
                    .filter_map(|row| {
                        set.map(|set| nonstop_detail_item(&text, &self.front, set, row))
                    })
                    .collect();
                (items, self.front.cursor().saturating_sub(window.start))
            }
            _ => {
                let items = FrontMode::ALL
                    .iter()
                    .map(|mode| {
                        let available = self.front.is_available(*mode);
                        let (label, description) = front_mode_texts(
                            &text,
                            *mode,
                            self.boot.profile_config.ir.bms_ir_account_name(),
                        );
                        crate::front_menu_ui::FrontMenuPanelItem {
                            label,
                            description,
                            available,
                            status: (!available)
                                .then(|| text.text(self.front.unavailable_key(*mode))),
                        }
                    })
                    .collect();
                (items, self.front.cursor())
            }
        };
        Some(crate::front_menu_ui::FrontMenuPanel {
            mode_select: stage != FrontStage::Title,
            version: text.format("front-title-version", &args),
            press_any: text.text("front-title-press-any"),
            heading,
            items,
            cursor,
            hint: text.text(front_hint_key(stage)),
            notice,
        })
    }

    /// egui のマウス操作を反映する。
    pub(super) fn apply_front_menu_output(
        &mut self,
        output: crate::front_menu_ui::FrontMenuUiOutput,
    ) {
        if !self.front.is_active() {
            return;
        }
        if output.title_clicked {
            self.apply_front_input(FrontInput::Confirm);
            return;
        }
        if let Some(index) = output.hovered {
            self.apply_front_hover(index);
        }
        if let Some(index) = output.clicked {
            self.apply_front_click(index);
        }
    }

    /// スキンの部品をクリックした。スキンが無い間は呼ばれない（egui側が受ける）。
    /// 操作はキーボード・コントローラーと同じ決まりで、スキンは見た目だけを決める。
    pub(super) fn handle_front_skin_click(&mut self, button: MouseButton, x: f32, y: f32) {
        if button != MouseButton::Left || !self.front_skin_installed() {
            return;
        }
        // 終了確認などクイックメニューが開いている間は、そちらを優先する。
        if self.ui.quick_menu.is_open() {
            return;
        }
        let AppSceneSnapshot::Front(snapshot) = self.scene_snapshot() else {
            return;
        };
        let event = match self.renderer.front_skin_click_hit(&snapshot, x, y).map(|hit| hit.target)
        {
            Some(SkinClickTarget::Event { event_id, .. }) => Some(event_id),
            _ => None,
        };
        let command = self.front.skin_event(event);
        self.run_front_command(command);
    }

    /// モード選択から開いた編集画面の試聴・試奏のあと、同じ専用画面へ戻る（編集中の内容はそのまま）。
    pub(super) fn return_to_nonstop_editor_scene(&mut self) {
        self.return_to_mode_select();
        self.front.show_nonstop_editor();
        if let Some(egui) = self.ui.egui.as_mut() {
            egui.open_nonstop_editor_scene();
        }
    }

    /// ノンストップミックスのあと、セットの一覧へ戻る。
    pub(super) fn return_to_nonstop_menu(&mut self) {
        self.return_to_mode_select();
        self.enter_nonstop_mode();
    }

    /// 選曲画面などからモード選択へ戻る。
    pub(super) fn return_to_mode_select(&mut self) {
        if self.front.is_active() {
            return;
        }
        tracing::info!("returning to mode select");
        self.clear_select_hold();
        self.reset_select_analog_scroll();
        self.select.select_exit_hold_started_at = None;
        self.select.select_back_hold.clear();
        self.select.select_exit_requested = false;
        self.close_quick_menu(false);
        // アリーナが開いていれば閉じる（BMZ メニューの「閉じる」と同じ）。
        // モード選択では、何も接続しない・何も動かさない。
        self.close_arena_on_leaving_select();
        // 判定プラグインはプラグインモードの中だけ。モード選択へ戻ると外れる。
        self.set_active_judge_plugin(None);
        self.refresh_front_plugins();
        self.refresh_front_nonstop();
        self.front.show_mode_select();
        self.play_system_sound(crate::system_sound::SoundType::FolderClose);
    }

    /// モード選択へ戻るとき、開いている Arena を閉じる。閉じていれば何もしない。
    fn close_arena_on_leaving_select(&mut self) {
        if !self.integrations.arena.is_open() {
            return;
        }
        self.integrations.arena.close();
        #[cfg(feature = "arena")]
        {
            self.play.arena_play = None;
            self.integrations.arena_option_choice = None;
        }
    }

    /// タイトル・モード選択の操作を受ける。処理したら true。
    pub(super) fn apply_front_input(&mut self, input: FrontInput) -> bool {
        if !self.front.is_active() {
            return false;
        }
        let command = self.front.handle(input);
        self.run_front_command(command);
        true
    }

    pub(super) fn apply_front_click(&mut self, index: usize) {
        let command = self.front.click(index);
        self.run_front_command(command);
    }

    pub(super) fn apply_front_hover(&mut self, index: usize) {
        self.front.hover(index);
    }

    fn run_front_command(&mut self, command: FrontCommand) {
        match command {
            FrontCommand::None => {}
            FrontCommand::Moved => self.play_system_sound(crate::system_sound::SoundType::Scratch),
            FrontCommand::StageChanged => {
                // モード選択へ入る・戻るたびに、保存済みのセットとアリーナの接続を見直す。
                if self.front.stage() == Some(FrontStage::ModeSelect) {
                    self.refresh_front_nonstop();
                }
                self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
            }
            FrontCommand::Run(mode) => {
                self.front.mark_decided();
                self.run_front_mode(mode);
            }
            FrontCommand::RunPlugin(index) => {
                self.front.mark_decided();
                if let Some(id) = self.front.plugin_ids().get(index).cloned() {
                    self.enter_plugin_play_select(id);
                }
            }
            FrontCommand::OpenNonstopSet(index) => {
                self.front.mark_decided();
                self.front.show_nonstop_detail(index);
                self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
            }
            FrontCommand::RunNonstop { set, auto } => {
                self.front.mark_decided();
                self.run_nonstop_set(set, auto);
            }
            FrontCommand::CreateNonstopSet => {
                self.front.mark_decided();
                self.enter_nonstop_editor(NonstopEditorEntry::New);
            }
            FrontCommand::AutoCreateNonstopSet => {
                self.front.mark_decided();
                self.enter_nonstop_editor(NonstopEditorEntry::Auto);
            }
            FrontCommand::ManageNonstop { set, action } => {
                self.front.mark_decided();
                self.manage_nonstop_set(set, action);
            }
            FrontCommand::OpenIrSets => {
                self.front.mark_decided();
                self.enter_ir_sets();
            }
            FrontCommand::OpenIrSet(index) => {
                self.front.mark_decided();
                self.open_ir_set(index);
            }
            FrontCommand::RunIr { play } => {
                self.front.mark_decided();
                self.run_ir_set(play);
            }
        }
    }

    /// `data/judges/` の判定プラグインを読み直す。
    pub(super) fn refresh_front_plugins(&mut self) {
        let dir = crate::judge_plugins::judges_dir(&self.boot.app_paths);
        let ids = crate::judge_plugins::list_plugin_files(&dir).into_iter().map(|f| f.id).collect();
        self.front.set_plugin_ids(ids);
    }

    /// 保存済みのノンストップミックスのセットを読み直す。アリーナの接続状態も見る。
    pub(super) fn refresh_front_nonstop(&mut self) {
        let sets =
            crate::nonstop_menu::scan_nonstop_sets(&self.boot.profile_paths, &self.boot.library_db);
        self.front.set_nonstop_sets(sets, self.integrations.arena.is_open());
    }

    /// ノンストップミックス。保存済みのセットの一覧を出す。1つも無いときは理由を出して留まる。
    fn enter_nonstop_mode(&mut self) {
        self.refresh_front_nonstop();
        if !self.front.is_available(FrontMode::Nonstop) {
            let key = self.front.unavailable_key(FrontMode::Nonstop);
            self.front.set_notice(key);
            return;
        }
        let last = self.play.nonstop_set.as_ref().map(|plan| plan.id.clone());
        self.front.show_nonstop_select(last.as_deref());
        self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
    }

    /// 詳細で選んだセットを、プレイまたはオートで通し再生で始める。
    /// 遊べないセットは始めない（詳細の行が選べないので、ここへは来ない）。
    fn run_nonstop_set(&mut self, set: usize, auto: bool) {
        if self.integrations.arena.is_open() {
            // 詳細を開いたあとにアリーナへ接続した場合。
            self.front.set_notice("front-mode-nonstop-arena");
            return;
        }
        let Some(entry) = self.front.nonstop_sets().get(set) else {
            return;
        };
        let (Some(plan), true) = (entry.plan.clone(), entry.playable()) else {
            return;
        };
        tracing::info!(set_id = %entry.id, auto, "starting a nonstop mix from the mode select");
        self.front.leave();
        self.start_nonstop_mix(plan, auto);
    }

    /// 判定プラグインを使う・外す。成績の読み先（`judges/<id>/score.db`）と選曲の一覧が変わる。
    pub(super) fn set_active_judge_plugin(&mut self, id: Option<String>) {
        if self.boot.profile_config.play.active_judge_plugin == id {
            return;
        }
        let before = SelectScoreContext::from_profile(&self.boot.profile_config);
        match id {
            Some(id) => self.boot.profile_config.play.enter_plugin_mode(id),
            None => self.boot.profile_config.play.leave_plugin_mode(),
        }
        self.sync_changed_select_score_context(before);
    }

    /// プラグインモード。1つなら選ばずに入り、2つ以上なら選ぶ画面を出す。
    fn enter_plugin_mode(&mut self) {
        self.refresh_front_plugins();
        match self.front.plugin_ids() {
            [] => self.front.set_notice("front-mode-plugin-none"),
            [only] => {
                let id = only.clone();
                self.enter_plugin_play_select(id);
            }
            _ => {
                let last = self.boot.profile_config.play.judge_plugin.clone();
                self.front.show_plugin_select(last.as_deref());
                self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
            }
        }
    }

    /// 判定プラグインで遊ぶ選曲画面へ入る（単曲だけ）。
    fn enter_plugin_play_select(&mut self, id: String) {
        tracing::info!(plugin = %id, "entering plugin mode");
        self.set_active_judge_plugin(Some(id));
        self.set_select_course_only(false);
        self.front.leave();
        self.request_scene_skin(SkinKind::Select);
        self.restart_select_scene_timers();
        self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
    }

    fn run_front_mode(&mut self, mode: FrontMode) {
        tracing::info!(?mode, "mode select item chosen");
        match mode {
            FrontMode::Normal => self.enter_normal_play_select(),
            FrontMode::Settings => {
                // 専用の設定画面へ入る。閉じれば（sync_front_settings）モード選択へ戻る。
                self.front.show_settings();
                if let Some(egui) = self.ui.egui.as_mut() {
                    egui.open_settings_scene();
                }
                self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
            }
            FrontMode::Ir => self.enter_ir_settings_folder(),
            FrontMode::Exit => {
                // 今のクイックメニューの「終了」と同じ確認を出す。
                let context = QuickMenuContext::default();
                if let Some(menu) =
                    QuickMenu::open_exit_confirm(SystemButtonScreen::ModeSelect, context)
                {
                    self.ui.quick_menu.menu = Some(menu);
                    self.play_system_sound(crate::system_sound::SoundType::OptionOpen);
                }
            }
            FrontMode::Course => self.enter_course_select(),
            FrontMode::Arena => self.enter_arena_select(),
            FrontMode::Plugin => self.enter_plugin_mode(),
            FrontMode::Nonstop => self.enter_nonstop_mode(),
        }
    }

    /// アリーナ: BMZ メニューの「Arena を開く」と同じ処理で接続し、選曲画面へ入る。
    /// 開けない（BMS-IR にログインしていない等）ときは理由を出して、モード選択に留まる。
    /// ここで初めて接続・スレッドができる。選ぶまでは何も作らない。
    fn enter_arena_select(&mut self) {
        let profile = &self.boot.profile_config;
        let result = self.integrations.arena.enter_mode(
            &self.boot.profile_paths.root_dir,
            &profile.id,
            profile.play.rule_mode,
        );
        match result {
            Ok(()) => self.enter_normal_play_select(),
            Err(key) => {
                tracing::info!(reason = key, "arena mode could not be entered");
                self.front.set_notice(key);
            }
        }
    }

    /// 通常プレイの選曲画面へ入る。
    fn enter_normal_play_select(&mut self) {
        self.set_active_judge_plugin(None);
        self.set_select_course_only(false);
        self.front.leave();
        // 選曲の演出はここから始める。スキンが読み込み中なら読み込み完了を待つ。
        self.request_scene_skin(SkinKind::Select);
        self.restart_select_scene_timers();
        self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
    }

    /// 通常の選曲画面へ入り、設定フォルダの IR を開く。戻る操作で設定のフォルダを順にたどり、
    /// 元の一覧へ戻る。
    fn enter_ir_settings_folder(&mut self) {
        self.enter_normal_play_select();
        push_ir_settings_path(
            &mut self.select.folder_stack,
            &mut self.select.selected_index_stack,
            self.select.selected_index,
        );
        // 0 行目は「戻る」。最初の操作の行にカーソルを置く。
        self.select.selected_index = 1;
        self.reload_select_items();
    }

    /// コース・段位だけを並べた選曲画面へ入る。
    fn enter_course_select(&mut self) {
        self.set_active_judge_plugin(None);
        self.set_select_course_only(true);
        self.front.leave();
        self.request_scene_skin(SkinKind::Select);
        self.restart_select_scene_timers();
        self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
    }

    /// 選曲のモード（通常 / コース・段位）を切り替える。変わるときは一覧をルートから読み直す。
    pub(super) fn set_select_course_only(&mut self, course_only: bool) {
        if self.select.course_only == course_only {
            return;
        }
        self.select.course_only = course_only;
        self.set_search_mode(false);
        self.select.folder_stack.clear();
        self.select.selected_index_stack.clear();
        self.select.selected_index = 0;
        self.select.selection_generation = self.select.selection_generation.wrapping_add(1);
        self.reload_select_items();
    }

    /// アナログ皿の回転量。モード選択では上下の移動に使う。処理したら true。
    pub(super) fn route_front_axis_ticks(
        &mut self,
        device: DeviceId,
        axis: &str,
        ticks: i32,
    ) -> bool {
        if !self.front.stage().is_some_and(FrontStage::is_list) {
            return false;
        }
        if self.ui.quick_menu.is_open() {
            return false;
        }
        let Some(delta) = self.resolve_gamepad_axis_tick(device, axis, ticks).scene_scroll else {
            return true;
        };
        let ticks_per_scroll = self.boot.profile_config.input.analog_ticks_per_scroll.max(1) as i32;
        let idle_after = Duration::from_millis(SELECT_ANALOG_SCROLL_TOLERANCE_MS);
        let steps = self.front.analog.push(delta, Instant::now(), ticks_per_scroll, idle_after);
        if self.front.move_cursor(steps) {
            self.play_system_sound(crate::system_sound::SoundType::Scratch);
        }
        true
    }

    /// 設定の専用画面が閉じられていたら（Escape・戻るボタン・E4・F1）、モード選択へ戻る。
    /// 毎フレーム egui の描画のあとに呼ぶ。
    pub(super) fn sync_front_settings(&mut self) {
        if self.front.stage() != Some(FrontStage::Settings) {
            return;
        }
        if self.ui.egui.as_ref().is_some_and(|egui| egui.is_settings_scene()) {
            return;
        }
        self.front.close_settings();
        self.refresh_front_nonstop();
        self.play_system_sound(crate::system_sound::SoundType::FolderClose);
    }

    /// 編集の専用画面を開く。開けないとき（保存したセットを読めないなど）は理由を出して一覧に留まる。
    fn enter_nonstop_editor(&mut self, entry: NonstopEditorEntry) {
        use crate::nonstop_editor::host::now_ms;
        use crate::nonstop_editor::session::Page;
        if self.ui.egui.is_none() {
            return;
        }
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let (paths, library) = (&self.boot.profile_paths, &self.boot.library_db);
        let host = &mut self.ui.nonstop_editor;
        // 保存名が重ならないよう、先に一覧を読んでおく。
        host.session.prepare_for_scene();
        host.pump(paths, library);
        let now = now_ms();
        match &entry {
            NonstopEditorEntry::New => {
                host.session.new_set(&text.text("nonstop-editor-new-name"), now);
            }
            NonstopEditorEntry::Auto => {
                // 同じ瞬間の連続で同じ案にならないよう、時刻を種にする。
                let seed = u64::try_from(now).unwrap_or_default();
                host.session.begin_quick_create(&text.text("nonstop-editor-new-name"), now, seed);
            }
            NonstopEditorEntry::Edit(id) => {
                host.session.open(id);
                host.pump(paths, library);
            }
        }
        if host.session.page() != Page::Edit {
            host.session.clear_status();
            self.front.set_notice("front-nonstop-edit-failed");
            return;
        }
        self.front.show_nonstop_editor();
        if let Some(egui) = self.ui.egui.as_mut() {
            egui.open_nonstop_editor_scene();
        }
        self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
    }

    /// セットの詳細の「編集」「複製」「削除」。
    fn manage_nonstop_set(&mut self, set: usize, action: NonstopAction) {
        let Some(entry) = self.front.nonstop_sets().get(set) else {
            return;
        };
        let (id, name) = (entry.id.clone(), entry.name.clone());
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        match action {
            NonstopAction::Edit => self.enter_nonstop_editor(NonstopEditorEntry::Edit(id)),
            NonstopAction::Duplicate => {
                let mut args = FluentArgs::new();
                args.set("name", if name.is_empty() { id.as_str() } else { name.as_str() });
                let copy_name = text.format("nonstop-editor-copy-name", &args);
                let result = crate::nonstop_editor::host::duplicate(
                    &self.boot.profile_paths,
                    &id,
                    &copy_name,
                );
                self.refresh_front_nonstop();
                match result {
                    Ok(new_id) => {
                        self.front.show_nonstop_select(Some(&new_id));
                        self.front.set_notice("front-nonstop-duplicated");
                    }
                    Err(error) => {
                        tracing::warn!(%error, id, "failed to duplicate a nonstop mix set");
                        self.front.set_notice("front-nonstop-manage-failed");
                    }
                }
                self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
            }
            NonstopAction::Delete => {
                let result = crate::nonstop_editor::host::delete_set(&self.boot.profile_paths, &id);
                self.refresh_front_nonstop();
                self.front.show_nonstop_select(None);
                match result {
                    Ok(()) => self.front.set_notice("front-nonstop-deleted"),
                    Err(error) => {
                        tracing::warn!(%error, id, "failed to delete a nonstop mix set");
                        self.front.set_notice("front-nonstop-manage-failed");
                    }
                }
                self.play_system_sound(crate::system_sound::SoundType::FolderClose);
            }
            NonstopAction::Play | NonstopAction::Auto => {}
        }
    }

    /// 編集の専用画面が閉じられていたら（戻るボタン・Escape・F1・E2・E4、編集画面の「戻る」、
    /// 「おまかせで作る」の保存）、セットの一覧（作ったセットがあればその詳細）へ戻る。
    /// 毎フレーム egui の描画のあとに呼ぶ。
    pub(super) fn sync_front_nonstop_editor(&mut self) {
        use crate::nonstop_editor::session::Page;
        if self.front.stage() != Some(FrontStage::NonstopEditor) {
            return;
        }
        let scene_open = self.ui.egui.as_ref().is_some_and(|egui| egui.is_settings_scene());
        let session = &mut self.ui.nonstop_editor.session;
        let saved = session.take_quick_saved();
        if saved.is_none() && scene_open && session.page() == Page::Edit {
            return;
        }
        let last = saved.clone().or_else(|| session.plan().map(|plan| plan.id.clone()));
        if saved.is_some() {
            session.discard_and_close();
        } else {
            session.leave_keeping_draft();
        }
        if let Some(egui) = self.ui.egui.as_mut() {
            egui.close_menu();
        }
        self.refresh_front_nonstop();
        let created =
            saved.and_then(|id| self.front.nonstop_sets().iter().position(|s| s.id == id));
        match created {
            // 「おまかせで作る」で保存できた。そのまま詳細で、プレイ・編集ができる。
            Some(index) => {
                self.front.show_nonstop_detail(index);
                self.front.set_notice("front-nonstop-auto-created");
            }
            None => self.front.show_nonstop_select(last.as_deref()),
        }
        self.play_system_sound(crate::system_sound::SoundType::FolderClose);
    }

    /// モード選択の偶数鍵（黒鍵）の長押し終了が働く状態か。
    /// 時間が0のときは、長押しでは終了しない（押した時に「終了」の確認を出すだけ）。
    fn black_key_exit_enabled(&self) -> bool {
        self.front.stage() == Some(FrontStage::ModeSelect)
            && !self.ui.quick_menu.is_open()
            && self.boot.profile_config.select.exit_hold_ms > 0
            && !self.ui.egui.as_ref().is_some_and(|egui| egui.is_menu_visible())
    }

    fn black_key_exit_hold(&self) -> Duration {
        Duration::from_millis(u64::from(self.boot.profile_config.select.exit_hold_ms))
    }

    /// 偶数鍵の押下・離上をモード選択の長押し終了として扱う。処理したら true。
    fn route_front_black_key(
        &mut self,
        system: SystemInput,
        pressed: bool,
        source: Option<&InputSource>,
    ) -> bool {
        let SystemInput::Key(lane) = system else {
            return false;
        };
        if !BlackKeyHold::is_black(lane) {
            return false;
        }
        if pressed {
            if self.front.stage() == Some(FrontStage::ModeSelect)
                && self.boot.profile_config.select.exit_hold_ms == 0
            {
                self.run_front_command(FrontCommand::Run(FrontMode::Exit));
                return true;
            }
            if !self.black_key_exit_enabled() {
                return false;
            }
            if !self.front.black_hold.is_active() {
                self.front.hold.black_source = source.cloned();
            }
            self.front.black_hold.press(lane, Instant::now());
            return true;
        }
        if !self.front.black_hold.is_active() {
            return false;
        }
        // 同じレーンに割り当てた別の機器を離しても、戻らない。
        if self.front.hold.black_source.as_ref() != source {
            return true;
        }
        // 押している間に確認やメニューを開いたときは、何もしない。
        if self.front.black_hold.release(lane) == BlackKeyRelease::ShortPress
            && self.black_key_exit_enabled()
        {
            self.run_front_command(FrontCommand::Run(FrontMode::Exit));
        }
        true
    }

    /// 毎フレーム: 偶数鍵を押し切ったら、確認なしで終了する。
    /// 画面が変わった・メニューを開いた・離した通知が無いまま離れていたときは、長押しを捨てる。
    pub(super) fn tick_front_black_hold(&mut self) {
        if !self.front.black_hold.is_active() {
            return;
        }
        if !self.black_key_exit_enabled() || !self.front_black_source_held() {
            self.front.black_hold.clear();
            return;
        }
        if self.front.black_hold.poll_due(Instant::now(), self.black_key_exit_hold()) {
            tracing::info!("exit requested by holding an even key on mode select");
            self.select.select_exit_requested = true;
        }
    }

    /// egui へ渡す、長押しの進み具合の表示。
    pub(super) fn front_exit_hold_panel(&self) -> Option<crate::front_menu_ui::FrontExitHoldPanel> {
        let progress =
            self.front.black_hold.progress(Instant::now(), self.black_key_exit_hold())?;
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        Some(crate::front_menu_ui::FrontExitHoldPanel {
            progress,
            label: text.text("front-exit-hold"),
        })
    }

    /// キーボードの入力。タイトル・モード選択が出ている間は、ほかの画面へ流さない。
    /// 処理したら true。
    pub(super) fn route_front_keyboard(&mut self, event: &Stroke) -> bool {
        if !self.front.is_active() {
            return false;
        }
        if event.state != ElementState::Pressed {
            let control_event = ControlInputEvent::keyboard(event);
            self.input.track_control(&control_event);
            if self.front.black_hold.is_active() {
                let input = self.resolve_control_event(control_event);
                let system = classify_system_input(input.scene());
                self.route_front_black_key(system, false, input.source());
            }
            return true;
        }
        if event.repeat {
            return true;
        }
        if self.ui.egui.as_ref().is_some_and(|egui| egui.is_menu_visible()) {
            // BMZ メニュー（設定）を操作中。
            return true;
        }
        let control_event = ControlInputEvent::keyboard(event);
        self.input.track_control(&control_event);
        let input = self.resolve_control_event(control_event);
        if self.ui.quick_menu.is_open() {
            // 終了の確認などは、キーボードでも同じ決まりで操作する。
            let system = classify_system_input(input.scene());
            if let Some(menu_input) = quick_menu_keyboard_input(input.scene().standard(), system) {
                self.apply_quick_menu_input(menu_input);
            }
            return true;
        }
        let system = classify_system_input(input.scene());
        if self.route_front_black_key(system, true, input.source()) {
            return true;
        }
        let front_input =
            front_input_for(input.scene().standard(), classify_system_input(input.scene()))
                // タイトルは何を押しても進む。
                .or((self.front.stage() == Some(FrontStage::Title)).then_some(FrontInput::Confirm));
        if let Some(front_input) = front_input {
            let stage = self.front.stage();
            self.apply_front_input(front_input);
            self.start_front_list_hold(stage, front_input, input.source());
        }
        true
    }

    /// コントローラーのボタン入力。処理したら true。
    pub(super) fn route_front_gamepad(
        &mut self,
        input: &ResolvedInput,
        bounce_accepted: bool,
    ) -> bool {
        if !self.front.is_active() {
            return false;
        }
        // E4（システムボタン）はモード選択でクイックメニューを開く。
        if (bounce_accepted || !input.pressed()) && self.route_system_button(input) {
            return true;
        }
        if !input.pressed() {
            if self.front.black_hold.is_active() {
                let system = classify_system_input(input.scene());
                self.route_front_black_key(system, false, input.source());
            }
            return true;
        }
        if !bounce_accepted {
            return true;
        }
        if self.ui.egui.as_ref().is_some_and(|egui| egui.is_menu_visible()) {
            // 設定の専用画面は、鍵盤・皿で項目は選べない（マウスとキーボード）。戻るだけ受ける。
            // キー設定の入力待ち中は、押したボタンを割り当てるので戻らない。
            if matches!(self.front.stage(), Some(FrontStage::Settings | FrontStage::NonstopEditor))
                && self.ui.egui.as_ref().is_some_and(|egui| !egui.key_config_listening())
                && quick_menu_input_for(classify_system_input(input.scene()))
                    == Some(QuickMenuInput::Close)
                && let Some(egui) = self.ui.egui.as_mut()
            {
                egui.close_menu();
            }
            return true;
        }
        let system = classify_system_input(input.scene());
        // アナログ皿の合成ボタンは回転量（route_front_axis_ticks）で動かす。
        let analog = input.uses_analog_scroll();
        if self.front.stage().is_some_and(FrontStage::is_list)
            && analog
            && matches!(system, SystemInput::ScratchUp | SystemInput::ScratchDown)
        {
            return true;
        }
        if self.route_front_black_key(system, true, input.source()) {
            return true;
        }
        let front_input = front_input_for(None, system)
            .or((self.front.stage() == Some(FrontStage::Title)).then_some(FrontInput::Confirm));
        if let Some(front_input) = front_input {
            let stage = self.front.stage();
            self.apply_front_input(front_input);
            self.start_front_list_hold(stage, front_input, input.source());
        }
        true
    }
}

/// ゲーム画面の表記（判定ルールの名前）。
fn nonstop_judge_label(judge: bmz_nonstop::JudgeRule) -> &'static str {
    use bmz_nonstop::JudgeRule::*;
    match judge {
        VeryEasy => "VERY EASY",
        Easy => "EASY",
        Normal => "NORMAL",
        Hard => "HARD",
        VeryHard => "VERY HARD",
        Average => "AVERAGE",
        Strictest => "STRICTEST",
    }
}

/// 遊べない理由を、表示言語の文にする。
fn nonstop_problem_text(text: &Localizer, problem: &crate::nonstop_menu::NonstopProblem) -> String {
    use crate::nonstop_menu::NonstopProblem::*;
    let mut args = FluentArgs::new();
    match problem {
        Unreadable(error) => {
            args.set("error", error.as_str());
            text.format("front-nonstop-problem-unreadable", &args)
        }
        Invalid(error) => {
            args.set("error", error.as_str());
            text.format("front-nonstop-problem-invalid", &args)
        }
        MissingSongs(count) => {
            args.set("count", *count as i64);
            text.format("front-nonstop-problem-missing", &args)
        }
        KeyModeMismatch(index) => {
            args.set("song", *index as i64 + 1);
            text.format("front-nonstop-problem-key-mode", &args)
        }
    }
}

/// 一覧の1行（セット）。
fn nonstop_set_item(
    text: &Localizer,
    set: &crate::nonstop_menu::NonstopSetEntry,
) -> crate::front_menu_ui::FrontMenuPanelItem {
    let description = match set.problems.first() {
        Some(problem) => nonstop_problem_text(text, problem),
        None => nonstop_summary_text(text, set),
    };
    crate::front_menu_ui::FrontMenuPanelItem {
        label: set.name.clone(),
        description,
        available: true,
        status: (!set.playable()).then(|| text.text("front-nonstop-set-unplayable")),
    }
}

/// 「5曲・約18分・判定 NORMAL」と、あれば自己ベスト。
fn nonstop_summary_text(text: &Localizer, set: &crate::nonstop_menu::NonstopSetEntry) -> String {
    let mut args = FluentArgs::new();
    args.set("songs", set.songs.len() as i64);
    args.set("minutes", set.duration_ms.map_or(0, |ms| ms.div_ceil(60_000)) as i64);
    args.set("judge", set.judge.map_or("", nonstop_judge_label));
    let mut line = text.format("front-nonstop-set-description", &args);
    if let Some(best) = &set.best {
        let mut args = FluentArgs::new();
        args.set("ex", i64::from(best.ex_score));
        args.set(
            "rate",
            if best.max_ex_score == 0 {
                "—".to_string()
            } else {
                format!("{:.2}", f64::from(best.ex_score) * 100.0 / f64::from(best.max_ex_score))
            },
        );
        line.push_str("  ");
        line.push_str(&text.format("front-nonstop-set-best", &args));
    }
    line
}

/// IR のセットの一覧の1行。
fn ir_set_item(
    text: &Localizer,
    row: &super::front_menu_ir::IrSetRow,
) -> crate::front_menu_ui::FrontMenuPanelItem {
    let summary = &row.summary;
    let mut args = FluentArgs::new();
    args.set("author", summary.author_name.as_str());
    args.set("songs", i64::from(summary.track_count));
    args.set("minutes", (summary.duration_ms.max(0) + 59_999) / 60_000);
    args.set("plays", i64::try_from(summary.plays).unwrap_or(i64::MAX));
    args.set("have", row.have.iter().filter(|h| **h).count() as i64);
    args.set("total", row.have.len() as i64);
    crate::front_menu_ui::FrontMenuPanelItem {
        label: summary.name.clone(),
        description: text.format("front-ir-set-description", &args),
        available: true,
        status: row.imported_as.is_some().then(|| text.text("front-ir-imported")),
    }
}

/// IR のセットの詳細の1行。0行目が取り込んで遊ぶ、1行目が取り込むだけ、その後ろが曲、最後がランキング。
fn ir_detail_item(
    text: &Localizer,
    front: &FrontMenuRuntime,
    row: &super::front_menu_ir::IrSetRow,
    index: usize,
) -> crate::front_menu_ui::FrontMenuPanelItem {
    let busy = front.ir.is_busy();
    match index {
        0 => crate::front_menu_ui::FrontMenuPanelItem {
            label: text.text("front-ir-play"),
            description: text.text("front-ir-play-description"),
            available: !busy && !front.arena_open && row.all_present(),
            status: (!row.all_present()).then(|| text.text("front-ir-play-missing")),
        },
        1 => crate::front_menu_ui::FrontMenuPanelItem {
            label: text.text("front-ir-import"),
            description: text.text("front-ir-import-description"),
            available: !busy && row.imported_as.is_none(),
            status: row.imported_as.is_some().then(|| text.text("front-ir-imported")),
        },
        _ => {
            let songs = row.summary.tracks.len();
            let song = index - IR_DETAIL_ACTIONS;
            if song < songs {
                let track = &row.summary.tracks[song];
                crate::front_menu_ui::FrontMenuPanelItem {
                    label: track.title.clone(),
                    description: track.artist.clone(),
                    available: false,
                    status: (!row.have.get(song).copied().unwrap_or(false))
                        .then(|| text.text("front-nonstop-song-missing")),
                }
            } else {
                ir_ranking_item(text, &front.ir.ranking, song - songs)
            }
        }
    }
}

fn ir_ranking_item(
    text: &Localizer,
    ranking: &RankingState,
    index: usize,
) -> crate::front_menu_ui::FrontMenuPanelItem {
    let plain = |label: String| crate::front_menu_ui::FrontMenuPanelItem {
        label,
        description: String::new(),
        available: false,
        status: None,
    };
    match ranking {
        RankingState::Idle | RankingState::Loading => plain(text.text("front-ir-ranking-loading")),
        RankingState::Failed(error) => plain(text.text(crate::nonstop_ir::error_key(error))),
        RankingState::Loaded(list) if list.is_empty() => plain(text.text("front-ir-ranking-empty")),
        RankingState::Loaded(list) => match list.get(index) {
            Some(entry) => {
                let mut label = FluentArgs::new();
                label.set("rank", index as i64 + 1);
                label.set("name", entry.player_name.as_str());
                let mut detail = FluentArgs::new();
                detail.set("ex", i64::from(entry.ex_score));
                detail.set(
                    "rate",
                    if entry.max_ex_score == 0 {
                        "—".to_string()
                    } else {
                        format!(
                            "{:.2}",
                            f64::from(entry.ex_score) * 100.0 / f64::from(entry.max_ex_score)
                        )
                    },
                );
                crate::front_menu_ui::FrontMenuPanelItem {
                    label: text.format("front-ir-ranking-row", &label),
                    description: text.format("front-ir-ranking-detail", &detail),
                    available: false,
                    status: None,
                }
            }
            None => plain(String::new()),
        },
    }
}

/// 詳細の下に出す一言（取り込み中・取り込めなかった理由・取り込んだ結果）。
fn ir_detail_notice(text: &Localizer, front: &FrontMenuRuntime) -> Option<String> {
    if front.ir.is_busy() {
        return Some(text.text("front-ir-importing"));
    }
    if let Some(error) = &front.ir.error {
        return Some(text.text(crate::nonstop_ir::error_key(error)));
    }
    front.ir.last_import_missing.map(|missing| {
        let mut args = FluentArgs::new();
        args.set("missing", missing as i64);
        text.format("front-ir-import-done", &args)
    })
}

/// セットの詳細の1行。操作の行（`NonstopAction` の並び）の後ろが曲。
fn nonstop_detail_item(
    text: &Localizer,
    front: &FrontMenuRuntime,
    set: &crate::nonstop_menu::NonstopSetEntry,
    row: usize,
) -> crate::front_menu_ui::FrontMenuPanelItem {
    let blocked = set.problems.first().map(|problem| nonstop_problem_text(text, problem));
    let readable = set.plan.is_some();
    let unreadable = || (!readable).then(|| text.text("front-nonstop-edit-unreadable"));
    let Some(action) = NonstopAction::at(row) else {
        let song = set.songs.get(row - NONSTOP_DETAIL_ACTIONS);
        return crate::front_menu_ui::FrontMenuPanelItem {
            label: song.map_or_else(String::new, |song| song.title.clone()),
            description: song.map_or_else(String::new, |song| song.artist.clone()),
            available: false,
            status: song
                .is_some_and(|song| !song.present)
                .then(|| text.text("front-nonstop-song-missing")),
        };
    };
    match action {
        NonstopAction::Play => {
            let mut args = FluentArgs::new();
            args.set("name", set.name.as_str());
            crate::front_menu_ui::FrontMenuPanelItem {
                label: text.format("front-nonstop-play", &args),
                description: nonstop_summary_text(text, set),
                available: front.nonstop_action_available(action),
                status: blocked,
            }
        }
        NonstopAction::Auto => crate::front_menu_ui::FrontMenuPanelItem {
            label: text.text("front-nonstop-auto"),
            description: text.text("front-nonstop-auto-description"),
            available: front.nonstop_action_available(action),
            status: blocked,
        },
        NonstopAction::Edit => crate::front_menu_ui::FrontMenuPanelItem {
            label: text.text("front-nonstop-edit"),
            description: text.text("front-nonstop-edit-description"),
            available: readable,
            status: unreadable(),
        },
        NonstopAction::Duplicate => crate::front_menu_ui::FrontMenuPanelItem {
            label: text.text("front-nonstop-duplicate"),
            description: text.text("front-nonstop-duplicate-description"),
            available: readable,
            status: unreadable(),
        },
        NonstopAction::Delete => {
            let armed = front.delete_armed();
            crate::front_menu_ui::FrontMenuPanelItem {
                label: text.text(if armed {
                    "front-nonstop-delete-confirm"
                } else {
                    "front-nonstop-delete"
                }),
                description: text.text(if armed {
                    "front-nonstop-delete-confirm-description"
                } else {
                    "front-nonstop-delete-description"
                }),
                available: true,
                status: None,
            }
        }
    }
}

/// 詳細の下に出す一言。遊べない理由を全て並べる。遊べるときは、曲数が多い注意。
fn nonstop_detail_notice(
    text: &Localizer,
    set: &crate::nonstop_menu::NonstopSetEntry,
) -> Option<String> {
    if !set.problems.is_empty() {
        let lines: Vec<String> =
            set.problems.iter().map(|problem| nonstop_problem_text(text, problem)).collect();
        return Some(lines.join(" / "));
    }
    set.is_large().then(|| {
        let mut args = FluentArgs::new();
        args.set("count", set.songs.len() as i64);
        text.format("front-nonstop-warning-many", &args)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_past_the_mode_select_say_that_even_keys_go_back() {
        assert_eq!(front_hint_key(FrontStage::ModeSelect), "front-mode-hint");
        for stage in [FrontStage::PluginSelect, FrontStage::NonstopSelect, FrontStage::IrSets] {
            assert_eq!(front_hint_key(stage), "front-list-hint");
        }
    }

    #[test]
    fn a_long_even_key_press_exits_once_and_a_short_one_is_reported_on_release() {
        use bmz_core::lane::Lane;
        let hold = Duration::from_millis(1000);
        let t0 = Instant::now();

        // 短押し: 離したときに「戻る」。
        let mut black = BlackKeyHold::default();
        black.press(Lane::Key2, t0);
        assert!(!black.poll_due(t0 + Duration::from_millis(400), hold));
        assert_eq!(black.release(Lane::Key2), BlackKeyRelease::ShortPress);
        assert!(!black.is_active());

        // 長押し: 押し切ったら一度だけ終了。離しても「戻る」は出さない。
        let mut black = BlackKeyHold::default();
        black.press(Lane::Key4, t0);
        assert!(black.poll_due(t0 + hold, hold));
        assert!(!black.poll_due(t0 + hold * 2, hold));
        assert_eq!(black.release(Lane::Key4), BlackKeyRelease::Ignore);
    }

    #[test]
    fn even_key_hold_shows_progress_and_ignores_other_keys() {
        use bmz_core::lane::Lane;
        let hold = Duration::from_millis(1000);
        let t0 = Instant::now();
        let mut black = BlackKeyHold::default();
        assert_eq!(black.progress(t0, hold), None);
        black.press(Lane::Key6, t0);
        // 最初の鍵だけを数える。
        black.press(Lane::Key2, t0 + Duration::from_millis(100));
        assert_eq!(black.release(Lane::Key2), BlackKeyRelease::Ignore);
        let half = black.progress(t0 + Duration::from_millis(500), hold).unwrap();
        assert!((half - 0.5).abs() < 0.01);
        assert_eq!(black.progress(t0 + Duration::from_millis(5000), hold), Some(1.0));
        assert!(black.poll_due(t0 + hold, hold));
        assert_eq!(black.progress(t0 + hold, hold), None);
        assert!(BlackKeyHold::is_black(Lane::Key4));
        assert!(!BlackKeyHold::is_black(Lane::Key1));
    }

    fn mode_select() -> FrontMenuRuntime {
        let mut front = FrontMenuRuntime::starting_at_title(true);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::StageChanged);
        front
    }

    #[test]
    fn starts_at_title_only_when_requested() {
        assert_eq!(FrontMenuRuntime::starting_at_title(true).stage(), Some(FrontStage::Title));
        assert_eq!(FrontMenuRuntime::starting_at_title(false).stage(), None);
        assert!(!FrontMenuRuntime::starting_at_title(false).is_active());
    }

    #[test]
    fn any_input_advances_title_to_mode_select_on_normal_play() {
        for input in [FrontInput::Up, FrontInput::Down, FrontInput::Confirm, FrontInput::Back] {
            let mut front = FrontMenuRuntime::starting_at_title(true);
            assert_eq!(front.handle(input), FrontCommand::StageChanged);
            assert_eq!(front.stage(), Some(FrontStage::ModeSelect));
            assert_eq!(front.cursor(), 0);
        }
    }

    #[test]
    fn confirm_runs_normal_play_first() {
        let mut front = mode_select();
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::Run(FrontMode::Normal));
    }

    fn available_modes(front: &FrontMenuRuntime) -> Vec<FrontMode> {
        FrontMode::ALL.iter().copied().filter(|mode| front.is_available(*mode)).collect()
    }

    #[test]
    fn cursor_visits_only_available_modes_and_wraps() {
        let mut front = mode_select();
        let modes = available_modes(&front);
        assert!(!modes.contains(&FrontMode::Plugin), "no plugins installed");
        for expected in modes.iter().skip(1) {
            assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
            assert_eq!(FrontMode::ALL[front.cursor()], *expected);
        }
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(FrontMode::ALL[front.cursor()], FrontMode::Normal);
        assert_eq!(front.handle(FrontInput::Up), FrontCommand::Moved);
        assert_eq!(FrontMode::ALL[front.cursor()], FrontMode::Exit);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::Run(FrontMode::Exit));
    }

    #[test]
    fn arena_is_chosen_only_in_builds_that_have_it() {
        assert_eq!(FrontMode::Arena.available(), cfg!(feature = "arena"));
        let arena = FrontMode::ALL.iter().position(|mode| *mode == FrontMode::Arena).unwrap();
        let mut front = mode_select();
        front.hover(arena);
        let command = front.click(arena);
        if cfg!(feature = "arena") {
            assert_eq!(command, FrontCommand::Run(FrontMode::Arena));
            assert_eq!(front.cursor(), arena);
        } else {
            // feature なし: 「このビルドには入っていません」で、クリックも決定も効かない。
            assert_eq!(command, FrontCommand::None);
            assert_eq!(front.cursor(), 0);
            assert_eq!(FrontMode::Arena.unavailable_key(), "front-mode-arena-not-in-build");
        }
    }

    #[test]
    fn settings_is_its_own_stage_and_back_returns_to_the_settings_row() {
        let mut front = mode_select();
        let settings = FrontMode::ALL.iter().position(|mode| *mode == FrontMode::Settings).unwrap();
        front.show_settings();
        assert_eq!(front.stage(), Some(FrontStage::Settings));
        assert!(front.is_active());
        // 一覧ではないので、カーソル移動・決定・クリックは何も起こさない。
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::None);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::None);
        assert_eq!(front.click(0), FrontCommand::None);
        assert_eq!(front.handle(FrontInput::Back), FrontCommand::StageChanged);
        assert_eq!(front.stage(), Some(FrontStage::ModeSelect));
        assert_eq!(front.cursor(), settings);
    }

    fn nonstop_set(
        id: &str,
        playable: bool,
        readable: bool,
    ) -> crate::nonstop_menu::NonstopSetEntry {
        crate::nonstop_menu::NonstopSetEntry {
            id: id.to_string(),
            name: id.to_string(),
            plan: readable.then(|| {
                std::sync::Arc::new(bmz_nonstop::MixPlan::new(id, bmz_core::lane::KeyMode::K7))
            }),
            songs: Vec::new(),
            duration_ms: None,
            problems: if playable {
                Vec::new()
            } else {
                vec![crate::nonstop_menu::NonstopProblem::MissingSongs(1)]
            },
            best: None,
            judge: None,
        }
    }

    fn nonstop_list(sets: Vec<crate::nonstop_menu::NonstopSetEntry>) -> FrontMenuRuntime {
        let mut front = mode_select();
        front.set_nonstop_sets(sets, false);
        front.show_nonstop_select(None);
        front
    }

    #[test]
    fn the_nonstop_list_starts_with_ir_create_and_auto_create_rows() {
        let mut front = nonstop_list(vec![nonstop_set("a", true, true)]);
        assert_eq!(front.item_count(), NONSTOP_TOP_ROWS + 1);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::OpenIrSets);
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::CreateNonstopSet);
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::AutoCreateNonstopSet);
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::OpenNonstopSet(0));
        // クリックも同じ（窓の先頭からの行）。
        assert_eq!(front.click(1), FrontCommand::CreateNonstopSet);
        assert_eq!(front.click(2), FrontCommand::AutoCreateNonstopSet);
        assert_eq!(front.click(3), FrontCommand::OpenNonstopSet(0));
        assert_eq!(front.click(4), FrontCommand::None);
        // セットが1つも無くても、作る行へ入れる。
        let mut empty = nonstop_list(Vec::new());
        assert_eq!(empty.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(empty.handle(FrontInput::Confirm), FrontCommand::CreateNonstopSet);
        // 戻ってきたときは、開いていたセットにカーソルが乗る。
        let mut front = mode_select();
        front.set_nonstop_sets(
            vec![nonstop_set("a", true, true), nonstop_set("b", true, true)],
            false,
        );
        front.show_nonstop_select(Some("b"));
        assert_eq!(front.cursor(), NONSTOP_TOP_ROWS + 1);
    }

    #[test]
    fn the_detail_offers_play_edit_duplicate_and_delete_by_what_the_set_allows() {
        let mut front = nonstop_list(vec![
            nonstop_set("ok", true, true),
            nonstop_set("missing", false, true),
            nonstop_set("broken", false, false),
        ]);
        let set = |index| FrontCommand::ManageNonstop { set: index, action: NonstopAction::Edit };
        // 遊べるセット: 先頭がプレイ。
        front.show_nonstop_detail(0);
        assert_eq!(front.cursor(), 0);
        assert_eq!(
            front.handle(FrontInput::Confirm),
            FrontCommand::RunNonstop { set: 0, auto: false }
        );
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(
            front.handle(FrontInput::Confirm),
            FrontCommand::RunNonstop { set: 0, auto: true }
        );
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(front.handle(FrontInput::Confirm), set(0));
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(
            front.handle(FrontInput::Confirm),
            FrontCommand::ManageNonstop { set: 0, action: NonstopAction::Duplicate }
        );
        // 曲が足りないセット: 遊べないが、編集・複製・削除はできる。カーソルは編集から。
        front.show_nonstop_detail(1);
        assert_eq!(front.cursor(), 2);
        assert_eq!(front.handle(FrontInput::Confirm), set(1));
        assert!(!front.selectable(0) && !front.selectable(1) && front.selectable(3));
        // 読めないセット: 削除だけ。
        front.show_nonstop_detail(2);
        assert_eq!(front.cursor(), 4);
        assert!(!front.selectable(2) && !front.selectable(3) && front.selectable(4));
        assert_eq!(front.click(2), FrontCommand::None);
    }

    #[test]
    fn delete_needs_a_second_confirm_and_moving_or_going_back_cancels_it() {
        let mut front = nonstop_list(vec![nonstop_set("a", true, true)]);
        let delete = FrontCommand::ManageNonstop { set: 0, action: NonstopAction::Delete };
        front.show_nonstop_detail(0);
        while front.cursor() != 4 {
            front.handle(FrontInput::Down);
        }
        // 1回目は確認待ちになるだけ。
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::Moved);
        assert!(front.delete_armed());
        // 戻るは取り消すだけで、詳細に留まる。
        assert_eq!(front.handle(FrontInput::Back), FrontCommand::Moved);
        assert!(!front.delete_armed());
        assert_eq!(front.stage(), Some(FrontStage::NonstopDetail));
        // 動かしても取り消される。
        front.handle(FrontInput::Confirm);
        assert!(front.delete_armed());
        front.handle(FrontInput::Up);
        assert!(!front.delete_armed());
        front.handle(FrontInput::Down);
        // 2回目の決定で削除する。
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::Moved);
        assert_eq!(front.handle(FrontInput::Confirm), delete);
        assert!(!front.delete_armed());
        // 取り消したあとの「戻る」は一覧へ戻る。
        assert_eq!(front.handle(FrontInput::Back), FrontCommand::StageChanged);
        assert_eq!(front.stage(), Some(FrontStage::NonstopSelect));
    }

    #[test]
    fn the_nonstop_editor_is_its_own_stage_that_ignores_list_input() {
        let mut front = nonstop_list(vec![nonstop_set("a", true, true)]);
        front.show_nonstop_editor();
        assert_eq!(front.stage(), Some(FrontStage::NonstopEditor));
        assert!(front.is_active());
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::None);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::None);
        assert_eq!(front.handle(FrontInput::Back), FrontCommand::None);
        assert_eq!(front.click(0), FrontCommand::None);
        assert!(!front.move_cursor(1));
        // 閉じたら、編集したセットにカーソルを置いて一覧へ戻る。
        front.show_nonstop_select(Some("a"));
        assert_eq!(front.stage(), Some(FrontStage::NonstopSelect));
        assert_eq!(front.cursor(), NONSTOP_TOP_ROWS);
    }

    #[test]
    fn course_and_settings_can_be_clicked() {
        let mut front = mode_select();
        let course = FrontMode::ALL.iter().position(|mode| *mode == FrontMode::Course).unwrap();
        assert_eq!(front.click(course), FrontCommand::Run(FrontMode::Course));
        assert_eq!(front.cursor(), course);
        front.hover(0);
        let settings = FrontMode::ALL.iter().position(|mode| *mode == FrontMode::Settings).unwrap();
        assert_eq!(front.click(settings), FrontCommand::Run(FrontMode::Settings));
        assert_eq!(front.cursor(), settings);
    }

    #[test]
    fn a_refusal_notice_stays_until_the_cursor_or_screen_changes() {
        let mut front = mode_select();
        front.set_notice("arena-status-no-credentials");
        assert_eq!(front.notice(), Some("arena-status-no-credentials"));
        // 選曲へは入らず、モード選択に留まる。
        assert_eq!(front.stage(), Some(FrontStage::ModeSelect));
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(front.notice(), None);
        front.set_notice("arena-status-no-credentials");
        front.show_mode_select();
        assert_eq!(front.notice(), None);
        front.set_notice("arena-status-no-credentials");
        front.leave();
        assert_eq!(front.notice(), None);
    }

    #[test]
    fn back_returns_to_title_only_when_started_at_title() {
        let mut front = mode_select();
        assert_eq!(front.handle(FrontInput::Back), FrontCommand::StageChanged);
        assert_eq!(front.stage(), Some(FrontStage::Title));

        let mut skipped = FrontMenuRuntime::starting_at_title(false);
        skipped.show_mode_select();
        assert_eq!(skipped.handle(FrontInput::Back), FrontCommand::None);
        assert_eq!(skipped.stage(), Some(FrontStage::ModeSelect));
    }

    #[test]
    fn leaving_mode_select_ends_the_front_screens() {
        let mut front = mode_select();
        front.leave();
        assert!(!front.is_active());
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::None);
        front.show_mode_select();
        assert_eq!(front.stage(), Some(FrontStage::ModeSelect));
        assert_eq!(front.cursor(), 0);
    }

    #[test]
    fn input_mapping_matches_the_quick_menu_rules() {
        use bmz_core::lane::Lane;
        assert_eq!(front_input_for(None, SystemInput::ScratchUp), Some(FrontInput::Up));
        assert_eq!(front_input_for(None, SystemInput::ScratchDown), Some(FrontInput::Down));
        assert_eq!(front_input_for(None, SystemInput::Key(Lane::Key1)), Some(FrontInput::Confirm));
        assert_eq!(front_input_for(None, SystemInput::Key(Lane::Key3)), Some(FrontInput::Confirm));
        assert_eq!(front_input_for(None, SystemInput::Key(Lane::Key2)), Some(FrontInput::Back));
        assert_eq!(front_input_for(None, SystemInput::E2), Some(FrontInput::Back));
        assert_eq!(front_input_for(None, SystemInput::E4), Some(FrontInput::Back));
        assert_eq!(front_input_for(None, SystemInput::E1), None);
        assert_eq!(
            front_input_for(Some(StandardKey::ArrowUp), SystemInput::Other),
            Some(FrontInput::Up)
        );
        assert_eq!(
            front_input_for(Some(StandardKey::Enter), SystemInput::Other),
            Some(FrontInput::Confirm)
        );
        assert_eq!(
            front_input_for(Some(StandardKey::Escape), SystemInput::Other),
            Some(FrontInput::Back)
        );
    }

    fn mode_select_with_plugins(ids: &[&str]) -> FrontMenuRuntime {
        let mut front = mode_select();
        front.set_plugin_ids(ids.iter().map(|id| id.to_string()).collect());
        front
    }

    fn plugin_index() -> usize {
        FrontMode::ALL.iter().position(|mode| *mode == FrontMode::Plugin).unwrap()
    }

    #[test]
    fn mode_order_puts_plugin_and_nonstop_between_arena_and_settings() {
        assert_eq!(
            FrontMode::ALL,
            [
                FrontMode::Normal,
                FrontMode::Course,
                FrontMode::Arena,
                FrontMode::Plugin,
                FrontMode::Nonstop,
                FrontMode::Settings,
                FrontMode::Ir,
                FrontMode::Exit
            ]
        );
    }

    #[test]
    fn the_ir_item_shows_the_login_state() {
        let text = Localizer::new(crate::i18n::AppLocale::En);
        let (label, _) = front_mode_texts(&text, FrontMode::Ir, None);
        assert_eq!(label, "IR (not connected)");
        let (label, description) = front_mode_texts(&text, FrontMode::Ir, Some("Player"));
        assert_eq!(label, "IR (connected)");
        assert!(description.contains("Player"), "{description}");
    }

    #[test]
    fn the_ir_folder_is_pushed_on_the_current_list_and_backs_out_through_settings() {
        use crate::config::settings_catalog::SettingsTab;
        use crate::screens::settings_model::{
            CONFIG_IR_PATH, CONFIG_ROOT_PATH, load_settings_items, tab_path,
        };

        let mut folders = vec!["/songs".to_string()];
        let mut indices = vec![4];
        push_ir_settings_path(&mut folders, &mut indices, 7);
        let ir =
            [CONFIG_ROOT_PATH.to_string(), tab_path(SettingsTab::Ir), CONFIG_IR_PATH.to_string()];
        assert_eq!(folders[1..], ir);
        assert_eq!(indices, [4, 7, 7, 1]);
        // 戻り先の行は、親の一覧の中の次のフォルダを指す。
        for level in 1..3 {
            let items = load_settings_items(&ir[level - 1]);
            assert!(matches!(
                &items[indices[level + 1]],
                crate::screens::select_model::SelectItem::Folder { path, .. } if *path == ir[level]
            ));
        }
        // 設定フォルダの中から選び直しても、積み重ならない。
        push_ir_settings_path(&mut folders, &mut indices, 3);
        assert_eq!(folders.len(), 4);
        assert_eq!(indices, [4, 7, 7, 1]);
    }

    #[test]
    fn plugin_cannot_be_chosen_without_plugins() {
        let mut front = mode_select();
        assert!(!front.is_available(FrontMode::Plugin));
        assert_eq!(FrontMode::Plugin.unavailable_key(), "front-mode-plugin-none");
        front.hover(plugin_index());
        assert_eq!(front.cursor(), 0, "hover skips an unavailable item");
        assert_eq!(front.click(plugin_index()), FrontCommand::None);
        // カーソルを回しても止まらない。
        for _ in 0..FrontMode::ALL.len() {
            front.handle(FrontInput::Down);
            assert_ne!(FrontMode::ALL[front.cursor()], FrontMode::Plugin);
        }
    }

    #[test]
    fn plugin_is_chosen_when_plugins_exist() {
        let mut front = mode_select_with_plugins(&["a"]);
        assert!(front.is_available(FrontMode::Plugin));
        assert_eq!(front.click(plugin_index()), FrontCommand::Run(FrontMode::Plugin));
        assert_eq!(front.cursor(), plugin_index());
    }

    #[test]
    fn plugin_select_starts_at_the_last_chosen_plugin() {
        let mut front = mode_select_with_plugins(&["a", "b", "c"]);
        front.show_plugin_select(Some("b"));
        assert_eq!(front.stage(), Some(FrontStage::PluginSelect));
        assert_eq!(front.cursor(), 1);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::RunPlugin(1));
        // 知らない id・未選択は先頭。
        front.show_plugin_select(Some("gone"));
        assert_eq!(front.cursor(), 0);
        front.show_plugin_select(None);
        assert_eq!(front.cursor(), 0);
    }

    #[test]
    fn plugin_select_moves_wraps_and_goes_back_to_mode_select() {
        let mut front = mode_select_with_plugins(&["a", "b"]);
        front.show_plugin_select(None);
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(front.cursor(), 1);
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(front.cursor(), 0, "wraps");
        assert_eq!(front.handle(FrontInput::Up), FrontCommand::Moved);
        assert_eq!(front.cursor(), 1);
        assert_eq!(front.click(0), FrontCommand::RunPlugin(0));
        assert_eq!(front.click(5), FrontCommand::None);
        // 戻ると、モード選択の「プラグイン」に戻る。
        assert_eq!(front.handle(FrontInput::Back), FrontCommand::StageChanged);
        assert_eq!(front.stage(), Some(FrontStage::ModeSelect));
        assert_eq!(front.cursor(), plugin_index());
    }

    #[test]
    fn plugin_select_goes_back_one_step_at_a_time() {
        let mut front = mode_select_with_plugins(&["a", "b"]);
        front.show_plugin_select(None);
        front.handle(FrontInput::Back);
        // もう一度戻ると、タイトルから始めたときはタイトルへ。
        assert_eq!(front.handle(FrontInput::Back), FrontCommand::StageChanged);
        assert_eq!(front.stage(), Some(FrontStage::Title));
    }

    #[test]
    fn skin_clicks_do_what_the_same_input_does() {
        use bmz_render::skin::{
            SKIN_EVENT_BMZ_FRONT_BACK, SKIN_EVENT_BMZ_FRONT_CONFIRM, SKIN_EVENT_BMZ_FRONT_ITEM_BASE,
        };
        let course = FrontMode::ALL.iter().position(|mode| *mode == FrontMode::Course).unwrap();
        let mut front = mode_select();
        assert_eq!(
            front.skin_event(Some(SKIN_EVENT_BMZ_FRONT_ITEM_BASE + course as i32)),
            FrontCommand::Run(FrontMode::Course)
        );
        assert_eq!(front.cursor(), course);
        assert_eq!(
            front.skin_event(Some(SKIN_EVENT_BMZ_FRONT_CONFIRM)),
            FrontCommand::Run(FrontMode::Course)
        );
        // 項目の数を超える番号は何もしない。
        let past_last = SKIN_EVENT_BMZ_FRONT_ITEM_BASE + FrontMode::ALL.len() as i32;
        assert_eq!(front.skin_event(Some(past_last)), FrontCommand::None);
        assert_eq!(front.skin_event(None), FrontCommand::None);
        assert_eq!(front.skin_event(Some(1)), FrontCommand::None);
        assert_eq!(front.skin_event(Some(SKIN_EVENT_BMZ_FRONT_BACK)), FrontCommand::StageChanged);
        assert_eq!(front.stage(), Some(FrontStage::Title));
        // タイトルでは、部品の外でも、どのイベントでも進む。
        assert_eq!(front.skin_event(None), FrontCommand::StageChanged);
        assert_eq!(front.stage(), Some(FrontStage::ModeSelect));
        front.handle(FrontInput::Back);
        assert_eq!(
            front.skin_event(Some(SKIN_EVENT_BMZ_FRONT_ITEM_BASE)),
            FrontCommand::StageChanged
        );
    }

    #[test]
    fn skin_click_on_an_unavailable_item_does_nothing() {
        use bmz_render::skin::SKIN_EVENT_BMZ_FRONT_ITEM_BASE;
        let mut front = mode_select();
        let plugin = FrontMode::ALL.iter().position(|mode| *mode == FrontMode::Plugin).unwrap();
        assert!(!front.is_available(FrontMode::Plugin), "no plugins installed");
        assert_eq!(
            front.skin_event(Some(SKIN_EVENT_BMZ_FRONT_ITEM_BASE + plugin as i32)),
            FrontCommand::None
        );
        assert_eq!(front.cursor(), 0);
    }

    #[test]
    fn skin_timers_start_on_entry_cursor_move_and_decision() {
        let mut front = FrontMenuRuntime::starting_at_title(true);
        let later = Instant::now() + Duration::from_millis(500);
        let (enter, moved, decided) = front.timer_values(later);
        assert!((500..1500).contains(&enter));
        assert_eq!((moved, decided), (None, None));
        front.handle(FrontInput::Confirm);
        let (enter, moved, decided) = front.timer_values(Instant::now());
        assert!(enter < 100);
        assert_eq!((moved, decided), (None, None));
        front.handle(FrontInput::Down);
        front.mark_decided();
        let (_, moved, decided) = front.timer_values(Instant::now());
        assert!(moved.is_some() && decided.is_some());
        front.handle(FrontInput::Down);
        assert_eq!(front.timer_values(Instant::now()).2, None);
        front.mark_decided();
        front.show_mode_select();
        let (_, moved, decided) = front.timer_values(Instant::now());
        assert_eq!((moved, decided), (None, None));
    }

    fn nonstop_entry(
        id: &str,
        songs: usize,
        problems: Vec<crate::nonstop_menu::NonstopProblem>,
    ) -> crate::nonstop_menu::NonstopSetEntry {
        crate::nonstop_menu::NonstopSetEntry {
            id: id.to_string(),
            name: format!("set {id}"),
            plan: Some(std::sync::Arc::new(bmz_nonstop::MixPlan::new(
                id,
                bmz_core::lane::KeyMode::K7,
            ))),
            songs: vec![
                crate::nonstop_menu::NonstopSongRow {
                    title: "song".into(),
                    artist: "artist".into(),
                    present: true,
                };
                songs
            ],
            duration_ms: Some(120_000),
            problems,
            best: None,
            judge: Some(bmz_nonstop::JudgeRule::Normal),
        }
    }

    fn nonstop_index() -> usize {
        FrontMode::ALL.iter().position(|mode| *mode == FrontMode::Nonstop).unwrap()
    }

    fn mode_select_with_sets(
        sets: Vec<crate::nonstop_menu::NonstopSetEntry>,
        arena_open: bool,
    ) -> FrontMenuRuntime {
        let mut front = mode_select();
        front.set_nonstop_sets(sets, arena_open);
        front
    }

    #[test]
    fn nonstop_can_be_chosen_without_sets_for_the_ir_row_but_not_while_arena_is_open() {
        // 保存済みのセットが無くても、先頭の「IR のセット」に入れる
        let mut front = mode_select();
        assert!(front.is_available(FrontMode::Nonstop));
        assert_eq!(front.click(nonstop_index()), FrontCommand::Run(FrontMode::Nonstop));
        front.show_nonstop_select(None);
        assert_eq!(front.item_count(), NONSTOP_TOP_ROWS);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::OpenIrSets);

        let front = mode_select_with_sets(vec![nonstop_entry("a", 2, vec![])], true);
        assert!(!front.is_available(FrontMode::Nonstop));
        assert_eq!(front.unavailable_key(FrontMode::Nonstop), "front-mode-nonstop-arena");

        let mut front = mode_select_with_sets(vec![nonstop_entry("a", 2, vec![])], false);
        assert!(front.is_available(FrontMode::Nonstop));
        assert_eq!(front.click(nonstop_index()), FrontCommand::Run(FrontMode::Nonstop));
    }

    #[test]
    fn a_playable_set_is_opened_then_played_or_autoplayed_with_the_controller_only() {
        let mut front = mode_select_with_sets(
            vec![nonstop_entry("a", 3, vec![]), nonstop_entry("b", 2, vec![])],
            false,
        );
        front.show_nonstop_select(None);
        // 先頭は「IR のセット」「新しく作る」「おまかせで作る」。保存済みのセットはその次から
        assert_eq!(front.cursor(), 0);
        for _ in 0..NONSTOP_TOP_ROWS + 1 {
            assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        }
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::OpenNonstopSet(1));
        front.show_nonstop_detail(1);
        // 先頭の行（プレイ）にカーソルがある。皿で オートの行へ動かして決定する
        assert_eq!(front.cursor(), 0);
        assert_eq!(
            front.handle(FrontInput::Confirm),
            FrontCommand::RunNonstop { set: 1, auto: false }
        );
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(front.cursor(), 1);
        assert_eq!(
            front.handle(FrontInput::Confirm),
            FrontCommand::RunNonstop { set: 1, auto: true }
        );
        // 曲の行は見るだけ。操作の5行（編集・複製・削除を含む）だけ選べるので、
        // 最後の行から下へ動かすと先頭へ戻る
        for expected in 2..NONSTOP_DETAIL_ACTIONS {
            assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
            assert_eq!(front.cursor(), expected);
        }
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(front.cursor(), 0);
        // 戻ると一覧の同じセットへ、さらに戻るとモード選択のノンストップへ
        assert_eq!(front.handle(FrontInput::Back), FrontCommand::StageChanged);
        assert_eq!(front.stage(), Some(FrontStage::NonstopSelect));
        assert_eq!(front.cursor(), NONSTOP_TOP_ROWS + 1);
        assert_eq!(front.handle(FrontInput::Back), FrontCommand::StageChanged);
        assert_eq!(front.stage(), Some(FrontStage::ModeSelect));
        assert_eq!(front.cursor(), nonstop_index());
    }

    #[test]
    fn an_unplayable_set_can_be_read_but_not_started() {
        use crate::nonstop_menu::NonstopProblem;
        let mut front = mode_select_with_sets(
            vec![nonstop_entry("x", 3, vec![NonstopProblem::MissingSongs(1)])],
            false,
        );
        front.show_nonstop_select(None);
        for _ in 0..NONSTOP_TOP_ROWS {
            assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        }
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::OpenNonstopSet(0));
        front.show_nonstop_detail(0);
        // プレイ・オートは始められない。読めるセットなので、編集・複製・削除は選べる
        assert_eq!(front.cursor(), 2);
        assert_eq!(front.click(0), FrontCommand::None);
        assert_eq!(front.click(1), FrontCommand::None);
        assert_eq!(
            front.click(2),
            FrontCommand::ManageNonstop { set: 0, action: NonstopAction::Edit }
        );
        // 理由を読んだら戻れる
        assert_eq!(front.handle(FrontInput::Back), FrontCommand::StageChanged);
    }

    #[test]
    fn a_long_list_scrolls_its_window_with_the_cursor() {
        let sets: Vec<_> = (0..20).map(|n| nonstop_entry(&format!("s{n:02}"), 1, vec![])).collect();
        let mut front = mode_select_with_sets(sets, false);
        front.show_nonstop_select(None);
        assert_eq!(front.window(), 0..LIST_WINDOW);
        for _ in 0..LIST_WINDOW + 2 {
            front.handle(FrontInput::Down);
        }
        let window = front.window();
        assert_eq!(window.len(), LIST_WINDOW);
        assert!(window.contains(&front.cursor()));
        // 窓の中の番号でクリックしても、一覧の番号のセットを開く（先頭の3行は「IR のセット」など）
        let first = window.start;
        assert_eq!(front.click(4), FrontCommand::OpenNonstopSet(first + 4 - NONSTOP_TOP_ROWS));
        // 末尾へ回り込んでも窓は一覧の中に収まる
        front.show_nonstop_select(Some("s19"));
        let window = front.window();
        assert_eq!(window.end, 20 + NONSTOP_TOP_ROWS);
        assert!(window.contains(&(19 + NONSTOP_TOP_ROWS)));
        assert_eq!(front.cursor(), 19 + NONSTOP_TOP_ROWS);
    }

    #[test]
    fn the_detail_lists_every_song_in_a_scrolling_window() {
        let mut front = mode_select_with_sets(vec![nonstop_entry("a", 30, vec![])], false);
        front.show_nonstop_detail(0);
        assert_eq!(front.window(), 0..LIST_WINDOW);
        assert_eq!(front.item_count(), NONSTOP_DETAIL_ACTIONS + 30);
        // 曲の行を指しても何も起きない（見るだけ）
        assert_eq!(front.click(NONSTOP_DETAIL_ACTIONS), FrontCommand::None);
    }

    fn ir_row(id: &str, have: Vec<bool>, imported: bool) -> crate::app::front_menu_ir::IrSetRow {
        let tracks: Vec<_> = have
            .iter()
            .map(|_| serde_json::json!({"sha256": "aa", "title": "t", "artist": "a"}))
            .collect();
        let summary = serde_json::from_value(serde_json::json!({
            "id": id, "revision": 1, "name": format!("ir {id}"), "tracks": tracks
        }))
        .unwrap();
        crate::app::front_menu_ir::IrSetRow {
            summary,
            have,
            imported_as: imported.then(|| format!("ir-{id}-r1")),
        }
    }

    fn with_ir_rows(rows: Vec<crate::app::front_menu_ir::IrSetRow>) -> FrontMenuRuntime {
        let mut front = mode_select_with_sets(vec![], false);
        front.ir.list = crate::app::front_menu_ir::IrList::Loaded { rows, at: Instant::now() };
        front
    }

    #[test]
    fn the_ir_row_opens_the_ir_sets_and_back_returns_to_it() {
        let mut front =
            with_ir_rows(vec![ir_row("a", vec![true], false), ir_row("b", vec![true], false)]);
        front.show_nonstop_select(None);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::OpenIrSets);
        front.show_ir_sets();
        assert_eq!(front.item_count(), 2);
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::OpenIrSet(1));
        front.show_ir_detail(1);
        assert_eq!(front.stage(), Some(FrontStage::IrDetail));
        // 戻ると、開いていたセットの行へ
        assert_eq!(front.handle(FrontInput::Back), FrontCommand::StageChanged);
        assert_eq!(front.stage(), Some(FrontStage::IrSets));
        assert_eq!(front.cursor(), 1);
        assert_eq!(front.handle(FrontInput::Back), FrontCommand::StageChanged);
        assert_eq!(front.stage(), Some(FrontStage::NonstopSelect));
        assert_eq!(front.cursor(), 0);
    }

    #[test]
    fn an_ir_set_with_missing_songs_can_be_imported_but_not_played() {
        let mut front = with_ir_rows(vec![ir_row("a", vec![true, false], false)]);
        front.show_ir_detail(0);
        // 遊ぶ行は選べず、取り込む行にカーソルが置かれる
        assert!(!front.selectable(0));
        assert!(front.selectable(1));
        assert_eq!(front.cursor(), 1);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::RunIr { play: false });
        assert_eq!(front.click(0), FrontCommand::None);
        // 曲の行は見るだけ
        assert_eq!(front.click(IR_DETAIL_ACTIONS), FrontCommand::None);
    }

    #[test]
    fn an_ir_set_with_every_song_plays_and_an_imported_one_cannot_be_imported_again() {
        let mut front = with_ir_rows(vec![ir_row("a", vec![true, true], false)]);
        front.show_ir_detail(0);
        assert_eq!(front.cursor(), 0);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::RunIr { play: true });
        assert_eq!(front.click(1), FrontCommand::RunIr { play: false });

        let mut front = with_ir_rows(vec![ir_row("a", vec![true], true)]);
        front.show_ir_detail(0);
        assert!(front.selectable(0));
        assert!(!front.selectable(1), "this version is already imported");
        assert_eq!(front.click(1), FrontCommand::None);
    }

    #[test]
    fn ir_actions_are_locked_while_arena_is_open() {
        let mut front = with_ir_rows(vec![ir_row("a", vec![true], false)]);
        front.show_ir_detail(0);
        front.set_nonstop_sets(vec![], true);
        assert!(!front.selectable(0));
        assert!(!front.selectable(1));
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::None);
        assert_eq!(front.handle(FrontInput::Back), FrontCommand::StageChanged);
    }

    #[test]
    fn the_ir_detail_counts_songs_and_ranking_rows_in_its_window() {
        let mut front = with_ir_rows(vec![ir_row("a", vec![true; 3], false)]);
        front.show_ir_detail(0);
        // 取得中のランキングも1行の説明として数える
        assert_eq!(front.item_count(), IR_DETAIL_ACTIONS + 3 + 1);
        front.ir.ranking = RankingState::Loaded(vec![]);
        assert_eq!(front.item_count(), IR_DETAIL_ACTIONS + 3 + 1);
        front.ir.ranking = RankingState::Loaded(
            (0..30)
                .map(|n| crate::ir::nonstop_mix::RankingEntry {
                    player_name: format!("p{n}"),
                    ex_score: 1,
                    max_ex_score: 2,
                    clear: 5,
                    bad_poor: 0,
                    played_at: 0,
                })
                .collect(),
        );
        assert_eq!(front.item_count(), IR_DETAIL_ACTIONS + 3 + RANKING_ROWS);
    }
}
