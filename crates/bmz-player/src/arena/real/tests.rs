//! 「使っていないときは何も動かない」と、開く・閉じるの確かめ。
//! サーバーはテスト内の loopback の偽物だけ。BMS-IR の本番には接続しない。

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{WebSocketStream, accept_async};

use super::*;

const WAIT: Duration = Duration::from_secs(5);
type Server = WebSocketStream<tokio::net::TcpStream>;

fn test_hello() -> Hello {
    bmz_bmsir_arena::build_hello(ArenaLogin {
        account_id: "4242",
        game_token: "secret-token",
        ruleset_profile: RulesetProfile::Lr2,
        build_hash: "test",
        body_version: "0.0.0",
    })
    .unwrap()
}

async fn bind() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/new/arena/ws/client", listener.local_addr().unwrap());
    (listener, url)
}

async fn recv(server: &mut Server) -> Value {
    loop {
        let message = tokio::time::timeout(WAIT, server.next())
            .await
            .expect("timed out waiting for a client message")
            .expect("client closed")
            .expect("socket error");
        if let Message::Text(text) = message {
            return serde_json::from_str(&text).unwrap();
        }
    }
}

async fn accept_and_welcome(listener: &TcpListener) -> (Server, Value) {
    let (stream, _) = tokio::time::timeout(WAIT, listener.accept()).await.unwrap().unwrap();
    let mut server = accept_async(stream).await.unwrap();
    let hello = recv(&mut server).await;
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
    server
        .send(Message::Text(
            json!({"type":"hello_ok","protocol":8,"server_protocol":8,"session_id":"s",
                   "client_flavor":"bmz-player","ruleset_profile":"lr2","heartbeat_seconds":10,
                   "active_match_id":"","server_time":now})
            .to_string(),
        ))
        .await
        .unwrap();
    (server, hello)
}

