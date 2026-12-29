use super::*;
use crate::bootstrap::profile_tests::ProfileTestDir;
use crate::ui::{Lr2SkinTarget, SkinProfileAction, SkinProfileGroup};
use bmz_render::scene::{SKIN_PROFILE_GAUGE, SKIN_PROFILE_JUDGE, SkinProfileIrResult};

#[test]
#[ignore = "creates an isolated Winit event loop; run alone (Linux requires X11)"]
fn switching_a_profile_updates_the_select_side_and_only_while_selecting() {
    #[cfg(target_os = "windows")]
    use winit::platform::windows::EventLoopBuilderExtWindows;
    #[cfg(target_os = "linux")]
    use winit::platform::x11::EventLoopBuilderExtX11;

    let mut builder = EventLoop::<AppUserEvent>::with_user_event();
    #[cfg(target_os = "linux")]
    builder.with_x11();
    let event_loop = builder.with_any_thread(true).build().unwrap();
    let data = ProfileTestDir::new();
    let mut boot = data.boot();
    boot.app_config.input.gamepad_enabled = false;
    boot.profile_config.skin.play7 = "data:skins/a/play7.luaskin".into();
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
    app.viewer_waiting = false;
    app.renderer.set_select_skin_context(SkinContext::from_manifest_and_document(
        default_skin_manifest(),
        serde_json::from_str(r#"{"type":5,"bmzSkinProfiles":true}"#).unwrap(),
        [],
    ));
    let target = app.selected_play_skin_target();
    let act = |app: &mut WinitApp, action| app.apply_skin_profile_action(target, action);

    // Profile 1: judge and gauge. Gauge and target were only chosen on the START panel.
    app.select.gauge_option = GaugeTypeConfig::Easy;
    app.select.target_option = TargetOption::RankAaa;
    let rule = app.boot.profile_config.play.rule_mode;
    assert!(act(&mut app, SkinProfileAction::Add("1".into())));
    assert!(act(&mut app, SkinProfileAction::Include(SkinProfileGroup::Judge, true)));
    assert!(act(&mut app, SkinProfileAction::Include(SkinProfileGroup::Gauge, true)));
    // Profile 2.
    assert!(act(&mut app, SkinProfileAction::Add("2".into())));
    assert!(act(&mut app, SkinProfileAction::Include(SkinProfileGroup::Judge, true)));
    assert!(act(&mut app, SkinProfileAction::Include(SkinProfileGroup::Gauge, true)));
    app.select.gauge_option = GaugeTypeConfig::Hard;
    app.select.target_option = TargetOption::Max;
    app.boot.profile_config.play.rule_mode = RuleMode::Dx;
    assert_ne!(rule, RuleMode::Dx);

    let generation = app.play.play_preload_generation;
    assert!(app.cycle_select_skin_profile(1));
    assert_eq!(app.select.gauge_option, GaugeTypeConfig::Easy);
    assert_eq!(app.select.target_option, TargetOption::RankAaa);
    assert_eq!(app.boot.profile_config.play.rule_mode, rule);
    assert_ne!(app.play.play_preload_generation, generation);
    let snapshot = app.select_skin_profiles_snapshot().unwrap();
    let both = SKIN_PROFILE_JUDGE | SKIN_PROFILE_GAUGE;
    assert_eq!((snapshot.active, &snapshot.contents[..]), (Some(0), &[both, both][..]));
    let last = snapshot.last_switch.unwrap();
    assert_eq!((last.changed, last.ir), (both, SkinProfileIrResult::NotIncluded));

    assert!(app.cycle_select_skin_profile(1));
    assert_eq!(app.select.gauge_option, GaugeTypeConfig::Hard);
    assert_eq!(app.select.target_option, TargetOption::Max);
    assert_eq!(app.boot.profile_config.play.rule_mode, RuleMode::Dx);

    // An IR battle fixes the settings.
    app.select.ir_battle.active = true;
    assert!(!app.cycle_select_skin_profile(1));
    assert_eq!(app.select.gauge_option, GaugeTypeConfig::Hard);
    assert_eq!(app.select_skin_profiles_snapshot().unwrap().active, Some(1));
    app.select.ir_battle.active = false;

    // A saved IR that is signed out leaves the current one and says so.
    app.boot.profile_config.ir.primary_provider = "bms-ir".into();
    assert!(act(&mut app, SkinProfileAction::Include(SkinProfileGroup::Ir, true)));
    assert!(app.cycle_select_skin_profile(1));
    app.boot.profile_config.ir.primary_provider.clear();
    assert!(app.cycle_select_skin_profile(1));
    assert_eq!(app.boot.profile_config.ir.primary_provider, "");
    let last = app.select_skin_profiles_snapshot().unwrap().last_switch.unwrap();
    assert_eq!((last.changed, last.ir), (both, SkinProfileIrResult::Unusable));

    // Profiles of another skin do not show this switch.
    let other = Lr2SkinTarget::for_play(&app.boot.profile_config.skin, KeyMode::K14, false);
    app.select.last_skin_profile_switch.as_mut().unwrap().target = other;
    assert_eq!(app.select_skin_profiles_snapshot().unwrap().last_switch, None);
}
