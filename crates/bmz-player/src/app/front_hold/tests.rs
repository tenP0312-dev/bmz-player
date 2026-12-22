use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use bmz_gameplay::input::backend::{DeviceTimestamp, PhysicalControl};
use winit::event_loop::EventLoop;

use super::*;
use crate::app::system_button::SystemButtonScreen;
use crate::input::gamepad::GamepadButtonEvent;

const DELAY: Duration = Duration::from_millis(180);
const INTERVAL: Duration = Duration::from_millis(60);
const PAD: DeviceId = DeviceId(2);
const LIST: HoldTarget = HoldTarget::List(FrontStage::ModeSelect);

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn source(name: &str) -> InputSource {
    InputSource { device: PAD, control: PhysicalControl::GamepadButton(name.into()) }
}

fn started(now: Instant) -> FrontHold {
    let mut hold = FrontHold::default();
    hold.start(LIST, FrontInput::Down, source("Axis1-"), now);
    hold
}

fn poll(hold: &mut FrontHold, active: bool, held: bool, now: Instant) -> Option<FrontInput> {
    hold.poll(|_| active, |_| held, now, DELAY, INTERVAL).map(|(_, input)| input)
}

#[test]
fn a_held_input_repeats_after_the_delay_at_the_interval() {
    let start = Instant::now();
    let mut hold = started(start);
    assert_eq!(poll(&mut hold, true, true, start + ms(179)), None);
    assert_eq!(poll(&mut hold, true, true, start + ms(180)), Some(FrontInput::Down));
    assert_eq!(poll(&mut hold, true, true, start + ms(239)), None);
    assert_eq!(poll(&mut hold, true, true, start + ms(240)), Some(FrontInput::Down));
}

#[test]
fn releasing_or_leaving_ends_the_hold_for_good() {
    for (active, held) in [(true, false), (false, true)] {
        let start = Instant::now();
        let mut hold = started(start);
        assert_eq!(poll(&mut hold, active, held, start + ms(180)), None);
        // 押し直すまで、戻ってきても動かない。
        assert_eq!(poll(&mut hold, true, true, start + ms(1000)), None);
    }
}