fn scratch_root(name: &str) -> std::path::PathBuf {
    let root =
        std::env::temp_dir().join(format!("bmz-bmsir-arena-slot-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    root
}

#[tokio::test(flavor = "current_thread")]
async fn a_closed_slot_creates_nothing_and_never_connects() {
    let (listener, _url) = bind().await;
    let mut slot = ArenaSlot::default();
    // Everything the app does while Arena is closed.
    slot.set_screen(ArenaScreen::Play);
    slot.set_screen(ArenaScreen::Result);
    slot.reconnect();
    slot.close_if_stale("p", RuleMode::Lr2Oraja);
    slot.close();
    slot.shutdown();
    assert!(!slot.is_open());
    assert!(slot.running.is_none(), "no controller means no thread, runtime or socket");
    assert!(slot.panel().is_none());
    assert!(slot.last_error().is_none());
    let accepted = tokio::time::timeout(Duration::from_millis(300), listener.accept()).await;
    assert!(accepted.is_err(), "a closed slot must not connect");
}

#[test]
fn open_without_a_login_or_with_dx_creates_no_thread() {
    let root = scratch_root("nologin");
    let mut slot = ArenaSlot::default();
    assert_eq!(slot.open(&root, "p", RuleMode::Lr2Oraja), Err(OpenError::NoCredentials));
    assert!(slot.running.is_none());
    assert_eq!(slot.last_error(), Some(&OpenError::NoCredentials));
    assert_eq!(slot.open(&root, "p", RuleMode::Dx), Err(OpenError::UnsupportedRule));
    assert!(slot.running.is_none());
    assert_eq!(slot.last_error(), Some(&OpenError::UnsupportedRule));
    slot.close();
    assert!(slot.last_error().is_none());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_url_outside_bms_ir_is_refused_before_any_thread_starts() {
    let mut slot = ArenaSlot::default();
    let result = slot.start(
        "wss://attacker.com/new/arena/ws/client".into(),
        test_hello(),
        "p",
        RuleMode::Lr2Oraja,
    );
    assert_eq!(result, Err(OpenError::EndpointRefused));
    assert!(slot.running.is_none());
}

#[test]
fn rule_modes_map_to_the_arena_rulesets() {
    assert_eq!(ruleset_profile(RuleMode::Lr2Oraja), Some(RulesetProfile::Lr2));
    assert_eq!(ruleset_profile(RuleMode::Beatoraja), Some(RulesetProfile::Oraja));
    assert_eq!(ruleset_profile(RuleMode::Dx), None);
    assert_eq!(ruleset_profile(RuleMode::NantokaMania), None);
}

#[tokio::test(flavor = "current_thread")]
async fn open_connects_with_the_remembered_screen_and_close_stops_everything() {
    let (listener, url) = bind().await;
    let mut slot = ArenaSlot::default();
    // Remembered while closed, then used for the first `state`.
    slot.set_screen(ArenaScreen::Result);
    slot.start(url, test_hello(), "p", RuleMode::Lr2Oraja).unwrap();
    assert!(slot.is_open());
    let handle = slot.running.as_ref().unwrap().controller.handle();
    assert!(handle.is_alive());

    let (mut server, hello) = accept_and_welcome(&listener).await;
    assert_eq!(hello["type"], "hello");
    assert_eq!(hello["player_id"], 4242);
    assert_ne!(hello["passmd5"], "secret-token", "the token is never sent");
    let state = loop {
        let message = recv(&mut server).await;
        if message["type"] == "state" {
            break message;
        }
    };
    assert_eq!(state["state"], "result");

    slot.set_screen(ArenaScreen::Select);
    loop {
        let message = recv(&mut server).await;
        if message["type"] == "state" {
            assert_eq!(message["state"], "select");
            break;
        }
    }

    slot.close();
    assert!(!slot.is_open());
    // The thread ends (its command channel closes) and the socket is closed.
    let deadline = tokio::time::Instant::now() + WAIT;
    while handle.is_alive() {
        assert!(tokio::time::Instant::now() < deadline, "the Arena thread did not stop");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let end = tokio::time::timeout(WAIT, async {
        loop {
            match server.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
                Some(Ok(_)) => {}
            }
        }
    })
    .await;
    assert!(end.is_ok(), "the socket was not closed");
    // And nothing reconnects afterwards.
    let again = tokio::time::timeout(Duration::from_millis(700), listener.accept()).await;
    assert!(again.is_err(), "Arena reconnected after it was closed");
}

#[tokio::test(flavor = "current_thread")]
async fn another_profile_or_rule_closes_an_open_slot() {
    let (_listener, url) = bind().await;
    let mut slot = ArenaSlot::default();
    slot.start(url.clone(), test_hello(), "p", RuleMode::Lr2Oraja).unwrap();
    slot.close_if_stale("p", RuleMode::Lr2Oraja);
    assert!(slot.is_open(), "the same profile and rule keep it open");
    slot.close_if_stale("p", RuleMode::Beatoraja);
    assert!(!slot.is_open(), "a rule change closes it");
    slot.start(url, test_hello(), "p", RuleMode::Lr2Oraja).unwrap();
    slot.close_if_stale("other", RuleMode::Lr2Oraja);
    assert!(!slot.is_open(), "a profile change closes it");
}

#[tokio::test(flavor = "current_thread")]
async fn shutdown_waits_for_the_thread() {
    let (_listener, url) = bind().await;
    let mut slot = ArenaSlot::default();
    slot.start(url, test_hello(), "p", RuleMode::Lr2Oraja).unwrap();
    let handle = slot.running.as_ref().unwrap().controller.handle();
    slot.shutdown();
    assert!(!slot.is_open());
    assert!(!handle.is_alive());
}

#[test]
fn a_closed_slot_does_not_even_look_at_the_select_cursor() {
    let mut slot = ArenaSlot::default();
    let mut looked = false;
    slot.sync_select(Path::new("/nonexistent/library.db"), || {
        looked = true;
        Some("0".repeat(32))
    });
    assert!(!looked, "the closed slot must not evaluate the cursor");
    assert!(slot.handle().is_none());
}

#[tokio::test(flavor = "current_thread")]
async fn an_open_slot_passes_the_cursor_chart_to_arena_once() {
    let (listener, url) = bind().await;
    let mut slot = ArenaSlot::default();
    slot.start(url, test_hello(), "p", RuleMode::Lr2Oraja).unwrap();
    let (_server, _) = accept_and_welcome(&listener).await;
    let md5 = "0123456789abcdef0123456789abcdef".to_owned();
    let mut calls = 0;
    for _ in 0..3 {
        slot.sync_select(Path::new("/nonexistent/library.db"), || {
            calls += 1;
            Some(md5.clone())
        });
    }
    assert_eq!(calls, 3);
    let handle = slot.handle().unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    while handle.panel().selected_chart_md5.as_deref() != Some(md5.as_str()) {
        assert!(tokio::time::Instant::now() < deadline, "the cursor chart was not handed over");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    slot.close();
}

#[test]
fn entering_arena_mode_without_a_login_or_with_dx_stays_closed_and_names_the_reason() {
    const { assert!(crate::arena::MODE_AVAILABLE) };
    let root = scratch_root("enter-mode");
    let mut slot = ArenaSlot::default();
    // Not chosen yet: nothing exists.
    assert!(!slot.is_open());
    assert!(slot.running.is_none());
    assert_eq!(slot.enter_mode(&root, "p", RuleMode::Lr2Oraja), Err("arena-status-no-credentials"));
    assert!(slot.running.is_none(), "no login: no thread, so the mode select stays");
    assert_eq!(slot.enter_mode(&root, "p", RuleMode::Dx), Err("arena-status-unsupported-rule"));
    assert!(slot.running.is_none());
    std::fs::remove_dir_all(root).unwrap();
}
