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
//! - マウス: クリックで決定。
//!
//! 直接起動（譜面・コースの CLI 起動、Viewer、`--smoke-*` など）や、設定で
//! `skip_title` を有効にした場合は、起動時にこの画面を通らない（`AppOptions::starts_at_title`）。

use super::quick_menu::{
    AnalogStepper, QuickMenu, QuickMenuContext, QuickMenuInput, quick_menu_input_for,
};
use super::system_button::{SystemButtonScreen, SystemInput, classify_system_input};
use super::*;

/// いま出している画面。選曲以降へ進んだら `None`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FrontStage {
    Title,
    ModeSelect,
    /// 「プラグイン」モードで、使う判定プラグインを選ぶ（2つ以上あるとき）。
    PluginSelect,
}

/// モード選択に並べる項目。ノンストップミックスは別 Issue で扱うため枠を作らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FrontMode {
    Normal,
    Course,
    Arena,
    /// 判定プラグインで遊ぶ。判定プラグインはここだけで使う（Issue #143）。
    Plugin,
    Settings,
    Exit,
}

impl FrontMode {
    pub(super) const ALL: [Self; 6] =
        [Self::Normal, Self::Course, Self::Arena, Self::Plugin, Self::Settings, Self::Exit];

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
            _ => "front-mode-unavailable",
        }
    }

    pub(super) const fn label_key(self) -> &'static str {
        match self {
            Self::Normal => "front-mode-normal",
            Self::Course => "front-mode-course",
            Self::Arena => "front-mode-arena",
            Self::Plugin => "front-mode-plugin",
            Self::Settings => "front-mode-settings",
            Self::Exit => "front-mode-exit",
        }
    }

    pub(super) const fn description_key(self) -> &'static str {
        match self {
            Self::Normal => "front-mode-normal-description",
            Self::Course => "front-mode-course-description",
            Self::Arena => "front-mode-arena-description",
            Self::Plugin => "front-mode-plugin-description",
            Self::Settings => "front-mode-settings-description",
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
}

/// タイトル・モード選択の状態。
#[derive(Debug, Default)]
pub(super) struct FrontMenuRuntime {
    stage: Option<FrontStage>,
    cursor: usize,
    /// タイトルから始めた。モード選択から Escape でタイトルへ戻れる。
    has_title: bool,
    /// 直前の操作で入れなかった理由の翻訳キー。カーソルを動かすか画面が変わると消える。
    notice: Option<&'static str>,
    analog: AnalogStepper,
    /// `data/judges/` にある判定プラグインの id（id 順）。モード選択へ入るたびに読み直す。
    plugin_ids: Vec<String>,
    /// スキンのタイマー用。画面に入った時刻、カーソルが動いた時刻、決定した時刻。
    /// 見た目だけに使い、操作の判断には使わない。
    entered_at: Option<Instant>,
    cursor_moved_at: Option<Instant>,
    decided_at: Option<Instant>,
}

