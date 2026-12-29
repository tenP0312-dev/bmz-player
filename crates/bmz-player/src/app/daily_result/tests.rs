use super::*;
use crate::i18n::AppLocale;
use crate::storage::daily_result::DailyRule;

fn row(lamp: Option<(ClearType, ClearType)>, gain: Option<u32>, is_new: bool) -> DailyChart {
    DailyChart {
        chart_sha256: [1; 32],
        rule: DailyRule::Builtin("LR2oraja"),
        is_new,
        lamp,
        score_gain: gain,
        rate: 88.5,
        clear: ClearType::Hard,
    }
}

#[test]
fn rows_show_what_improved() {
    let shown = |row: DailyChart, no_updates| {
        let row = daily_result_row(&row, no_updates, "title".to_string(), "★12");
        assert_eq!(row.detail, "★12  ·  LR2oraja");
        (row.lamp.map(|(label, _)| label), row.score)
    };
    let updated = row(Some((ClearType::Hard, ClearType::ExHard)), Some(45), false);
    assert_eq!(
        shown(updated, false),
        (Some("HARD → EX-HARD".to_string()), Some("+45".to_string()))
    );
    assert_eq!(shown(row(None, Some(3), false), false), (None, Some("+3".to_string())));
    // 初めての曲は NEW。伸びの数字は出さない。
    let new = row(Some((ClearType::NoPlay, ClearType::Hard)), None, true);
    assert_eq!(shown(new, false), (Some("NEW  HARD".to_string()), None));
    assert_eq!(shown(row(None, None, true), false), (Some("NEW".to_string()), None));
    assert_eq!(
        shown(row(None, None, false), true),
        (Some("HARD".to_string()), Some("88.50%".to_string()))
    );
}

#[test]
fn an_unknown_play_time_is_not_estimated() {
    let text = Localizer::new(AppLocale::Ja);
    assert_eq!(playtime_text(&text, None), "—");
    assert!(playtime_text(&text, Some(5400)).contains('1'));
}

#[test]
fn the_save_result_is_waited_for_and_failures_are_reported() {
    let (tx, rx) = std::sync::mpsc::channel();
    assert_eq!(poll_save(&rx), SavePoll::Waiting);
    tx.send(Ok(())).unwrap();
    assert_eq!(poll_save(&rx), SavePoll::Saved);
    tx.send(Err("disk full".to_string())).unwrap();
    assert_eq!(poll_save(&rx), SavePoll::Failed(Some("disk full".to_string())));
    drop(tx);
    assert_eq!(poll_save(&rx), SavePoll::Failed(None));
}

#[test]
fn the_first_cursor_is_save_and_exit() {
    let config = crate::config::profile_config::DailyResultConfig::default();
    assert!(config.show);
    assert_eq!(choice_index(config.last_choice), 0);
    assert_eq!(choice_index(DailyResultChoice::ExitOnly), 1);
}

#[test]
fn every_daily_result_text_exists_in_every_language() {
    let keys: Vec<&str> = include_str!("../daily_result.rs")
        .split('"')
        .filter(|part| part.starts_with("daily-result-"))
        .chain(["profile-daily-result", "profile-daily-result-help"])
        .collect();
    assert!(keys.len() > 20);
    for locale in AppLocale::SUPPORTED {
        let catalog = crate::i18n::catalog_source(locale);
        for key in &keys {
            assert!(
                catalog.lines().any(|line| line.starts_with(&format!("{key} ="))),
                "{locale:?}: {key}"
            );
        }
    }
}

