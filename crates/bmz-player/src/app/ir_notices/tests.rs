use super::*;
use crate::i18n::AppLocale;
use crate::ir::bms_ir::test_server::{Reply as ServerReply, spawn_server};

fn key(base_url: &str) -> AccountKey {
    AccountKey { base_url: base_url.into(), account_id: "42".into(), last_login_at: Some(1) }
}

fn identity() -> RianTableIdentity {
    let mut config = crate::config::profile_config::IrConfig {
        primary_provider: "bms-ir".into(),
        ..Default::default()
    };
    config.providers[0].provider_key = "bms-ir".into();
    config.providers[0].account_id = "42".into();
    config.providers[0].enabled = true;
    AccountKey::from_ir_config(&config).unwrap().0
}

fn notice(id: &str) -> Notice {
    Notice {
        id: id.into(),
        rival_name: "rival".into(),
        title: "song".into(),
        values: NoticeValues::Score { mine: 1, theirs: 2 },
    }
}

fn fetched(fetch: NoticeFetch) -> Reply {
    Reply::Fetched { after: Some(Value::from("c0")), fetch }
}

#[tokio::test]
async fn server_without_the_capability_receives_only_the_login() {
    for login in
        [r#"{"ok":true,"player_id":42}"#, r#"{"ok":true,"capabilities":{"notices":false}}"#]
    {
        let (url, requests) =
            spawn_server(vec![ServerReply { status: "200 OK", headers: &[], body: login }]);
        let data = crate::bootstrap::profile_tests::ProfileTestDir::new();
        let root = data.boot().profile_paths.root_dir.clone();
        let key = key(&url);
        let mut runtime = IrNoticeRuntime::default();
        runtime.sync_account(&key);

        let client = BmsIrClient::for_test(&url).unwrap();
        let reply =
            request_with(client, &identity(), &key, &root, "token", runtime.cursor.clone()).await;
        assert_eq!(runtime.finish(reply, Instant::now()), None);

        assert!(requests.recv().unwrap().starts_with("POST /api/bmz-player/v1/login "));
        assert!(requests.try_recv().is_err());
        // このアカウントでは、もう聞かない。
        assert!(!runtime.due(Instant::now() + MAX_INTERVAL));
    }
}

#[tokio::test]
async fn saved_cursor_is_sent_as_after() {
    let (url, requests) = spawn_server(vec![
        ServerReply {
            status: "200 OK",
            headers: &[],
            body: r#"{"ok":true,"capabilities":{"notices":true}}"#,
        },
        ServerReply {
            status: "200 OK",
            headers: &[],
            body: r#"{"ok":true,"notices":[],"cursor":"c2","has_more":false}"#,
        },
    ]);
    let data = crate::bootstrap::profile_tests::ProfileTestDir::new();
    let root = data.boot().profile_paths.root_dir.clone();
    let identity = identity();
    crate::ir::notice_cursor::save(&root, identity.source_prefix(), &Value::from("c1")).unwrap();

    let client = BmsIrClient::for_test(&url).unwrap();
    let reply = request_with(client, &identity, &key(&url), &root, "token", Cursor::Unread).await;
    let mut runtime = IrNoticeRuntime::default();

    assert_eq!(runtime.finish(reply, Instant::now()), Some(CursorWrite::Save(Value::from("c2"))));
    requests.recv().unwrap();
    assert!(requests.recv().unwrap().contains(r#""after":"c1""#));
}

#[test]
fn the_same_notice_is_queued_once() {
    let mut runtime = IrNoticeRuntime::default();
    let now = Instant::now();
    let fetch = NoticeFetch {
        notices: vec![notice("1"), notice("1"), notice("2")],
        cursor: Some(Value::from("c1")),
        ..Default::default()
    };
    runtime.finish(fetched(fetch.clone()), now);
    runtime.finish(fetched(fetch), now);
    assert_eq!(runtime.queue.len(), 2);
    assert_eq!(runtime.cursor, Cursor::Known(Some(Value::from("c1"))));
}

#[test]
fn errors_change_the_next_request() {
    let now = Instant::now();
    let finish = |error: NoticeError| {
        let mut runtime = IrNoticeRuntime::default();
        let write =
            runtime.finish(fetched(NoticeFetch { error: Some(error), ..Default::default() }), now);
        (runtime, write)
    };

    let (runtime, write) = finish(NoticeError::InvalidCursor);
    assert_eq!(write, Some(CursorWrite::Remove));
    assert_eq!(runtime.cursor, Cursor::Known(None));
    assert!(runtime.due(now + DEFAULT_INTERVAL));

    let (mut runtime, write) = finish(NoticeError::Request(SiteSettingsError::SignIn));
    assert_eq!(write, None);
    assert!(!runtime.due(now + MAX_RETRY_AFTER));
    // ログインし直すと、また聞く。
    runtime.account = Some(key("https://example.invalid"));
    let relogin = AccountKey { last_login_at: Some(2), ..key("https://example.invalid") };
    assert!(!runtime.sync_account(&relogin));
    assert!(runtime.due(now));

    let (runtime, _) = finish(NoticeError::Request(SiteSettingsError::RateLimited {
        retry_after_seconds: Some(900),
    }));
    assert!(!runtime.due(now + Duration::from_secs(899)));
    assert!(runtime.due(now + Duration::from_secs(900)));

    let (runtime, _) = finish(NoticeError::Request(SiteSettingsError::Busy));
    assert_eq!(runtime.cursor, Cursor::Known(Some(Value::from("c0"))));
    assert!(runtime.due(now + DEFAULT_INTERVAL));
}

#[test]
fn server_interval_is_kept_within_bounds() {
    let now = Instant::now();
    for (seconds, expected) in [(1, MIN_INTERVAL), (600, Duration::from_secs(600))] {
        let mut runtime = IrNoticeRuntime::default();
        runtime.finish(
            fetched(NoticeFetch { poll_after_seconds: Some(seconds), ..Default::default() }),
            now,
        );
        assert!(!runtime.due(now + expected - Duration::from_secs(1)));
        assert!(runtime.due(now + expected));
    }
}

#[test]
fn changing_the_account_drops_the_queue_and_cursor() {
    let mut runtime = IrNoticeRuntime::default();
    assert!(!runtime.sync_account(&key("https://a.invalid")));
    runtime.queue.push(notice("1"));
    runtime.cursor = Cursor::Known(Some(Value::from("c")));

    assert!(runtime.sync_account(&key("https://b.invalid")));
    assert!(runtime.queue.is_empty());
    assert_eq!(runtime.cursor, Cursor::Unread);
}

#[test]
fn many_notices_are_summarized() {
    let notices: Vec<_> = (0..5).map(|i| notice(&i.to_string())).collect();
    let message = notices_message(&notices, Localizer::new(AppLocale::Ja));
    let lines: Vec<_> = message.lines().collect();
    assert_eq!(lines.len(), 5, "{message}");
    assert!(lines[4].contains('2'), "{message}");
}
