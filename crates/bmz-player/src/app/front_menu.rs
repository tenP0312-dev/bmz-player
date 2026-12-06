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
}

/// モード選択に並べる項目。ノンストップミックスは別 Issue で扱うため枠を作らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FrontMode {
    Normal,
    Course,
    Arena,
    Settings,
    Exit,
}

impl FrontMode {
    pub(super) const ALL: [Self; 5] =
        [Self::Normal, Self::Course, Self::Arena, Self::Settings, Self::Exit];

    /// アリーナは段階3まで「準備中」にして選べなくする。
    pub(super) const fn available(self) -> bool {
        matches!(self, Self::Normal | Self::Course | Self::Settings | Self::Exit)
    }

    pub(super) const fn label_key(self) -> &'static str {
        match self {
            Self::Normal => "front-mode-normal",
            Self::Course => "front-mode-course",
            Self::Arena => "front-mode-arena",
            Self::Settings => "front-mode-settings",
            Self::Exit => "front-mode-exit",
        }
    }

    pub(super) const fn description_key(self) -> &'static str {
        match self {
            Self::Normal => "front-mode-normal-description",
            Self::Course => "front-mode-course-description",
            Self::Arena => "front-mode-arena-description",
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
}

/// タイトル・モード選択の状態。
#[derive(Debug, Default)]
pub(super) struct FrontMenuRuntime {
    stage: Option<FrontStage>,
    cursor: usize,
    /// タイトルから始めた。モード選択から Escape でタイトルへ戻れる。
    has_title: bool,
    analog: AnalogStepper,
}

impl FrontMenuRuntime {
    pub(super) fn starting_at_title(start_at_title: bool) -> Self {
        Self {
            stage: start_at_title.then_some(FrontStage::Title),
            cursor: 0,
            has_title: start_at_title,
            analog: AnalogStepper::default(),
        }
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

    /// 選曲画面などからモード選択へ戻る。カーソルは「通常プレイ」へ置く。
    pub(super) fn show_mode_select(&mut self) {
        self.stage = Some(FrontStage::ModeSelect);
        self.cursor = 0;
        self.analog.reset();
    }

    /// モード選択を抜けて選曲へ進む。
    pub(super) fn leave(&mut self) {
        self.stage = None;
        self.analog.reset();
    }

    /// 選べる項目だけを巡るようにカーソルを動かす。動いたら true。
    pub(super) fn move_cursor(&mut self, steps: i32) -> bool {
        if self.stage != Some(FrontStage::ModeSelect) || steps == 0 {
            return false;
        }
        let before = self.cursor;
        let direction = steps.signum();
        let count = FrontMode::ALL.len() as i32;
        for _ in 0..steps.unsigned_abs() {
            let mut next = self.cursor as i32;
            // 選べない項目は飛ばす。選べる項目が1つもなければ動かさない。
            for _ in 0..count {
                next = (next + direction).rem_euclid(count);
                if FrontMode::ALL[next as usize].available() {
                    self.cursor = next as usize;
                    break;
                }
            }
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
                self.analog.reset();
                FrontCommand::StageChanged
            }
            Some(FrontStage::ModeSelect) => match input {
                FrontInput::Up => self.moved(-1),
                FrontInput::Down => self.moved(1),
                FrontInput::Confirm => {
                    let mode = FrontMode::ALL[self.cursor.min(FrontMode::ALL.len() - 1)];
                    if mode.available() { FrontCommand::Run(mode) } else { FrontCommand::None }
                }
                FrontInput::Back if self.has_title => {
                    self.stage = Some(FrontStage::Title);
                    self.analog.reset();
                    FrontCommand::StageChanged
                }
                FrontInput::Back => FrontCommand::None,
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
                if !mode.available() {
                    return FrontCommand::None;
                }
                self.cursor = index;
                FrontCommand::Run(mode)
            }
        }
    }

