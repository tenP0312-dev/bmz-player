use serde_json::json;

use super::*;
use crate::ir::bms_ir::test_server::{Reply as ServerReply, spawn_server};
use crate::ir::rian_ir::{RianTable, RianTableResource};

fn key() -> AccountKey {
    AccountKey {
        base_url: "https://recommend.invalid".into(),
        account_id: "42".into(),
        last_login_at: Some(1),
    }
}

fn resource(source: &str) -> RianTableResource {
    RianTableResource {
        id: "0".into(),
        source: Some(source.into()),
        attributes: RianTable {
            name: "table".into(),
            symbol: String::new(),
            folders: Vec::new(),
            courses: Vec::new(),
        },
    }
}

fn response(pending: &[&str], sources: &[&str], version: &str) -> RecommendTables {
    RecommendTables {
        data: sources.iter().map(|source| resource(source)).collect(),
        applied: true,
        settings_version: Some(Value::from(version)),
        pending: pending.iter().map(|source| source.to_string()).collect(),
        timing: RefreshTiming::default(),
    }
}

fn reply(result: Result<RecommendTables, RecommendError>) -> Reply {
    Reply { folders: Some((true, true)), only: vec![LAMP_SOURCE], result: Some(result) }
}

fn seconds(start: Instant, seconds: u64) -> Instant {
    start + Duration::from_secs(seconds)
}

#[test]
fn another_score_restarts_the_wait() {
    let start = Instant::now();
    let mut state = RecommendRefresh::default();
    state.sync_account(&key(), None);

    state.observe(Some((1, start)));
    assert!(state.take_due(seconds(start, 19)).is_none());
    state.observe(Some((2, seconds(start, 19))));
    assert!(state.take_due(seconds(start, 20)).is_none());
    assert!(state.take_due(seconds(start, 39)).is_some());
    // 同じ受け付けでは2回聞かない。
    state.observe(Some((2, seconds(start, 19))));
    assert!(state.take_due(seconds(start, 300)).is_none());
}

#[test]
fn requests_keep_the_minimum_interval_and_pending_is_retried_once() {
    let start = Instant::now();
    let mut state = RecommendRefresh::default();
    state.sync_account(&key(), None);
    state.observe(Some((1, start)));
    let due = state.take_due(seconds(start, 20)).unwrap();
    state.finish(reply(Ok(response(&[LAMP_SOURCE], &[], "v1"))), due, seconds(start, 20));

    // 40秒後の予定だが、間隔は最短60秒。
    assert!(state.take_due(seconds(start, 79)).is_none());
    let due = state.take_due(seconds(start, 80)).unwrap();
    assert!(due.retry);
    state.finish(reply(Ok(response(&[LAMP_SOURCE], &[], "v1"))), due, seconds(start, 80));
    assert!(state.take_due(seconds(start, 900)).is_none());
}

#[test]
fn rating_is_added_once_per_interval() {
    let start = Instant::now();
    let mut state = RecommendRefresh::default();
    assert!(state.rating_allowed(start));
    let due = Due { at: start, retry: false };
    let mut with_rating = reply(Ok(response(&[], &[], "v1")));
    with_rating.only.push(RATING_SOURCE);
    state.finish(with_rating, due, start);
    assert!(!state.rating_allowed(seconds(start, 599)));
    assert!(state.rating_allowed(seconds(start, 600)));

    // LAMP が OFF なら、間隔が明けてから聞く。
    state.folders = Some((false, true));
    state.finish(Reply { folders: None, only: Vec::new(), result: None }, due, seconds(start, 30));
    assert!(state.take_due(seconds(start, 599)).is_none());
    assert!(state.take_due(seconds(start, 600)).is_some());
}

