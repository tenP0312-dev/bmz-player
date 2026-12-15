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

use crate::app::result_flow_favorites::ResultFavoriteKind;
use crate::app::result_flow_interaction::ResultShortcut;
use crate::app::scene_input::{SelectAction, SelectMove};
use crate::app::system_button::SystemButtonScreen;

/// クイックメニュー項目・近道から実行する操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum QuickMenuAction {
    /// 選曲画面の既存操作。
    Select(SelectAction),
    OpenBmzMenu,
    /// 選曲画面からモード選択へ戻る。
    OpenModeSelect,
    /// 曲名の検索を、画面キーボードで始める（英数字だけ）。
    OpenSearch,
    /// リザルトの操作（リプレイ保存・お気に入り・OPEN IR）。
    Result(ResultShortcut),
    /// Viewer待機中の操作（再開・再読み込み・先頭へ）。
    Viewer(ViewerWaitingAction),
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

/// Viewer待機中のクイックメニューから実行する操作。キーボードのSpace / F5 / Homeと同じ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum ViewerWaitingAction {
    /// 保持中の位置から再生を再開する（Space）。
    Resume,
    /// 現在小節から再読み込みする（F5）。
    Reload,
    /// 先頭から再生する（Home）。
    Home,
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

const fn shortcut(lane: Lane, action: QuickMenuAction) -> QuickMenuShortcut {
    QuickMenuShortcut { lane, action }
}

const OPEN_BMZ_MENU: QuickMenuEntry =
    entry(QuickMenuAction::OpenBmzMenu, "quick-menu-open-bmz-menu");
const OPEN_MODE_SELECT: QuickMenuEntry =
    entry(QuickMenuAction::OpenModeSelect, "quick-menu-open-mode-select");
const REQUEST_EXIT: QuickMenuEntry = entry(QuickMenuAction::RequestExit, "quick-menu-exit");

const SELECT_SORT: QuickMenuEntry =
    entry(QuickMenuAction::Select(SelectAction::Sort), "quick-menu-select-sort");
const SELECT_MODE_FILTER: QuickMenuEntry =
    entry(QuickMenuAction::Select(SelectAction::ModeFilter), "quick-menu-select-mode-filter");
const SELECT_DIFFICULTY_FILTER: QuickMenuEntry = entry(
    QuickMenuAction::Select(SelectAction::DifficultyFilter),
    "quick-menu-select-difficulty-filter",
);
const SELECT_FAVORITE_SONG: QuickMenuEntry =
    entry(QuickMenuAction::Select(SelectAction::FavoriteSong), "quick-menu-favorite-song");
const SELECT_FAVORITE_CHART: QuickMenuEntry =
    entry(QuickMenuAction::Select(SelectAction::FavoriteChart), "quick-menu-favorite-chart");
const SELECT_REPLAY_PLAY: QuickMenuEntry =
    entry(QuickMenuAction::Select(SelectAction::ReplayPlay), "quick-menu-select-replay-play");

const RESULT_SAVE_REPLAY: [QuickMenuEntry; 4] = [
    entry(QuickMenuAction::Result(ResultShortcut::SaveReplay(0)), "quick-menu-result-replay-1"),
    entry(QuickMenuAction::Result(ResultShortcut::SaveReplay(1)), "quick-menu-result-replay-2"),
    entry(QuickMenuAction::Result(ResultShortcut::SaveReplay(2)), "quick-menu-result-replay-3"),
    entry(QuickMenuAction::Result(ResultShortcut::SaveReplay(3)), "quick-menu-result-replay-4"),
];
const RESULT_FAVORITE_SONG: QuickMenuEntry = entry(
    QuickMenuAction::Result(ResultShortcut::Favorite(ResultFavoriteKind::Song)),
    "quick-menu-favorite-song",
);
const RESULT_FAVORITE_CHART: QuickMenuEntry = entry(
    QuickMenuAction::Result(ResultShortcut::Favorite(ResultFavoriteKind::Chart)),
    "quick-menu-favorite-chart",
);
const RESULT_OPEN_IR: QuickMenuEntry =
    entry(QuickMenuAction::Result(ResultShortcut::OpenIr), "quick-menu-result-open-ir");

const RESULT_EXPORT_VIDEO: QuickMenuEntry =
    entry(QuickMenuAction::Result(ResultShortcut::ExportVideo), "quick-menu-result-export-video");

const SELECT_ITEMS: &[QuickMenuEntry] = &[
    entry(
        QuickMenuAction::Select(SelectAction::Move(SelectMove::First)),
        "quick-menu-select-first",
    ),
    entry(QuickMenuAction::Select(SelectAction::Move(SelectMove::Last)), "quick-menu-select-last"),
    entry(QuickMenuAction::OpenSearch, "quick-menu-search"),
    SELECT_SORT,
    SELECT_MODE_FILTER,
    SELECT_DIFFICULTY_FILTER,
    SELECT_FAVORITE_SONG,
    SELECT_FAVORITE_CHART,
    SELECT_REPLAY_PLAY,
    OPEN_BMZ_MENU,
    OPEN_MODE_SELECT,
    REQUEST_EXIT,
];

