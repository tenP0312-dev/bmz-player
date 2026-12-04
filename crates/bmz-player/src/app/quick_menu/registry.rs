//! 画面ごとのクイックメニュー項目と、E4 hold + KEY1〜7 の近道の表。
//!
//! 項目を足すときは、次の3か所を変える。
//! 1. 必要なら [`QuickMenuAction`] に操作を足し、`WinitApp::execute_quick_menu_action` で実行する。
//!    選曲画面の既存操作は `QuickMenuAction::Select(SelectAction::…)` で足りる。
//! 2. 画面の表（`SELECT_ITEMS` など）へ [`QuickMenuEntry`] を足す。表の順が表示順になる。
//! 3. 表示名のキーを `i18n/locales/*.ftl` の全カタログへ足す。
//!
//! 近道は画面の近道表（`SELECT_SHORTCUTS` など）へ足す。同じ操作が項目にあれば、項目の横に表示する。

use bmz_core::lane::Lane;

use crate::app::scene_input::{SelectAction, SelectMove};
use crate::app::system_button::SystemButtonScreen;

/// クイックメニュー項目・近道から実行する操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum QuickMenuAction {
    /// 選曲画面の既存操作。
    Select(SelectAction),
    OpenBmzMenu,
    /// 曲名の検索を、画面キーボードで始める（英数字だけ）。
    OpenSearch,
    /// 終了の確認を表示する。
    RequestExit,
    /// 確認後に終了する。
    ConfirmExit,
    /// 確認を取り消して元の一覧へ戻る。
    CancelExit,
    /// キーコンフィグで選んでいる割り当てを、既定へ戻す。
    RestoreKeyBindingDefault,
    /// キーコンフィグで選んでいる割り当てを、解除する。
    ClearKeyBinding,
}

/// メニューを開いた時点の画面の状態。項目の出し分けに使う。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::app) struct QuickMenuContext {
    /// 設定フォルダのキーコンフィグで、割り当ての行を選んでいる。
    pub(in crate::app) key_binding_row: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) struct QuickMenuEntry {
    pub(in crate::app) action: QuickMenuAction,
    /// 表示名のメッセージキー。
    pub(in crate::app) label_key: &'static str,
}

const fn entry(action: QuickMenuAction, label_key: &'static str) -> QuickMenuEntry {
    QuickMenuEntry { action, label_key }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) struct QuickMenuShortcut {
    /// E4を押したまま押す鍵盤。
    pub(in crate::app) lane: Lane,
    pub(in crate::app) action: QuickMenuAction,
}

const OPEN_BMZ_MENU: QuickMenuEntry =
    entry(QuickMenuAction::OpenBmzMenu, "quick-menu-open-bmz-menu");
const REQUEST_EXIT: QuickMenuEntry = entry(QuickMenuAction::RequestExit, "quick-menu-exit");

const SELECT_ITEMS: &[QuickMenuEntry] = &[
    entry(
        QuickMenuAction::Select(SelectAction::Move(SelectMove::First)),
        "quick-menu-select-first",
    ),
    entry(QuickMenuAction::Select(SelectAction::Move(SelectMove::Last)), "quick-menu-select-last"),
    entry(QuickMenuAction::OpenSearch, "quick-menu-search"),
    OPEN_BMZ_MENU,
    REQUEST_EXIT,
];

const SETTINGS_FOLDER_ITEMS: &[QuickMenuEntry] = &[OPEN_BMZ_MENU, REQUEST_EXIT];

/// キーコンフィグの割り当ての行を選んでいるときだけ、先頭に出す項目。
const KEY_BINDING_ITEMS: &[QuickMenuEntry] = &[
    entry(QuickMenuAction::RestoreKeyBindingDefault, "quick-menu-key-binding-restore"),
    entry(QuickMenuAction::ClearKeyBinding, "quick-menu-key-binding-clear"),
];

const RESULT_ITEMS: &[QuickMenuEntry] = &[OPEN_BMZ_MENU];

const VIEWER_WAITING_ITEMS: &[QuickMenuEntry] = &[OPEN_BMZ_MENU];

/// 終了の確認。カーソルは取消（2番目）から始める。
pub(in crate::app) const EXIT_CONFIRM_ITEMS: &[QuickMenuEntry] = &[
    entry(QuickMenuAction::ConfirmExit, "quick-menu-exit-confirm"),
    entry(QuickMenuAction::CancelExit, "quick-menu-exit-cancel"),
];

// X5・X6で、選曲はソート・フィルター等、リザルトはリプレイ保存等の近道を足す。
const SELECT_SHORTCUTS: &[QuickMenuShortcut] =
    &[QuickMenuShortcut { lane: Lane::Key1, action: QuickMenuAction::OpenSearch }];
const SETTINGS_FOLDER_SHORTCUTS: &[QuickMenuShortcut] = &[];
const RESULT_SHORTCUTS: &[QuickMenuShortcut] = &[];
const VIEWER_WAITING_SHORTCUTS: &[QuickMenuShortcut] = &[];

pub(in crate::app) fn quick_menu_entries(
    screen: SystemButtonScreen,
    context: QuickMenuContext,
) -> Vec<QuickMenuEntry> {
    let screen_items = match screen {
        SystemButtonScreen::Select => SELECT_ITEMS,
        SystemButtonScreen::SettingsFolder => SETTINGS_FOLDER_ITEMS,
        SystemButtonScreen::Result => RESULT_ITEMS,
        SystemButtonScreen::ViewerWaiting => VIEWER_WAITING_ITEMS,
    };
    let extra = if screen == SystemButtonScreen::SettingsFolder && context.key_binding_row {
        KEY_BINDING_ITEMS
    } else {
        &[]
    };
    extra.iter().chain(screen_items).copied().collect()
}

pub(in crate::app) fn quick_menu_shortcuts(
    screen: SystemButtonScreen,
) -> &'static [QuickMenuShortcut] {
    match screen {
        SystemButtonScreen::Select => SELECT_SHORTCUTS,
        SystemButtonScreen::SettingsFolder => SETTINGS_FOLDER_SHORTCUTS,
        SystemButtonScreen::Result => RESULT_SHORTCUTS,
        SystemButtonScreen::ViewerWaiting => VIEWER_WAITING_SHORTCUTS,
    }
}

/// E4 hold + 鍵盤で実行する操作。
pub(in crate::app) fn shortcut_action_for(
    shortcuts: &[QuickMenuShortcut],
    lane: Lane,
) -> Option<QuickMenuAction> {
    shortcuts.iter().find(|shortcut| shortcut.lane == lane).map(|shortcut| shortcut.action)
}

/// 項目の横に出す近道の鍵盤。
pub(in crate::app) fn shortcut_lane_for(
    shortcuts: &[QuickMenuShortcut],
    action: QuickMenuAction,
) -> Option<Lane> {
    shortcuts.iter().find(|shortcut| shortcut.action == action).map(|shortcut| shortcut.lane)
}