/// 実際の入力経路。1プロセスに winit のイベントループは1つだけなので、1本にまとめる。
/// Linux では `xvfb-run` の下で実行する。
#[test]
#[ignore = "creates a Winit event loop; run alone with --ignored"]
fn front_screens_repeat_held_inputs_and_exit_on_a_held_even_key() {
    #[cfg(windows)]
    use winit::platform::windows::EventLoopBuilderExtWindows;
    #[cfg(target_os = "linux")]
    use winit::platform::x11::EventLoopBuilderExtX11;

    let event_loop =
        EventLoop::<AppUserEvent>::with_user_event().with_any_thread(true).build().unwrap();
    let data = crate::bootstrap::profile_tests::ProfileTestDir::new();
    let mut boot = data.boot();
    boot.app_config.input.gamepad_enabled = false;
    boot.app_config.select.scroll_duration_low_ms = 200;
    boot.app_config.select.scroll_duration_high_ms = 80;
    boot.profile_config.select.exit_hold_ms = 500;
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

    let pad = |app: &mut WinitApp, name: &str, pressed| {
        // bounce filter を通すため、時刻を進める。
        std::thread::sleep(ms(30));
        app.route_gamepad_button_event(&GamepadButtonEvent {
            name: name.into(),
            device_id: PAD,
            pressed,
            timestamp: DeviceTimestamp::MonotonicNs(
                bmz_gameplay::input::backend::monotonic_timestamp_ns(),
            ),
            synthesized_analog_axis: false,
        });
    };
    let key = |app: &mut WinitApp, code, state, repeat| {
        app.dispatch_keyboard(
            &Stroke {
                physical_key: PhysicalKey::Code(code),
                state,
                repeat,
                native: false,
                text: None,
                timestamp: DeviceTimestamp::MonotonicNs(1),
            },
            false,
            false,
            None,
        );
    };
    let mode_select = |app: &mut WinitApp| {
        app.front.show_mode_select();
        app.select.select_exit_requested = false;
    };
    // 始まるまでの時間が過ぎたあとのフレームを1つ進める。
    let later = |app: &mut WinitApp, millis| app.advance_front_hold(Instant::now() + ms(millis));

    // デジタルの皿・矢印キー・キーボードの皿: 押している間だけ繰り返す。
    mode_select(&mut app);
    pad(&mut app, "Axis1-", true);
    let first = app.front.cursor();
    assert_ne!(first, 0);
    later(&mut app, 100);
    assert_eq!(app.front.cursor(), first, "開始前は動かない");
    later(&mut app, 200);
    let second = app.front.cursor();
    assert_ne!(second, first, "皿の長押し");
    pad(&mut app, "Axis1-", false);
    later(&mut app, 1000);
    assert_eq!(app.front.cursor(), second, "離したら止まる");

    for code in [KeyCode::ArrowDown, KeyCode::ControlLeft] {
        mode_select(&mut app);
        key(&mut app, code, ElementState::Pressed, false);
        let first = app.front.cursor();
        assert_ne!(first, 0);
        key(&mut app, code, ElementState::Pressed, true);
        assert_eq!(app.front.cursor(), first, "OS の repeat では動かさない");
        later(&mut app, 200);
        assert_ne!(app.front.cursor(), first, "{code:?} の長押し");
        let moved = app.front.cursor();
        key(&mut app, code, ElementState::Released, false);
        later(&mut app, 1000);
        assert_eq!(app.front.cursor(), moved, "離したら止まる");
    }

    // 離した通知が無くても、物理的に離れていれば止まる。
    mode_select(&mut app);
    pad(&mut app, "Axis1-", true);
    let held_at = app.front.cursor();
    app.resync_gamepad_pressed_controls(&[]);
    later(&mut app, 200);
    assert_eq!(app.front.cursor(), held_at);

    // 画面が変わった・クイックメニューを開いた・フォーカスを失ったら止まる。
    mode_select(&mut app);
    pad(&mut app, "Axis1-", true);
    app.front.show_plugin_select(None);
    app.front.show_mode_select();
    app.front.show_settings();
    later(&mut app, 200);
    mode_select(&mut app);
    later(&mut app, 1000);
    assert_eq!(app.front.cursor(), 0, "画面が変わった");
    pad(&mut app, "Axis1-", false);

    pad(&mut app, "Axis1-", true);
    let held_at = app.front.cursor();
    app.on_system_button_tap(SystemButtonScreen::ModeSelect);
    assert!(app.ui.quick_menu.is_open());
    later(&mut app, 200);
    app.close_quick_menu(false);
    later(&mut app, 1000);
    assert_eq!(app.front.cursor(), held_at, "クイックメニューを開いた");
    pad(&mut app, "Axis1-", false);

    mode_select(&mut app);
    pad(&mut app, "Axis1-", true);
    let held_at = app.front.cursor();
    app.ui.focused = false;
    app.boot.app_config.input.accept_unfocused_input = false;
    later(&mut app, 200);
    app.ui.focused = true;
    later(&mut app, 1000);
    assert_eq!(app.front.cursor(), held_at, "フォーカスを失った");
    pad(&mut app, "Axis1-", false);

    // クイックメニューのコントローラー長押し。
    mode_select(&mut app);
    app.on_system_button_tap(SystemButtonScreen::ModeSelect);
    let cursor = |app: &WinitApp| app.ui.quick_menu.menu.as_ref().unwrap().cursor();
    pad(&mut app, "Axis1-", true);
    let first = cursor(&app);
    later(&mut app, 200);
    assert_ne!(cursor(&app), first, "クイックメニューの長押し");
    pad(&mut app, "Axis1-", false);
    app.close_quick_menu(false);

    // コントローラーの偶数鍵: 短く離すと戻る。
    mode_select(&mut app);
    app.front.show_plugin_select(None);
    pad(&mut app, "Button2", true);
    assert_eq!(app.front.stage(), Some(FrontStage::ModeSelect), "一覧では押した時に戻る");
    pad(&mut app, "Button2", false);

    app.front = FrontMenuRuntime::starting_at_title(true);
    app.front.show_mode_select();
    pad(&mut app, "Button2", true);
    assert_eq!(app.front.stage(), Some(FrontStage::ModeSelect), "押しただけでは戻らない");
    assert!(app.front_exit_hold_panel().is_some(), "進み具合を出す");
    pad(&mut app, "Button2", false);
    assert_eq!(app.front.stage(), Some(FrontStage::Title), "短く離すと戻る");
    assert!(!app.select.select_exit_requested);

    // 長押しで終了し、離しても戻らない。
    mode_select(&mut app);
    pad(&mut app, "Button4", true);
    std::thread::sleep(ms(520));
    app.tick_front_black_hold();
    assert!(app.select.select_exit_requested, "長押しで終了");
    pad(&mut app, "Button4", false);
    assert_eq!(app.front.stage(), Some(FrontStage::ModeSelect));

    // 離した通知が無いときは終了しない。
    mode_select(&mut app);
    pad(&mut app, "Button6", true);
    app.resync_gamepad_pressed_controls(&[]);
    std::thread::sleep(ms(520));
    app.tick_front_black_hold();
    assert!(!app.select.select_exit_requested);
    assert!(app.front_exit_hold_panel().is_none());

    // キーボードの偶数鍵も、短く離すと戻る。
    mode_select(&mut app);
    key(&mut app, KeyCode::KeyS, ElementState::Pressed, false);
    key(&mut app, KeyCode::KeyS, ElementState::Released, false);
    assert_eq!(app.front.stage(), Some(FrontStage::Title));

    // 時間が0なら、押した時に戻る。
    mode_select(&mut app);
    app.boot.profile_config.select.exit_hold_ms = 0;
    pad(&mut app, "Button2", true);
    assert_eq!(app.front.stage(), Some(FrontStage::Title));
    pad(&mut app, "Button2", false);
}
