use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;

use bmz_core::lane::KeyMode;
use bmz_nonstop::plan::{MixPlan, MixTrack};

use super::*;

const TOKEN: &str = "secret-token-value";

struct Reply {
    status: &'static str,
    headers: &'static [(&'static str, &'static str)],
    body: String,
}

fn reply(body: &str) -> Reply {
    Reply { status: "200 OK", headers: &[], body: body.to_string() }
}

fn reply_status(status: &'static str, body: &str) -> Reply {
    Reply { status, headers: &[], body: body.to_string() }
}

struct Seen {
    request_line: String,
    headers: String,
    body: Value,
}

fn read_request(stream: &mut TcpStream) -> Seen {
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 4096];
    loop {
        let read = stream.read(&mut buffer).unwrap();
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..read]);
        let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
        let head = String::from_utf8_lossy(&bytes[..end]);
        let length = head
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length").then(|| value.trim().parse().ok())?
            })
            .unwrap_or(0usize);
        if bytes.len() >= end + 4 + length {
            break;
        }
    }
    let text = String::from_utf8(bytes).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let (request_line, headers) = head.split_once("\r\n").unwrap_or((head, ""));
    Seen {
        request_line: request_line.to_string(),
        headers: headers.to_string(),
        body: serde_json::from_str(body).unwrap_or(Value::Null),
    }
}

/// 返事を順に返す偽のサーバー。受け取った内容を `Receiver` で返す。
fn fake_server(replies: Vec<Reply>) -> (String, mpsc::Receiver<Seen>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        for reply in replies {
            let Ok((mut stream, _)) = listener.accept() else { return };
            let seen = read_request(&mut stream);
            let _ = sender.send(seen);
            let extra: String =
                reply.headers.iter().map(|(n, v)| format!("{n}: {v}\r\n")).collect();
            let _ = write!(
                stream,
                "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n{}",
                reply.status,
                reply.body.len(),
                extra,
                reply.body
            );
        }
    });
    (format!("http://{address}"), receiver)
}

fn client(base: &str) -> NonstopIrClient {
    NonstopIrClient::with_options(base, "1.2.3", Duration::from_secs(3)).unwrap()
}

fn logged_in(base: &str) -> NonstopIrClient {
    client(base).with_auth(NonstopIrAuth::new("123", TOKEN).unwrap())
}

fn sha(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}

fn plan() -> MixPlan {
    let mut plan = MixPlan::new("local", KeyMode::K7);
    plan.name = "Mix".into();
    for n in 1..=2u8 {
        plan.tracks.push(MixTrack::new(sha(n)));
    }
    plan
}

fn score(identity: &str) -> ScoreSubmission {
    ScoreSubmission {
        id: "set1".into(),
        revision: 2,
        identity: identity.into(),
        notes: 300,
        ex_score: 500,
        clear: 5,
        gauge: 2,
        bad_poor: 7,
        max_combo: 250,
        tracks: vec![
            TrackScore { sha256: sha(1), notes: 100, judges: [60, 20, 10, 5, 3, 2], unreached: 0 },
            TrackScore {
                sha256: sha(2),
                notes: 200,
                judges: [100, 60, 20, 10, 6, 4],
                unreached: 0,
            },
        ],
    }
}

fn block_on<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(future)
}

