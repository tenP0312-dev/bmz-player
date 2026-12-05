//! クイックメニューのカーソルとページ。描画とは独立した状態だけを持つ。

use std::time::{Duration, Instant};

use bmz_core::lane::Lane;

use super::registry::{
    EXIT_CONFIRM_ITEMS, QuickMenuAction, QuickMenuContext, QuickMenuEntry, quick_menu_entries,
    quick_menu_shortcuts, shortcut_lane_for,
};
use crate::app::system_button::SystemButtonScreen;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) struct QuickMenuItem {
    pub(in crate::app) action: QuickMenuAction,
    pub(in crate::app) label_key: &'static str,
    /// E4 hold + この鍵盤でも実行できる。
    pub(in crate::app) shortcut: Option<Lane>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum QuickMenuPage {
    Main,
    ConfirmExit,
}

/// メニュー表示中のコントローラー入力。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum QuickMenuInput {
    Up,
    Down,
    /// 奇数鍵（KEY1 / 3 / 5 / 7）。
    Run,
    /// 偶数鍵・E2・E4。
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum QuickMenuCommand {
    None,
    /// カーソルやページが変わった。
    Moved,
    Close,
    /// メニューを閉じて操作を実行する。
    Execute(QuickMenuAction),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) struct QuickMenu {
    screen: SystemButtonScreen,
    page: QuickMenuPage,
    main_items: Vec<QuickMenuItem>,
    main_cursor: usize,
    cursor: usize,
    /// 終了の確認だけを開いた。取消すとメニューごと閉じる。
    confirm_only: bool,
}

impl QuickMenu {
    /// 使える項目がなければ開かない。
    pub(in crate::app) fn open(
        screen: SystemButtonScreen,
        context: QuickMenuContext,
    ) -> Option<Self> {
        let shortcuts = quick_menu_shortcuts(screen);
        let main_items: Vec<_> = quick_menu_entries(screen, context)
            .iter()
            .map(|entry| QuickMenuItem {
                action: entry.action,
                label_key: entry.label_key,
                shortcut: shortcut_lane_for(shortcuts, entry.action),
            })
            .collect();
        if main_items.is_empty() {
            return None;
        }
        Some(Self {
            screen,
            page: QuickMenuPage::Main,
            main_items,
            main_cursor: 0,
            cursor: 0,
            confirm_only: false,
        })
    }

    /// 終了の確認ページから開く（モード選択の「終了」）。カーソルは取消から始める。
    pub(in crate::app) fn open_exit_confirm(
        screen: SystemButtonScreen,
        context: QuickMenuContext,
    ) -> Option<Self> {
        let mut menu = Self::open(screen, context)?;
        menu.page = QuickMenuPage::ConfirmExit;
        menu.cursor = cancel_exit_index();
        menu.confirm_only = true;
        Some(menu)
    }

    pub(in crate::app) fn screen(&self) -> SystemButtonScreen {
        self.screen
    }

    pub(in crate::app) fn page(&self) -> QuickMenuPage {
        self.page
    }

    pub(in crate::app) fn cursor(&self) -> usize {
        self.cursor
    }

    pub(in crate::app) fn items(&self) -> Vec<QuickMenuItem> {
        match self.page {
            QuickMenuPage::Main => self.main_items.clone(),
            QuickMenuPage::ConfirmExit => EXIT_CONFIRM_ITEMS
                .iter()
                .map(|&QuickMenuEntry { action, label_key }| QuickMenuItem {
                    action,
                    label_key,
                    shortcut: None,
                })
                .collect(),
        }
    }

    fn item_count(&self) -> usize {
        match self.page {
            QuickMenuPage::Main => self.main_items.len(),
            QuickMenuPage::ConfirmExit => EXIT_CONFIRM_ITEMS.len(),
        }
    }

    /// 項目数で割った余りで、端から反対の端へ回り込む。
    pub(in crate::app) fn move_cursor(&mut self, steps: i32) -> bool {
        let count = self.item_count() as i64;
        if count <= 1 || steps == 0 {
            return false;
        }
        let next = (self.cursor as i64 + i64::from(steps)).rem_euclid(count) as usize;
        let moved = next != self.cursor;
        self.cursor = next;
        moved
    }

    pub(in crate::app) fn handle(&mut self, input: QuickMenuInput) -> QuickMenuCommand {
        match input {
            QuickMenuInput::Up => self.moved(-1),
            QuickMenuInput::Down => self.moved(1),
            QuickMenuInput::Close if self.page == QuickMenuPage::ConfirmExit => {
                self.leave_confirm()
            }
            QuickMenuInput::Close => QuickMenuCommand::Close,
            QuickMenuInput::Run => {
                let Some(item) = self.items().get(self.cursor).copied() else {
                    return QuickMenuCommand::None;
                };
                match item.action {
                    QuickMenuAction::RequestExit => {
                        self.main_cursor = self.cursor;
                        self.page = QuickMenuPage::ConfirmExit;
                        self.cursor = cancel_exit_index();
                        QuickMenuCommand::Moved
                    }
                    QuickMenuAction::CancelExit => self.leave_confirm(),
                    action => QuickMenuCommand::Execute(action),
                }
            }
        }
    }

    fn moved(&mut self, steps: i32) -> QuickMenuCommand {
        if self.move_cursor(steps) { QuickMenuCommand::Moved } else { QuickMenuCommand::None }
    }

    fn leave_confirm(&mut self) -> QuickMenuCommand {
        if self.confirm_only {
            return QuickMenuCommand::Close;
        }
        self.page = QuickMenuPage::Main;
        self.cursor = self.main_cursor;
        QuickMenuCommand::Moved
    }
}

fn cancel_exit_index() -> usize {
    EXIT_CONFIRM_ITEMS
        .iter()
        .position(|entry| entry.action == QuickMenuAction::CancelExit)
        .unwrap_or(0)
}

/// アナログ皿のtickを、一定量ごとのカーソル移動へ変える。
#[derive(Debug, Default)]
pub(in crate::app) struct AnalogStepper {
    buffer: i32,
    last_tick_at: Option<Instant>,
}

impl AnalogStepper {
    /// 戻り値は移動する段数（符号つき）。途切れた後の端数は捨てる。
    pub(in crate::app) fn push(
        &mut self,
        delta: i32,
        now: Instant,
        ticks_per_step: i32,
        idle_after: Duration,
    ) -> i32 {
        let idle =
            self.last_tick_at.is_none_or(|last| now.saturating_duration_since(last) > idle_after);
        self.last_tick_at = Some(now);
        if idle {
            self.buffer = 0;
        }
        self.buffer += delta;
        let ticks_per_step = ticks_per_step.max(1);
        let steps = self.buffer / ticks_per_step;
        self.buffer -= steps * ticks_per_step;
        steps
    }

    pub(in crate::app) fn reset(&mut self) {
        *self = Self::default();
    }
}
