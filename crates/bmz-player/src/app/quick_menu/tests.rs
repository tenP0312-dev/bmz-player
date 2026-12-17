use std::time::{Duration, Instant};

use bmz_core::lane::Lane;

use super::menu::AnalogStepper;
use super::registry::{
    EXIT_CONFIRM_ITEMS, QuickMenuShortcut, quick_menu_entries, shortcut_lane_for,
};
use super::*;
use crate::app::scene_input::{SelectAction, SelectMove};

fn ms(base: Instant, millis: u64) -> Instant {
    base + Duration::from_millis(millis)
}

#[test]
fn quick_menu_input_maps_scratch_odd_and_even_keys() {
    assert_eq!(quick_menu_input_for(SystemInput::ScratchUp), Some(QuickMenuInput::Up));
    assert_eq!(quick_menu_input_for(SystemInput::ScratchDown), Some(QuickMenuInput::Down));
    for lane in [Lane::Key1, Lane::Key3, Lane::Key5, Lane::Key7] {
        assert_eq!(quick_menu_input_for(SystemInput::Key(lane)), Some(QuickMenuInput::Run));
    }
    for lane in [Lane::Key2, Lane::Key4, Lane::Key6] {
        assert_eq!(quick_menu_input_for(SystemInput::Key(lane)), Some(QuickMenuInput::Close));
    }
    assert_eq!(quick_menu_input_for(SystemInput::E2), Some(QuickMenuInput::Close));
    assert_eq!(quick_menu_input_for(SystemInput::E4), Some(QuickMenuInput::Close));
    assert_eq!(quick_menu_input_for(SystemInput::E1), None);
    assert_eq!(quick_menu_input_for(SystemInput::E3), None);
    assert_eq!(quick_menu_input_for(SystemInput::Other), None);
}

#[test]
fn select_quick_menu_opens_with_the_agreed_items_and_wraps() {
    let mut menu =
        QuickMenu::open(SystemButtonScreen::Select, QuickMenuContext::default()).unwrap();
    assert_eq!(menu.screen(), SystemButtonScreen::Select);
    assert_eq!((menu.page(), menu.cursor()), (QuickMenuPage::Main, 0));
    let actions: Vec<_> = menu.items().iter().map(|item| item.action).collect();
    assert_eq!(
        actions,
        vec![
            QuickMenuAction::Select(SelectAction::Move(SelectMove::First)),
            QuickMenuAction::Select(SelectAction::Move(SelectMove::Last)),
            QuickMenuAction::OpenSearch,
            QuickMenuAction::Select(SelectAction::Sort),
            QuickMenuAction::Select(SelectAction::ModeFilter),
            QuickMenuAction::Select(SelectAction::DifficultyFilter),
            QuickMenuAction::Select(SelectAction::FavoriteSong),
            QuickMenuAction::Select(SelectAction::FavoriteChart),
            QuickMenuAction::Select(SelectAction::ReplayPlay),
            QuickMenuAction::OpenBmzMenu,
            QuickMenuAction::OpenModeSelect,
            QuickMenuAction::RequestExit,
        ]
    );
    assert_eq!(menu.handle(QuickMenuInput::Up), QuickMenuCommand::Moved);
    assert_eq!(menu.cursor(), actions.len() - 1, "cursor wraps to the last item");
    assert_eq!(menu.handle(QuickMenuInput::Down), QuickMenuCommand::Moved);
    assert_eq!(menu.cursor(), 0, "cursor wraps to the first item");
}

#[test]
fn run_executes_the_selected_item_and_close_closes() {
    let mut menu =
        QuickMenu::open(SystemButtonScreen::Select, QuickMenuContext::default()).unwrap();
    assert_eq!(
        menu.handle(QuickMenuInput::Run),
        QuickMenuCommand::Execute(QuickMenuAction::Select(SelectAction::Move(SelectMove::First)))
    );
    menu.handle(QuickMenuInput::Down);
    assert_eq!(
        menu.handle(QuickMenuInput::Run),
        QuickMenuCommand::Execute(QuickMenuAction::Select(SelectAction::Move(SelectMove::Last)))
    );
    menu.handle(QuickMenuInput::Down);
    assert_eq!(
        menu.handle(QuickMenuInput::Run),
        QuickMenuCommand::Execute(QuickMenuAction::OpenSearch)
    );
    // ソート〜リプレイ再生の6項目は、そのまま選曲の操作として実行する。
    for action in [
        SelectAction::Sort,
        SelectAction::ModeFilter,
        SelectAction::DifficultyFilter,
        SelectAction::FavoriteSong,
        SelectAction::FavoriteChart,
        SelectAction::ReplayPlay,
    ] {
        menu.handle(QuickMenuInput::Down);
        assert_eq!(
            menu.handle(QuickMenuInput::Run),
            QuickMenuCommand::Execute(QuickMenuAction::Select(action))
        );
    }
    menu.handle(QuickMenuInput::Down);
    assert_eq!(
        menu.handle(QuickMenuInput::Run),
        QuickMenuCommand::Execute(QuickMenuAction::OpenBmzMenu)
    );
    assert_eq!(menu.handle(QuickMenuInput::Close), QuickMenuCommand::Close);
}