#[test]
fn every_request_names_the_client_and_targets_the_endpoint() {
    let (base, seen) = fake_server(vec![reply(r#"{"ok":true,"total":0,"sets":[]}"#)]);
    let page = block_on(client(&base).list(&ListQuery {
        query: "q".into(),
        page_size: 500,
        ..ListQuery::default()
    }))
    .unwrap();
    assert_eq!(page.total, 0);
    let seen = seen.recv().unwrap();
    assert_eq!(seen.request_line, "POST /new/api/oraja/nonstop_mix.json HTTP/1.1");
    assert!(
        seen.headers.to_ascii_lowercase().contains("user-agent: bmz-player-bmsir/1.2.3"),
        "{}",
        seen.headers
    );
    assert_eq!(seen.body["action"], "list");
    assert_eq!(seen.body["client_version"], "1.2.3");
    assert_eq!(seen.body["sort"], "new");
    assert_eq!(seen.body["page_size"], 50);
    assert!(seen.body.get("game_token").is_none());
}

#[test]
fn the_default_version_has_no_spaces_and_fits_the_limit() {
    let v = client_version();
    assert!(!v.is_empty() && v.len() <= 64 && !v.contains(char::is_whitespace));
    assert_eq!(user_agent(&v), format!("BMZ-Player-BMSIR/{v}"));
    assert_eq!(normalize_client_version(&format!("a b{}", "c".repeat(100))).len(), 64);
    assert!(!normalize_client_version("a b").contains(' '));
}

#[test]
fn list_parses_sets_and_sends_credentials_only_when_logged_in() {
    let body = r#"{"ok":true,"total":7,"sets":[{"id":"abc","revision":2,"name":"N","author_name":"A",
        "description":"d","mode":"beat-7k","track_count":2,"duration_ms":900000,"plays":41,
        "updated_at":1760000000000,"own":true,"genres":["HOUSE"],
        "tracks":[{"sha256":"aa","md5":"bb","title":"T","artist":"X"}]}]}"#;
    let (base, seen) = fake_server(vec![reply(body)]);
    let page = block_on(logged_in(&base).list(&ListQuery {
        sort: ListSort::Popular,
        mode: "beat-7k".into(),
        page: 1,
        page_size: 20,
        ..ListQuery::default()
    }))
    .unwrap();
    assert_eq!(page.total, 7);
    let set = &page.sets[0];
    assert_eq!((set.id.as_str(), set.revision, set.track_count, set.plays), ("abc", 2, 2, 41));
    assert!(set.own);
    assert_eq!(set.tracks[0].title, "T");
    let seen = seen.recv().unwrap();
    assert_eq!(seen.body["sort"], "popular");
    assert_eq!(seen.body["mode"], "beat-7k");
    assert_eq!(seen.body["page"], 1);
    assert_eq!(seen.body["player_id"], 123);
    assert_eq!(seen.body["game_token"], TOKEN);
}

#[test]
fn mine_needs_a_login_and_sends_nothing_without_one() {
    let (base, seen) = fake_server(vec![]);
    let error =
        block_on(client(&base).list(&ListQuery { sort: ListSort::Mine, ..Default::default() }))
            .unwrap_err();
    assert_eq!(error, NonstopIrError::LoginRequired);
    assert!(seen.try_recv().is_err());
}

#[test]
fn write_actions_need_a_login_and_send_nothing_without_one() {
    let (base, seen) = fake_server(vec![]);
    let recipe = IrRecipe::from_plan(&plan()).unwrap();
    let c = client(&base);
    assert_eq!(
        block_on(c.publish(&recipe, 1000, None)).unwrap_err(),
        NonstopIrError::LoginRequired
    );
    assert_eq!(block_on(c.unpublish("x")).unwrap_err(), NonstopIrError::LoginRequired);
    assert_eq!(
        block_on(c.submit_score(&score(&recipe.identity()))).unwrap_err(),
        NonstopIrError::LoginRequired
    );
    assert!(seen.try_recv().is_err());
    assert!(NonstopIrAuth::new("0", TOKEN).is_err());
    assert!(NonstopIrAuth::new("abc", TOKEN).is_err());
    assert!(NonstopIrAuth::new("1", "  ").is_err());
}

#[test]
fn get_returns_the_recipe_and_flags() {
    let recipe = IrRecipe::from_plan(&plan()).unwrap();
    let body = json!({"ok": true, "set": {"id": "abc", "revision": 3, "author_name": "Au",
        "own": false, "recipe": recipe.to_value()}})
    .to_string();
    let (base, seen) = fake_server(vec![reply(&body)]);
    let set = block_on(client(&base).get("abc")).unwrap();
    assert_eq!((set.id.as_str(), set.revision, set.own), ("abc", 3, false));
    assert_eq!(set.author_name, "Au");
    assert_eq!(set.recipe.identity(), recipe.identity());
    assert_eq!(seen.recv().unwrap().body["id"], "abc");
}

#[test]
fn get_refuses_a_broken_recipe() {
    let (base, _seen) = fake_server(vec![reply(
        r#"{"ok":true,"set":{"id":"a","revision":1,"recipe":{"format":"nope","version":1}}}"#,
    )]);
    assert!(matches!(
        block_on(client(&base).get("a")).unwrap_err(),
        NonstopIrError::BadResponse(_)
    ));
}