const SETTINGS_FOLDER_ITEMS: &[QuickMenuEntry] = &[OPEN_BMZ_MENU, OPEN_MODE_SELECT, REQUEST_EXIT];

/// モード選択。「設定」「終了」は画面の項目にもあるが、E4でも同じ決まりで開けるようにする。
const MODE_SELECT_ITEMS: &[QuickMenuEntry] = &[OPEN_BMZ_MENU, REQUEST_EXIT];

/// キーコンフィグの割り当ての行を選んでいるときだけ、先頭に出す項目。
const KEY_BINDING_ITEMS: &[QuickMenuEntry] = &[
    entry(QuickMenuAction::RestoreKeyBindingDefault, "quick-menu-key-binding-restore"),
    entry(QuickMenuAction::ClearKeyBinding, "quick-menu-key-binding-clear"),
];

const RESULT_ITEMS: &[QuickMenuEntry] = &[
    RESULT_SAVE_REPLAY[0],
    RESULT_SAVE_REPLAY[1],
    RESULT_SAVE_REPLAY[2],
    RESULT_SAVE_REPLAY[3],
    RESULT_FAVORITE_SONG,
    RESULT_FAVORITE_CHART,
    RESULT_OPEN_IR,
    RESULT_EXPORT_VIDEO,
    OPEN_BMZ_MENU,
];

const VIEWER_WAITING_ITEMS: &[QuickMenuEntry] = &[
    entry(QuickMenuAction::Viewer(ViewerWaitingAction::Resume), "quick-menu-viewer-resume"),
    entry(QuickMenuAction::Viewer(ViewerWaitingAction::Reload), "quick-menu-viewer-reload"),
    entry(QuickMenuAction::Viewer(ViewerWaitingAction::Home), "quick-menu-viewer-home"),
    OPEN_BMZ_MENU,
];

/// 終了の確認。カーソルは取消（2番目）から始める。
pub(in crate::app) const EXIT_CONFIRM_ITEMS: &[QuickMenuEntry] = &[
    entry(QuickMenuAction::ConfirmExit, "quick-menu-exit-confirm"),
    entry(QuickMenuAction::CancelExit, "quick-menu-exit-cancel"),
];

/// E4 hold + KEY1〜7。選曲は 検索 / ソート / キーモード / 難易度 / お気に入り（曲）/
/// お気に入り（譜面）/ リプレイ再生。
const SELECT_SHORTCUTS: &[QuickMenuShortcut] = &[
    shortcut(Lane::Key1, QuickMenuAction::OpenSearch),
    shortcut(Lane::Key2, SELECT_SORT.action),
    shortcut(Lane::Key3, SELECT_MODE_FILTER.action),
    shortcut(Lane::Key4, SELECT_DIFFICULTY_FILTER.action),
    shortcut(Lane::Key5, SELECT_FAVORITE_SONG.action),
    shortcut(Lane::Key6, SELECT_FAVORITE_CHART.action),
    shortcut(Lane::Key7, SELECT_REPLAY_PLAY.action),
];
const SETTINGS_FOLDER_SHORTCUTS: &[QuickMenuShortcut] = &[];
const MODE_SELECT_SHORTCUTS: &[QuickMenuShortcut] = &[];
/// E4 hold + KEY1〜4 でリプレイ保存（スロット1〜4）、KEY5 / 6 でお気に入り（曲・譜面）、KEY7 でOPEN IR。
const RESULT_SHORTCUTS: &[QuickMenuShortcut] = &[
    shortcut(Lane::Key1, RESULT_SAVE_REPLAY[0].action),
    shortcut(Lane::Key2, RESULT_SAVE_REPLAY[1].action),
    shortcut(Lane::Key3, RESULT_SAVE_REPLAY[2].action),
    shortcut(Lane::Key4, RESULT_SAVE_REPLAY[3].action),
    shortcut(Lane::Key5, RESULT_FAVORITE_SONG.action),
    shortcut(Lane::Key6, RESULT_FAVORITE_CHART.action),
    shortcut(Lane::Key7, RESULT_OPEN_IR.action),
];
const VIEWER_WAITING_SHORTCUTS: &[QuickMenuShortcut] = &[];

pub(in crate::app) fn quick_menu_entries(
    screen: SystemButtonScreen,
    context: QuickMenuContext,
) -> Vec<QuickMenuEntry> {
    let screen_items = match screen {
        SystemButtonScreen::Select => SELECT_ITEMS,
        SystemButtonScreen::SettingsFolder => SETTINGS_FOLDER_ITEMS,
        SystemButtonScreen::ModeSelect => MODE_SELECT_ITEMS,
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
        SystemButtonScreen::ModeSelect => MODE_SELECT_SHORTCUTS,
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