#[test]
fn exit_needs_confirmation_and_starts_on_cancel() {
    let mut menu =
        QuickMenu::open(SystemButtonScreen::Select, QuickMenuContext::default()).unwrap();
    let exit_index = menu.items().len() - 1;
    menu.move_cursor(exit_index as i32);
    assert_eq!(menu.handle(QuickMenuInput::Run), QuickMenuCommand::Moved);
    assert_eq!(menu.page(), QuickMenuPage::ConfirmExit);
    assert_eq!(menu.items()[menu.cursor()].action, QuickMenuAction::CancelExit);

    // 取消（実行・閉じる操作のどちらでも）で元の一覧と位置へ戻る。
    assert_eq!(menu.handle(QuickMenuInput::Run), QuickMenuCommand::Moved);
    assert_eq!((menu.page(), menu.cursor()), (QuickMenuPage::Main, exit_index));
    menu.handle(QuickMenuInput::Run);
    assert_eq!(menu.handle(QuickMenuInput::Close), QuickMenuCommand::Moved);
    assert_eq!(menu.page(), QuickMenuPage::Main);

    // 確認ページで「終了する」を実行したときだけ終了を返す。
    menu.handle(QuickMenuInput::Run);
    menu.handle(QuickMenuInput::Up);
    assert_eq!(
        menu.handle(QuickMenuInput::Run),
        QuickMenuCommand::Execute(QuickMenuAction::ConfirmExit)
    );
}

#[test]
fn settings_folder_offers_bmz_menu_and_exit_only() {
    let actions: Vec<_> =
        QuickMenu::open(SystemButtonScreen::SettingsFolder, QuickMenuContext::default())
            .unwrap()
            .items()
            .iter()
            .map(|item| item.action)
            .collect();
    assert_eq!(
        actions,
        vec![
            QuickMenuAction::OpenBmzMenu,
            QuickMenuAction::OpenModeSelect,
            QuickMenuAction::RequestExit
        ]
    );
}

#[test]
fn viewer_offers_resume_reload_home_and_the_bmz_menu() {
    use super::registry::ViewerWaitingAction;
    let actions: Vec<_> =
        QuickMenu::open(SystemButtonScreen::ViewerWaiting, QuickMenuContext::default())
            .unwrap()
            .items()
            .iter()
            .map(|item| item.action)
            .collect();
    assert_eq!(
        actions,
        vec![
            QuickMenuAction::Viewer(ViewerWaitingAction::Resume),
            QuickMenuAction::Viewer(ViewerWaitingAction::Reload),
            QuickMenuAction::Viewer(ViewerWaitingAction::Home),
            QuickMenuAction::OpenBmzMenu,
        ]
    );
}

#[test]
fn result_menu_lists_replay_saves_favorites_ir_and_video_before_the_bmz_menu() {
    use crate::app::result_flow_favorites::ResultFavoriteKind;
    use crate::app::result_flow_interaction::ResultShortcut;
    let actions: Vec<_> = QuickMenu::open(SystemButtonScreen::Result, QuickMenuContext::default())
        .unwrap()
        .items()
        .iter()
        .map(|item| item.action)
        .collect();
    assert_eq!(
        actions,
        vec![
            QuickMenuAction::Result(ResultShortcut::SaveReplay(0)),
            QuickMenuAction::Result(ResultShortcut::SaveReplay(1)),
            QuickMenuAction::Result(ResultShortcut::SaveReplay(2)),
            QuickMenuAction::Result(ResultShortcut::SaveReplay(3)),
            QuickMenuAction::Result(ResultShortcut::Favorite(ResultFavoriteKind::Song)),
            QuickMenuAction::Result(ResultShortcut::Favorite(ResultFavoriteKind::Chart)),
            QuickMenuAction::Result(ResultShortcut::OpenIr),
            QuickMenuAction::Result(ResultShortcut::ExportVideo),
            QuickMenuAction::OpenBmzMenu,
        ]
    );
}