#[test]
fn failures_stop_or_delay_the_next_request() {
    let start = Instant::now();
    let due = Due { at: start, retry: false };
    let failed = |error| {
        let mut state = RecommendRefresh::default();
        state.sync_account(&key(), None);
        state.finish(reply(Err(error)), due, start);
        state
    };

    let mut state = failed(RecommendError::Stop);
    state.observe(Some((1, start)));
    assert!(state.take_due(seconds(start, 100_000)).is_none());
    // アカウントを切り替えても、この起動の間はやめたまま。
    state.sync_account(&AccountKey { last_login_at: Some(2), ..key() }, None);
    assert!(state.stopped);

    let mut state = failed(RecommendError::Request(SiteSettingsError::RateLimited {
        retry_after_seconds: Some(120),
    }));
    assert!(state.take_due(seconds(start, 119)).is_none());
    assert!(state.take_due(seconds(start, 120)).is_some());

    let mut state = failed(RecommendError::Request(SiteSettingsError::SignIn));
    state.observe(Some((1, start)));
    assert!(state.take_due(seconds(start, 1000)).is_none());

    let mut state = failed(RecommendError::Request(SiteSettingsError::Busy));
    assert!(state.take_due(seconds(start, 1000)).is_none());
}

#[test]
fn changed_settings_version_fetches_everything() {
    let start = Instant::now();
    let due = Due { at: start, retry: false };
    let mut state = RecommendRefresh::default();
    state.full_fetched(Some(Value::from("v1")));

    let action = state.finish(reply(Ok(response(&[], &[], "v1"))), due, start);
    assert!(matches!(action, Action::Replace { .. }));
    let action = state.finish(reply(Ok(response(&[], &[], "v2"))), due, start);
    assert!(matches!(action, Action::FetchAll));
    assert_eq!(state.folders, None);
    assert_eq!(state.settings_version, Some(Value::from("v2")));
}

#[test]
fn pending_source_without_a_table_keeps_the_local_one() {
    let sources = [LAMP_SOURCE, RATING_SOURCE];
    assert_eq!(replaced_sources(&sources, &response(&[], &[], "v")), sources);
    assert_eq!(
        replaced_sources(&sources, &response(&[LAMP_SOURCE], &[], "v")),
        vec![RATING_SOURCE]
    );
    assert_eq!(replaced_sources(&sources, &response(&[LAMP_SOURCE], &[LAMP_SOURCE], "v")), sources);
}

#[test]
fn cancelled_request_stays_due() {
    let start = Instant::now();
    let (_reply_tx, reply) = mpsc::channel();
    let (cancel, mut cancelled) = oneshot::channel();
    let mut state = RecommendRefresh {
        in_flight: Some(InFlight { reply, due: Due { at: start, retry: false }, _cancel: cancel }),
        ..Default::default()
    };
    state.cancel();
    assert_eq!(cancelled.try_recv(), Err(oneshot::error::TryRecvError::Closed));
    assert!(state.take_due(start).is_some());
}

#[tokio::test]
async fn site_settings_decide_which_sources_are_asked() {
    let ok = |body: &'static str| ServerReply { status: "200 OK", headers: &[], body };
    let (url, requests) = spawn_server(vec![ok(
        r#"{"ok":true,"settings":{"folders":{"lamp_irt":false,"rating_recommend":false}}}"#,
    )]);
    let client = BmsIrClient::for_test(&url).unwrap();
    let reply = request_with(client, "42", "token", None, true).await;
    assert_eq!(reply.folders, Some((false, false)));
    assert!(reply.only.is_empty() && reply.result.is_none());
    assert!(requests.recv().unwrap().starts_with("POST /api/bmz-player/v1/settings "));
    assert!(requests.try_recv().is_err());

    let (url, requests) = spawn_server(vec![ok(r#"{"data":[],"settings_applied":true}"#)]);
    let client = BmsIrClient::for_test(&url).unwrap();
    let reply = request_with(client, "42", "token", Some((true, true)), false).await;
    assert_eq!(reply.only, vec![LAMP_SOURCE]);
    let request = requests.recv().unwrap();
    let body: Value = serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(body["only"], json!(["lamp_irt"]));
}