    /// マウスが項目の上にある。選べる項目ならカーソルを合わせる。
    pub(super) fn hover(&mut self, index: usize) {
        if self.stage == Some(FrontStage::ModeSelect)
            && FrontMode::ALL.get(index).is_some_and(|mode| mode.available())
        {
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

    /// egui へ渡すタイトル・モード選択の表示内容。
    pub(super) fn front_menu_panel(&self) -> Option<crate::front_menu_ui::FrontMenuPanel> {
        let stage = self.front.stage()?;
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let mut args = FluentArgs::new();
        args.set("version", env!("CARGO_PKG_VERSION"));
        let items = FrontMode::ALL
            .iter()
            .map(|mode| crate::front_menu_ui::FrontMenuPanelItem {
                label: text.text(mode.label_key()),
                description: text.text(mode.description_key()),
                available: mode.available(),
                status: (!mode.available()).then(|| text.text("front-mode-unavailable")),
            })
            .collect();
        Some(crate::front_menu_ui::FrontMenuPanel {
            mode_select: stage == FrontStage::ModeSelect,
            version: text.format("front-title-version", &args),
            press_any: text.text("front-title-press-any"),
            heading: text.text("front-mode-title"),
            items,
            cursor: self.front.cursor(),
            hint: text.text("front-mode-hint"),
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
        self.front.show_mode_select();
        self.play_system_sound(crate::system_sound::SoundType::FolderClose);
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
            FrontCommand::Run(mode) => self.run_front_mode(mode),
        }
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
            // 段階3まで選べない（`FrontMode::available`）。
            FrontMode::Arena => {}
        }
    }

    /// 通常プレイの選曲画面へ入る。
    fn enter_normal_play_select(&mut self) {
        self.set_select_course_only(false);
        self.front.leave();
        // 選曲の演出はここから始める。スキンが読み込み中なら読み込み完了を待つ。
        self.request_scene_skin(SkinKind::Select);
        self.restart_select_scene_timers();
        self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
    }

    /// コース・段位だけを並べた選曲画面へ入る。
    fn enter_course_select(&mut self) {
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
        if self.front.stage() != Some(FrontStage::ModeSelect) {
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
        if self.front.stage() == Some(FrontStage::ModeSelect)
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

    #[test]
    fn cursor_skips_unavailable_modes_and_wraps() {
        let mut front = mode_select();
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(FrontMode::ALL[front.cursor()], FrontMode::Course);
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(FrontMode::ALL[front.cursor()], FrontMode::Settings);
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(FrontMode::ALL[front.cursor()], FrontMode::Exit);
        assert_eq!(front.handle(FrontInput::Down), FrontCommand::Moved);
        assert_eq!(FrontMode::ALL[front.cursor()], FrontMode::Normal);
        assert_eq!(front.handle(FrontInput::Up), FrontCommand::Moved);
        assert_eq!(FrontMode::ALL[front.cursor()], FrontMode::Exit);
        assert_eq!(front.handle(FrontInput::Confirm), FrontCommand::Run(FrontMode::Exit));
    }

    #[test]
    fn unavailable_modes_cannot_be_chosen_by_click() {
        let mut front = mode_select();
        let course = FrontMode::ALL.iter().position(|mode| *mode == FrontMode::Course).unwrap();
        let arena = FrontMode::ALL.iter().position(|mode| *mode == FrontMode::Arena).unwrap();
        assert_eq!(front.click(arena), FrontCommand::None);
        front.hover(arena);
        assert_eq!(front.cursor(), 0);
        // コース・段位は段階2から選べる。
        assert_eq!(front.click(course), FrontCommand::Run(FrontMode::Course));
        assert_eq!(front.cursor(), course);
        front.hover(0);
        let settings = FrontMode::ALL.iter().position(|mode| *mode == FrontMode::Settings).unwrap();
        assert_eq!(front.click(settings), FrontCommand::Run(FrontMode::Settings));
        assert_eq!(front.cursor(), settings);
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
}