#[test]
fn every_screen_has_items_with_catalog_labels_in_all_locales() {
    let catalogs = [
        include_str!("../../i18n/locales/ja.ftl"),
        include_str!("../../i18n/locales/en.ftl"),
        include_str!("../../i18n/locales/ko.ftl"),
        include_str!("../../i18n/locales/zh-CN.ftl"),
        include_str!("../../i18n/locales/zh-HK.ftl"),
        include_str!("../../i18n/locales/zh-TW.ftl"),
    ];
    for screen in [
        SystemButtonScreen::Select,
        SystemButtonScreen::SettingsFolder,
        SystemButtonScreen::Result,
        SystemButtonScreen::ViewerWaiting,
    ] {
        assert!(QuickMenu::open(screen, QuickMenuContext::default()).is_some(), "{screen:?}");
        let entries = quick_menu_entries(screen, QuickMenuContext { key_binding_row: true });
        let labels = entries.iter().chain(EXIT_CONFIRM_ITEMS).map(|entry| entry.label_key).chain([
            "quick-menu-title",
            "quick-menu-hint",
            "quick-menu-exit-title",
        ]);
        for label in labels {
            for catalog in catalogs {
                assert!(catalog.contains(&format!("\n{label} = ")), "missing {label}");
            }
        }
    }
}

#[test]
fn shortcut_table_resolves_lanes_and_shows_them_beside_items() {
    let table = [QuickMenuShortcut { lane: Lane::Key1, action: QuickMenuAction::OpenBmzMenu }];
    assert_eq!(shortcut_action_for(&table, Lane::Key1), Some(QuickMenuAction::OpenBmzMenu));
    assert_eq!(shortcut_action_for(&table, Lane::Key2), None);
    assert_eq!(shortcut_lane_for(&table, QuickMenuAction::OpenBmzMenu), Some(Lane::Key1));
    assert_eq!(shortcut_lane_for(&table, QuickMenuAction::RequestExit), None);
    assert_eq!(shortcut_label(Lane::Key7), "E4+KEY7");
}

#[test]
fn analog_stepper_converts_ticks_and_drops_stale_remainder() {
    let mut stepper = AnalogStepper::default();
    let start = Instant::now();
    let idle = Duration::from_millis(200);
    assert_eq!(stepper.push(3, start, 4, idle), 0);
    assert_eq!(stepper.push(6, ms(start, 50), 4, idle), 2);
    // 途切れた後の端数（1）は捨てる。
    assert_eq!(stepper.push(-3, ms(start, 400), 4, idle), 0);
    assert_eq!(stepper.push(-1, ms(start, 420), 4, idle), -1);
}

#[test]
fn e1_to_e3_holds_stay_suppressed_while_the_menu_is_open() {
    use crate::app::system_button::suppress_e_holds_while_system_button;
    use std::collections::HashSet;
    let holds = HashSet::from([InputActionConfig::E1, InputActionConfig::E4]);
    let (start, select, e_holds) =
        suppress_e_holds_while_system_button(true, (true, true, holds.clone()));
    assert!(!start && !select);
    assert_eq!(e_holds, HashSet::from([InputActionConfig::E4]));
    // メニューを開いていなければ、そのまま通す。
    let (start, _, e_holds) = suppress_e_holds_while_system_button(false, (true, false, holds));
    assert!(start);
    assert_eq!(e_holds.len(), 2);
}

#[test]
fn key_binding_items_appear_only_in_the_settings_folder_on_a_binding_row() {
    let on_row = QuickMenuContext { key_binding_row: true };
    let actions: Vec<_> = QuickMenu::open(SystemButtonScreen::SettingsFolder, on_row)
        .unwrap()
        .items()
        .iter()
        .map(|item| item.action)
        .collect();
    assert_eq!(
        actions,
        vec![
            QuickMenuAction::RestoreKeyBindingDefault,
            QuickMenuAction::ClearKeyBinding,
            QuickMenuAction::OpenBmzMenu,
            QuickMenuAction::OpenModeSelect,
            QuickMenuAction::RequestExit,
        ]
    );
    // 割り当ての行でなければ出さない。ほかの画面では行を選んでいても出さない。
    for (screen, context) in [
        (SystemButtonScreen::SettingsFolder, QuickMenuContext::default()),
        (SystemButtonScreen::Select, on_row),
        (SystemButtonScreen::Result, on_row),
        (SystemButtonScreen::ViewerWaiting, on_row),
    ] {
        let actions = QuickMenu::open(screen, context).unwrap().items();
        assert!(
            actions.iter().all(|item| !matches!(
                item.action,
                QuickMenuAction::RestoreKeyBindingDefault | QuickMenuAction::ClearKeyBinding
            )),
            "{screen:?}"
        );
    }
}