impl FrontMenuRuntime {
    pub(super) fn starting_at_title(start_at_title: bool) -> Self {
        Self {
            stage: start_at_title.then_some(FrontStage::Title),
            cursor: 0,
            has_title: start_at_title,
            notice: None,
            analog: AnalogStepper::default(),
            plugin_ids: Vec::new(),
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

    /// 項目を選べるか。プラグインは1つも見つからないと選べない。
    pub(super) fn is_available(&self, mode: FrontMode) -> bool {
        mode.available() && (mode != FrontMode::Plugin || !self.plugin_ids.is_empty())
    }

    /// カーソルを動かす一覧の項目数。
    fn item_count(&self) -> usize {
        match self.stage {
            Some(FrontStage::PluginSelect) => self.plugin_ids.len(),
            _ => FrontMode::ALL.len(),
        }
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

    /// 選曲画面などからモード選択へ戻る。カーソルは「通常プレイ」へ置く。
    pub(super) fn show_mode_select(&mut self) {
        self.stage = Some(FrontStage::ModeSelect);
        self.cursor = 0;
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
        if !matches!(self.stage, Some(FrontStage::ModeSelect | FrontStage::PluginSelect))
            || steps == 0
        {
            return false;
        }
        let before = self.cursor;
        self.notice = None;
        let direction = steps.signum();
        let count = self.item_count() as i32;
        if count == 0 {
            return false;
        }
        let in_plugins = self.stage == Some(FrontStage::PluginSelect);
        for _ in 0..steps.unsigned_abs() {
            let mut next = self.cursor as i32;
            // 選べない項目は飛ばす。選べる項目が1つもなければ動かさない。
            for _ in 0..count {
                next = (next + direction).rem_euclid(count);
                if in_plugins || self.is_available(FrontMode::ALL[next as usize]) {
                    self.cursor = next as usize;
                    break;
                }
            }
        }
        if self.cursor != before {
            self.cursor_moved_at = Some(Instant::now());
            self.decided_at = None;
        }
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
        }
    }

    /// マウスで項目をクリックした。
    pub(super) fn click(&mut self, index: usize) -> FrontCommand {
        match self.stage {
            None => FrontCommand::None,
            Some(FrontStage::Title) => self.handle(FrontInput::Confirm),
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
        let selectable = match self.stage {
            Some(FrontStage::ModeSelect) => {
                FrontMode::ALL.get(index).is_some_and(|mode| self.is_available(*mode))
            }
            Some(FrontStage::PluginSelect) => index < self.plugin_ids.len(),
            _ => false,
        };
        if selectable {
            if self.cursor != index {
                self.cursor_moved_at = Some(Instant::now());
                self.decided_at = None;
            }
            self.cursor = index;
        }
    }

    fn moved(&mut self, steps: i32) -> FrontCommand {
        if self.move_cursor(steps) { FrontCommand::Moved } else { FrontCommand::None }
    }
}

/// キーボード・コントローラーの解決済み入力を、タイトル・モード選択の操作へ変える。
/// 鍵盤・皿の決まりはクイックメニューと同じ（皿で上下、奇数鍵で決定、偶数鍵・E2・E4で戻る）。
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
            FrontStage::PluginSelect => None,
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
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let mut args = FluentArgs::new();
        args.set("version", env!("CARGO_PKG_VERSION"));
        let in_plugins = stage == FrontStage::PluginSelect;
        let items = if in_plugins {
            self.front
                .plugin_ids()
                .iter()
                .map(|id| crate::front_menu_ui::FrontMenuPanelItem {
                    label: id.clone(),
                    description: text.text("front-plugin-item-description"),
                    available: true,
                    status: None,
                })
                .collect()
        } else {
            FrontMode::ALL
                .iter()
                .map(|mode| {
                    let available = self.front.is_available(*mode);
                    crate::front_menu_ui::FrontMenuPanelItem {
                        label: text.text(mode.label_key()),
                        description: text.text(mode.description_key()),
                        available,
                        status: (!available).then(|| text.text(mode.unavailable_key())),
                    }
                })
                .collect()
        };
        Some(crate::front_menu_ui::FrontMenuPanel {
            mode_select: stage != FrontStage::Title,
            version: text.format("front-title-version", &args),
            press_any: text.text("front-title-press-any"),
            heading: text.text(if in_plugins { "front-plugin-title" } else { "front-mode-title" }),
            items,
            cursor: self.front.cursor(),
            hint: text.text("front-mode-hint"),
            notice: self.front.notice().map(|key| text.text(key)),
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

    /// 選曲画面などからモード選択へ戻る。
    pub(super) fn return_to_mode_select(&mut self) {
        if self.front.is_active() {
            return;
        }
        tracing::info!("returning to mode select");
        self.clear_select_hold();
        self.reset_select_analog_scroll();
        self.select.select_exit_hold_started_at = None;
        self.select.select_exit_requested = false;
        self.close_quick_menu(false);
        // アリーナが開いていれば閉じる（BMZ メニューの「閉じる」と同じ）。
        // モード選択では、何も接続しない・何も動かさない。
        self.close_arena_on_leaving_select();
        // 判定プラグインはプラグインモードの中だけ。モード選択へ戻ると外れる。
        self.set_active_judge_plugin(None);
        self.refresh_front_plugins();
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
        }
    }

    /// `data/judges/` の判定プラグインを読み直す。
    pub(super) fn refresh_front_plugins(&mut self) {
        let dir = crate::judge_plugins::judges_dir(&self.boot.app_paths);
        let ids = crate::judge_plugins::list_plugin_files(&dir).into_iter().map(|f| f.id).collect();
        self.front.set_plugin_ids(ids);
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
                // BMZ メニューを開く。閉じればそのままモード選択へ戻る。
                if let Some(egui) = self.ui.egui.as_mut() {
                    egui.open_advanced_settings();
                }
                self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
            }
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
        if !matches!(self.front.stage(), Some(FrontStage::ModeSelect | FrontStage::PluginSelect)) {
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

    /// キーボードの入力。タイトル・モード選択が出ている間は、ほかの画面へ流さない。
    /// 処理したら true。
    pub(super) fn route_front_keyboard(&mut self, event: &winit::event::KeyEvent) -> bool {
        if !self.front.is_active() {
            return false;
        }
        if event.state != ElementState::Pressed || event.repeat {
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
            let menu_input = match input.scene().standard() {
                Some(StandardKey::ArrowUp) => Some(QuickMenuInput::Up),
                Some(StandardKey::ArrowDown) => Some(QuickMenuInput::Down),
                Some(StandardKey::Enter) => Some(QuickMenuInput::Run),
                Some(StandardKey::Escape) => Some(QuickMenuInput::Close),
                _ => quick_menu_input_for(system),
            };
            if let Some(menu_input) = menu_input {
                self.apply_quick_menu_input(menu_input);
            }
            return true;
        }
        let front_input =
            front_input_for(input.scene().standard(), classify_system_input(input.scene()))
                // タイトルは何を押しても進む。
                .or((self.front.stage() == Some(FrontStage::Title)).then_some(FrontInput::Confirm));
        if let Some(front_input) = front_input {
            self.apply_front_input(front_input);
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
        if !input.pressed() || !bounce_accepted {
            return true;
        }
        if self.ui.egui.as_ref().is_some_and(|egui| egui.is_menu_visible()) {
            return true;
        }
        let system = classify_system_input(input.scene());
        // アナログ皿の合成ボタンは回転量（route_front_axis_ticks）で動かす。
        let analog = input.uses_analog_scroll();
        if matches!(self.front.stage(), Some(FrontStage::ModeSelect | FrontStage::PluginSelect))
            && analog
            && matches!(system, SystemInput::ScratchUp | SystemInput::ScratchDown)
        {
            return true;
        }
        let front_input = front_input_for(None, system)
            .or((self.front.stage() == Some(FrontStage::Title)).then_some(FrontInput::Confirm));
        if let Some(front_input) = front_input {
            self.apply_front_input(front_input);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn mode_order_puts_plugin_between_arena_and_settings() {
        assert_eq!(
            FrontMode::ALL,
            [
                FrontMode::Normal,
                FrontMode::Course,
                FrontMode::Arena,
                FrontMode::Plugin,
                FrontMode::Settings,
                FrontMode::Exit
            ]
        );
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
        assert_eq!(front.skin_event(Some(SKIN_EVENT_BMZ_FRONT_ITEM_BASE + 7)), FrontCommand::None);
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
}