/// 実際の入力経路。1プロセスに winit のイベントループは1つだけなので、これだけを走らせる。
/// Linux では `xvfb-run` の下で実行する。
#[test]
#[cfg(any(windows, target_os = "linux"))]
#[ignore = "creates a Winit event loop; run alone with --ignored"]
fn confirming_the_exit_shows_the_daily_result_and_escape_returns() {
    use crate::app::select_flow_controls::SelectExitAction;
    use crate::storage::score_db::{ScoreDatabase, ScoreRecord, ScoreRecordMetadata};
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use winit::event_loop::EventLoop;

    #[cfg(windows)]
    use winit::platform::windows::EventLoopBuilderExtWindows;
    #[cfg(target_os = "linux")]
    use winit::platform::x11::EventLoopBuilderExtX11;

    let event_loop =
        EventLoop::<AppUserEvent>::with_user_event().with_any_thread(true).build().unwrap();
    let data = crate::bootstrap::profile_tests::ProfileTestDir::new();
    let mut boot = data.boot();
    boot.app_config.input.gamepad_enabled = false;
    let (maintenance_tx, _) = tokio::sync::watch::channel(false);
    let mut app = WinitApp::new(
        boot,
        AppOptions { viewer_play: true, ..Default::default() },
        Instant::now(),
        None,
        None,
        Arc::new(AtomicBool::new(false)),
        event_loop.create_proxy(),
        LogBuffer::default(),
        maintenance_tx,
        None,
    )
    .unwrap();
    app.viewer_mode = false;
    app.ui.focused = true;

    let key = |app: &mut WinitApp, code| {
        app.dispatch_keyboard(
            &Stroke {
                physical_key: PhysicalKey::Code(code),
                state: ElementState::Pressed,
                repeat: false,
                native: false,
                text: None,
                timestamp: bmz_gameplay::input::backend::DeviceTimestamp::MonotonicNs(1),
            },
            false,
            false,
            false,
            None,
        );
    };
    let confirm = |app: &mut WinitApp| {
        app.front.show_mode_select();
        app.execute_quick_menu_action(super::super::quick_menu::QuickMenuAction::ConfirmExit);
        assert_eq!(app.take_select_exit_action(), Some(SelectExitAction::ConfirmedQuit));
        app.open_daily_result()
    };

    // 今日のプレイが0回なら出さない。
    assert!(!confirm(&mut app));

    let mut db = ScoreDatabase::open(&app.boot.profile_paths.score_db).unwrap();
    let record = ScoreRecord::from_play_result(
        &bmz_gameplay::result::PlayResult {
            chart_sha256: [7; 32],
            clear_type: ClearType::Normal,
            gauge_type: bmz_core::clear::GaugeType::Normal,
            gauge_value: 80.0,
            total_notes: 100,
            score: Default::default(),
            autoplay: false,
        },
        ScoreRecordMetadata::new(
            crate::ln_policy::LnScorePolicy::ForceLn,
            Default::default(),
            now_unix_seconds(),
            None,
            "Normal",
            "",
            "Beatoraja",
            0,
            Default::default(),
            "",
        ),
    );
    db.insert_score(&record).unwrap();

    assert!(confirm(&mut app));
    assert_eq!(app.ui.daily_result.as_ref().unwrap().cursor, 0, "初回は保存して終了");
    // 出している間、矢印キーはモード選択へ流れない。
    let front_cursor = app.front.cursor();
    key(&mut app, KeyCode::ArrowDown);
    assert_eq!(app.ui.daily_result.as_ref().unwrap().cursor, 1);
    assert_eq!(app.front.cursor(), front_cursor);
    key(&mut app, KeyCode::Escape);
    assert!(!app.daily_result_open());
    assert_eq!(app.front.stage(), Some(super::super::front_menu::FrontStage::ModeSelect));
    assert!(!app.tick_daily_result());
    assert_eq!(app.take_select_exit_action(), None);

    // 「そのまま終了」を選ぶと終了し、次はそこにカーソルが合う。
    assert!(confirm(&mut app));
    key(&mut app, KeyCode::ArrowDown);
    key(&mut app, KeyCode::Enter);
    assert!(app.tick_daily_result());
    assert_eq!(app.boot.profile_config.daily_result.last_choice, DailyResultChoice::ExitOnly);
    app.ui.daily_result = None;
    assert!(confirm(&mut app));
    assert_eq!(app.ui.daily_result.as_ref().unwrap().cursor, 1);

    // 書き出しに失敗したら終了せず、理由を出して選び直せる。
    let (tx, rx) = std::sync::mpsc::channel();
    app.ui.daily_result.as_mut().unwrap().phase = DailyResultPhase::Saving(rx);
    assert!(!app.tick_daily_result());
    key(&mut app, KeyCode::Escape);
    assert!(app.daily_result_open(), "書き出しを待つ間は操作を受けない");
    tx.send(Err("disk full".to_string())).unwrap();
    assert!(!app.tick_daily_result());
    assert!(app.ui.daily_result.as_ref().unwrap().error.as_ref().unwrap().contains("disk full"));
    let (tx, rx) = std::sync::mpsc::channel();
    app.ui.daily_result.as_mut().unwrap().phase = DailyResultPhase::Saving(rx);
    tx.send(Ok(())).unwrap();
    assert!(app.tick_daily_result());

    // 設定で OFF なら出さない。長押しの終了は確認を通らないので、出さない。
    app.ui.daily_result = None;
    app.boot.profile_config.daily_result.show = false;
    assert!(!confirm(&mut app));
    app.boot.profile_config.daily_result.show = true;
    app.select.select_exit_requested = true;
    assert_eq!(app.take_select_exit_action(), Some(SelectExitAction::Quit));
}