#[test]
fn key_binding_items_run_immediately_without_confirmation() {
    let mut menu = QuickMenu::open(
        SystemButtonScreen::SettingsFolder,
        QuickMenuContext { key_binding_row: true },
    )
    .unwrap();
    assert_eq!(
        menu.handle(QuickMenuInput::Run),
        QuickMenuCommand::Execute(QuickMenuAction::RestoreKeyBindingDefault)
    );
    menu.handle(QuickMenuInput::Down);
    assert_eq!(
        menu.handle(QuickMenuInput::Run),
        QuickMenuCommand::Execute(QuickMenuAction::ClearKeyBinding)
    );
}

#[test]
fn select_menu_has_search_item_and_key1_shortcut() {
    let entries = quick_menu_entries(SystemButtonScreen::Select, QuickMenuContext::default());
    assert!(entries.iter().any(|entry| entry.action == QuickMenuAction::OpenSearch));
    assert_eq!(
        super::shortcut_action_for(
            super::quick_menu_shortcuts(SystemButtonScreen::Select),
            Lane::Key1
        ),
        Some(QuickMenuAction::OpenSearch)
    );
    // 設定フォルダ・リザルトには出さない。
    for screen in [
        SystemButtonScreen::SettingsFolder,
        SystemButtonScreen::Result,
        SystemButtonScreen::ViewerWaiting,
    ] {
        assert!(
            quick_menu_entries(screen, QuickMenuContext::default())
                .iter()
                .all(|entry| entry.action != QuickMenuAction::OpenSearch)
        );
    }
}

#[test]
fn select_shortcuts_follow_the_agreed_key_order() {
    let shortcuts = super::quick_menu_shortcuts(SystemButtonScreen::Select);
    let expected = [
        (Lane::Key1, QuickMenuAction::OpenSearch),
        (Lane::Key2, QuickMenuAction::Select(SelectAction::Sort)),
        (Lane::Key3, QuickMenuAction::Select(SelectAction::ModeFilter)),
        (Lane::Key4, QuickMenuAction::Select(SelectAction::DifficultyFilter)),
        (Lane::Key5, QuickMenuAction::Select(SelectAction::FavoriteSong)),
        (Lane::Key6, QuickMenuAction::Select(SelectAction::FavoriteChart)),
        (Lane::Key7, QuickMenuAction::Select(SelectAction::ReplayPlay)),
    ];
    for (lane, action) in expected {
        assert_eq!(shortcut_action_for(shortcuts, lane), Some(action), "{lane:?}");
    }
    assert_eq!(shortcut_action_for(shortcuts, Lane::Scratch), None);
}

#[test]
fn result_shortcuts_follow_the_agreed_key_order() {
    use crate::app::result_flow_favorites::ResultFavoriteKind;
    use crate::app::result_flow_interaction::ResultShortcut;
    let shortcuts = super::quick_menu_shortcuts(SystemButtonScreen::Result);
    let expected = [
        (Lane::Key1, ResultShortcut::SaveReplay(0)),
        (Lane::Key2, ResultShortcut::SaveReplay(1)),
        (Lane::Key3, ResultShortcut::SaveReplay(2)),
        (Lane::Key4, ResultShortcut::SaveReplay(3)),
        (Lane::Key5, ResultShortcut::Favorite(ResultFavoriteKind::Song)),
        (Lane::Key6, ResultShortcut::Favorite(ResultFavoriteKind::Chart)),
        (Lane::Key7, ResultShortcut::OpenIr),
    ];
    for (lane, action) in expected {
        assert_eq!(
            shortcut_action_for(shortcuts, lane),
            Some(QuickMenuAction::Result(action)),
            "{lane:?}"
        );
    }
}