#[test]
fn publish_sends_the_recipe_identity_and_optional_id() {
    let recipe = IrRecipe::from_plan(&plan()).unwrap();
    let (base, seen) = fake_server(vec![
        reply(r#"{"ok":true,"id":"abc","revision":1}"#),
        reply(r#"{"ok":true,"id":"abc","revision":2}"#),
    ]);
    let c = logged_in(&base);
    let first = block_on(c.publish(&recipe, 123_456, None)).unwrap();
    assert_eq!(first, Published { id: "abc".into(), revision: 1 });
    let second = block_on(c.publish(&recipe, 123_456, Some("abc"))).unwrap();
    assert_eq!(second.revision, 2);
    let first_seen = seen.recv().unwrap();
    assert_eq!(first_seen.body["action"], "publish");
    assert_eq!(first_seen.body["identity"], recipe.identity());
    assert_eq!(first_seen.body["duration_ms"], 123_456);
    assert_eq!(first_seen.body["recipe"]["format"], "bmsir-nonstop-mix");
    assert!(first_seen.body.get("id").is_none());
    let text = first_seen.body.to_string();
    assert!(!text.contains("local"), "the local set id must not be sent");
    assert_eq!(seen.recv().unwrap().body["id"], "abc");
}

#[test]
fn unpublish_sends_the_id() {
    let (base, seen) = fake_server(vec![reply(r#"{"ok":true}"#)]);
    block_on(logged_in(&base).unpublish("abc")).unwrap();
    let seen = seen.recv().unwrap();
    assert_eq!(seen.body["action"], "unpublish");
    assert_eq!(seen.body["id"], "abc");
}

#[test]
fn submit_score_sends_the_contract_fields() {
    let recipe = IrRecipe::from_plan(&plan()).unwrap();
    let (base, seen) = fake_server(vec![reply(r#"{"ok":true,"rank":3,"best_ex_score":520}"#)]);
    let result = block_on(logged_in(&base).submit_score(&score(&recipe.identity()))).unwrap();
    assert_eq!(result, ScoreResult { rank: 3, best_ex_score: Some(520) });
    let b = seen.recv().unwrap().body;
    assert_eq!(b["action"], "submit_score");
    assert_eq!(b["id"], "set1");
    assert_eq!(b["revision"], 2);
    assert_eq!(b["finished"], true);
    assert_eq!(b["notes"], 300);
    assert_eq!(b["max_ex_score"], 600);
    assert_eq!(b["ex_score"], 500);
    assert_eq!(b["clear"], 5);
    assert_eq!(b["gauge"], 2);
    assert_eq!(b["bad_poor"], 7);
    assert_eq!(b["max_combo"], 250);
    assert_eq!(b["tracks"][0]["judges"], json!([60, 20, 10, 5, 3, 2]));
    assert_eq!(b["tracks"][1]["unreached"], 0);
    assert_eq!(b["tracks"][1]["sha256"], sha(2));
}

#[test]
fn an_inconsistent_score_is_not_sent() {
    let recipe = IrRecipe::from_plan(&plan()).unwrap();
    let (base, seen) = fake_server(vec![]);
    let c = logged_in(&base);
    let mut s = score(&recipe.identity());
    s.ex_score = 601;
    assert!(matches!(block_on(c.submit_score(&s)).unwrap_err(), NonstopIrError::Local(_)));
    let mut s = score(&recipe.identity());
    s.tracks[0].notes = 1;
    assert!(matches!(block_on(c.submit_score(&s)).unwrap_err(), NonstopIrError::Local(_)));
    let mut s = score(&recipe.identity());
    s.clear = 11;
    assert!(matches!(block_on(c.submit_score(&s)).unwrap_err(), NonstopIrError::Local(_)));
    let mut s = score("short");
    s.id = "x".into();
    assert!(matches!(block_on(c.submit_score(&s)).unwrap_err(), NonstopIrError::Local(_)));
    assert!(seen.try_recv().is_err());
}

#[test]
fn ranking_lists_scores_and_sends_the_revision_only_when_given() {
    let body = r#"{"ok":true,"scores":[{"player_name":"P","ex_score":1234,"max_ex_score":2000,
        "clear":5,"bad_poor":12,"played_at":1760000000000}]}"#;
    let (base, seen) = fake_server(vec![reply(body), reply(r#"{"ok":true,"scores":[]}"#)]);
    let c = client(&base);
    let list = block_on(c.ranking("abc", Some(2))).unwrap();
    assert_eq!(list[0].player_name, "P");
    assert_eq!(list[0].ex_score, 1234);
    assert_eq!(block_on(c.ranking("abc", None)).unwrap(), vec![]);
    assert_eq!(seen.recv().unwrap().body["revision"], 2);
    assert!(seen.recv().unwrap().body.get("revision").is_none());
}

#[test]
fn every_error_code_has_its_own_error() {
    let cases: &[(&str, &str, NonstopIrError)] = &[
        ("400 Bad Request", "unsupported", NonstopIrError::Unsupported),
        ("400 Bad Request", "invalid_request", NonstopIrError::InvalidRequest),
        ("400 Bad Request", "invalid_recipe", NonstopIrError::InvalidRecipe),
        ("400 Bad Request", "invalid_score", NonstopIrError::InvalidScore),
        ("401 Unauthorized", "authentication_failed", NonstopIrError::AuthenticationFailed),
        ("403 Forbidden", "client_not_allowed", NonstopIrError::ClientNotAllowed),
        ("403 Forbidden", "not_owner", NonstopIrError::NotOwner),
        ("404 Not Found", "not_found", NonstopIrError::NotFound),
        ("409 Conflict", "revision_mismatch", NonstopIrError::RevisionMismatch),
        ("409 Conflict", "too_many_sets", NonstopIrError::TooManySets),
        ("409 Conflict", "too_many_revisions", NonstopIrError::TooManyRevisions),
        ("503 Service Unavailable", "db_busy", NonstopIrError::DbBusy),
    ];
    for (status, code, expected) in cases {
        let body = format!(r#"{{"ok":false,"error":"{code}"}}"#);
        let (base, _seen) = fake_server(vec![reply_status(status, &body)]);
        let error = block_on(client(&base).get("x")).unwrap_err();
        assert_eq!(&error, expected, "{code}");
    }
    let (base, _seen) = fake_server(vec![reply_status(
        "418 I'm a teapot",
        r#"{"ok":false,"error":"weird_new_code"}"#,
    )]);
    assert_eq!(
        block_on(client(&base).get("x")).unwrap_err(),
        NonstopIrError::Server("weird_new_code".into())
    );
}

#[test]
fn a_404_without_json_means_the_server_does_not_support_nonstop_mixes() {
    let (base, _seen) = fake_server(vec![reply_status("404 Not Found", "<html>no</html>")]);
    assert_eq!(block_on(client(&base).get("x")).unwrap_err(), NonstopIrError::ServerUnsupported);
}

#[test]
fn too_large_and_rate_limited_use_the_http_status() {
    let (base, _s) = fake_server(vec![reply_status("413 Payload Too Large", "")]);
    assert_eq!(block_on(client(&base).get("x")).unwrap_err(), NonstopIrError::TooLarge);
    let (base, _s) = fake_server(vec![Reply {
        status: "429 Too Many Requests",
        headers: &[("Retry-After", "30")],
        body: r#"{"ok":false,"error":"rate_limited"}"#.into(),
    }]);
    assert_eq!(
        block_on(client(&base).get("x")).unwrap_err(),
        NonstopIrError::RateLimited { retry_after_seconds: Some(30) }
    );
}

#[test]
fn rate_limits_and_client_not_allowed_are_not_retried() {
    let recipe = IrRecipe::from_plan(&plan()).unwrap();
    // 返事は1つだけ。2回目を送ると接続できず Transport になる。
    let (base, seen) = fake_server(vec![reply_status(
        "429 Too Many Requests",
        r#"{"ok":false,"error":"rate_limited"}"#,
    )]);
    let error = block_on(logged_in(&base).submit_score(&score(&recipe.identity()))).unwrap_err();
    assert!(matches!(error, NonstopIrError::RateLimited { .. }));
    assert!(!error.is_permanent());
    assert_eq!(seen.iter().take(1).count(), 1);
    assert!(seen.recv_timeout(Duration::from_millis(300)).is_err());

    let (base, seen) = fake_server(vec![reply_status(
        "403 Forbidden",
        r#"{"ok":false,"error":"client_not_allowed"}"#,
    )]);
    let error = block_on(logged_in(&base).submit_score(&score(&recipe.identity()))).unwrap_err();
    assert_eq!(error, NonstopIrError::ClientNotAllowed);
    assert!(error.is_permanent());
    assert_eq!(seen.recv().unwrap().body["action"], "submit_score");
    assert!(seen.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
fn a_huge_request_is_refused_before_sending() {
    let (base, seen) = fake_server(vec![]);
    let mut recipe = IrRecipe::from_plan(&plan()).unwrap();
    recipe.description = "x".repeat(MAX_REQUEST_BYTES);
    assert_eq!(
        block_on(logged_in(&base).publish(&recipe, 1, None)).unwrap_err(),
        NonstopIrError::TooLarge
    );
    assert!(seen.try_recv().is_err());
}

#[test]
fn an_oversized_response_is_refused() {
    let big = format!(r#"{{"ok":true,"pad":"{}"}}"#, "x".repeat(MAX_RESPONSE_BYTES));
    let (base, _s) = fake_server(vec![reply(&big)]);
    assert!(matches!(
        block_on(client(&base).get("x")).unwrap_err(),
        NonstopIrError::BadResponse(_)
    ));
}

#[test]
fn the_token_never_appears_in_debug_output_or_errors() {
    let auth = NonstopIrAuth::new("123", TOKEN).unwrap();
    assert!(!format!("{auth:?}").contains(TOKEN));
    let c = client("http://127.0.0.1:1").with_auth(auth);
    assert!(!format!("{c:?}").contains(TOKEN));
    let error = block_on(c.get("x")).unwrap_err();
    assert!(matches!(error, NonstopIrError::Transport(_)));
    assert!(!error.to_string().contains(TOKEN));
}

#[test]
fn songs_in_a_folder_with_ir_disabled_are_never_sent() {
    use crate::bootstrap::profile_tests::ProfileTestDir;
    use crate::config::app_config::PathEntry;
    use crate::config::save::save_app_config;
    use crate::storage::common::hash_to_hex;

    let data = ProfileTestDir::new();
    let mut boot = data.boot();
    let private = data.paths.data_dir.join("Private");
    let public = data.paths.data_dir.join("Public");
    std::fs::create_dir_all(&private).unwrap();
    std::fs::create_dir_all(&public).unwrap();
    let blocked_chart = b"#TITLE Private chart\n#BPM 120\n#00011:01\n";
    let open_chart = b"#TITLE Public chart\n#BPM 130\n#00011:0101\n";
    std::fs::write(private.join("a.bms"), blocked_chart).unwrap();
    std::fs::write(public.join("b.bms"), open_chart).unwrap();
    for path in [private.join("a.bms"), public.join("b.bms")] {
        crate::storage::import::import_chart_file(&mut boot.library_db, &path, None, None, 1)
            .unwrap();
    }
    let sha_of =
        |bytes: &[u8]| hash_to_hex(&bmz_chart::hash::compute_chart_identity(bytes).file_sha256);
    let (blocked_sha, open_sha) = (sha_of(blocked_chart), sha_of(open_chart));
    let entry = |path: &std::path::Path, disable_ir: bool| PathEntry {
        path: path.to_string_lossy().into_owned(),
        enabled: false,
        recursive: false,
        disable_ir,
    };
    boot.app_config.songs.roots = vec![entry(&private, true), entry(&public, false)];
    save_app_config(&data.paths.config_toml, &boot.app_config).unwrap();

    let mut mix = MixPlan::new("m", KeyMode::K7);
    mix.tracks.push(MixTrack::new(open_sha.clone()));
    mix.tracks.push(MixTrack::new(blocked_sha.clone()));
    let recipe = IrRecipe::from_plan(&mix).unwrap();

    let (base, seen) = fake_server(vec![reply(r#"{"ok":true,"id":"a","revision":1}"#)]);
    let guarded = logged_in(&base).with_profile_root(boot.profile_paths.root_dir.clone());
    assert_eq!(
        block_on(guarded.publish(&recipe, 1000, None)).unwrap_err(),
        NonstopIrError::FolderDisabled
    );
    let mut s = score(&recipe.identity());
    s.tracks[0].sha256 = open_sha.clone();
    s.tracks[1].sha256 = blocked_sha;
    assert_eq!(block_on(guarded.submit_score(&s)).unwrap_err(), NonstopIrError::FolderDisabled);
    assert!(seen.try_recv().is_err(), "nothing may reach the server");

    // 止めていない曲だけのセットは送れる。
    let mut open_only = MixPlan::new("m", KeyMode::K7);
    open_only.tracks.push(MixTrack::new(open_sha));
    let recipe = IrRecipe::from_plan(&open_only).unwrap();
    assert_eq!(block_on(guarded.publish(&recipe, 1000, None)).unwrap().id, "a");
    assert!(seen.recv().is_ok());
}