#[test]
fn every_shortcut_has_a_menu_item_that_shows_its_key() {
    for screen in [SystemButtonScreen::Select, SystemButtonScreen::Result] {
        let menu = QuickMenu::open(screen, QuickMenuContext::default()).unwrap();
        for shortcut in super::quick_menu_shortcuts(screen) {
            let item = menu.items().into_iter().find(|item| item.action == shortcut.action);
            assert_eq!(item.and_then(|item| item.shortcut), Some(shortcut.lane), "{screen:?}");
        }
    }
}

#[test]
fn replay_slots_are_zero_based_and_limited_to_four() {
    use crate::app::integration_support::replay_slot_from_number;
    assert_eq!(replay_slot_from_number(0), None);
    assert_eq!([1, 2, 3, 4].map(replay_slot_from_number), [Some(0), Some(1), Some(2), Some(3)]);
    assert_eq!(replay_slot_from_number(5), None);
}

#[test]
fn settings_folder_and_mode_select_quick_menus_have_the_agreed_items() {
    let actions = |screen| {
        QuickMenu::open(screen, QuickMenuContext::default())
            .unwrap()
            .items()
            .iter()
            .map(|item| item.action)
            .collect::<Vec<_>>()
    };
    // 設定フォルダでも、選曲と同じく「モード選択へ」を出す。
    assert_eq!(
        actions(SystemButtonScreen::SettingsFolder),
        vec![
            QuickMenuAction::OpenBmzMenu,
            QuickMenuAction::OpenModeSelect,
            QuickMenuAction::RequestExit
        ]
    );
    // モード選択自身には「モード選択へ」を出さない。
    assert_eq!(
        actions(SystemButtonScreen::ModeSelect),
        vec![QuickMenuAction::OpenBmzMenu, QuickMenuAction::RequestExit]
    );
    // Resultとviewer待機には出さない（選曲へ戻る操作が別にある）。
    for screen in [SystemButtonScreen::Result, SystemButtonScreen::ViewerWaiting] {
        assert!(!actions(screen).contains(&QuickMenuAction::OpenModeSelect));
    }
}

#[test]
fn exit_confirm_can_open_directly_and_cancel_closes_the_menu() {
    let mut menu =
        QuickMenu::open_exit_confirm(SystemButtonScreen::ModeSelect, QuickMenuContext::default())
            .unwrap();
    assert_eq!(menu.page(), QuickMenuPage::ConfirmExit);
    // カーソルは取消から始める。
    assert_eq!(menu.items()[menu.cursor()].action, QuickMenuAction::CancelExit);
    assert_eq!(menu.handle(QuickMenuInput::Run), QuickMenuCommand::Close);

    let mut menu =
        QuickMenu::open_exit_confirm(SystemButtonScreen::ModeSelect, QuickMenuContext::default())
            .unwrap();
    assert_eq!(menu.handle(QuickMenuInput::Close), QuickMenuCommand::Close);

    let mut menu =
        QuickMenu::open_exit_confirm(SystemButtonScreen::ModeSelect, QuickMenuContext::default())
            .unwrap();
    assert_eq!(menu.handle(QuickMenuInput::Up), QuickMenuCommand::Moved);
    assert_eq!(
        menu.handle(QuickMenuInput::Run),
        QuickMenuCommand::Execute(QuickMenuAction::ConfirmExit)
    );
}

#[test]
fn keyboard_moves_with_arrows_in_both_directions_and_runs_with_enter() {
    use crate::app::input_resolve::StandardKey;
    let key = |standard| quick_menu_keyboard_input(Some(standard), SystemInput::Other);
    // はい / いいえの2択でも、上下・左右のどちらの矢印でも選べる。
    assert_eq!(key(StandardKey::ArrowUp), Some(QuickMenuInput::Up));
    assert_eq!(key(StandardKey::ArrowLeft), Some(QuickMenuInput::Up));
    assert_eq!(key(StandardKey::ArrowDown), Some(QuickMenuInput::Down));
    assert_eq!(key(StandardKey::ArrowRight), Some(QuickMenuInput::Down));
    assert_eq!(key(StandardKey::Enter), Some(QuickMenuInput::Run));
    assert_eq!(key(StandardKey::Space), Some(QuickMenuInput::Run));
    assert_eq!(key(StandardKey::Escape), Some(QuickMenuInput::Close));
    // 標準キーでなければ、コントローラーと同じ決まりに従う。
    assert_eq!(
        quick_menu_keyboard_input(None, SystemInput::ScratchDown),
        Some(QuickMenuInput::Down)
    );
    assert_eq!(quick_menu_keyboard_input(None, SystemInput::Other), None);
}
