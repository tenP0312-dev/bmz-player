use super::super::test_server::{Reply, spawn_server};
use super::*;

const SECRET_PASSWORD: &str = "pw-for-test-only";

fn client(base_url: &str) -> BmsIrClient {
    BmsIrClient::new_with_timeout(base_url, std::time::Duration::from_secs(2)).unwrap()
}

async fn register_error(reply: Reply) -> BmsIrRegisterError {
    let (base_url, _requests) = spawn_server(vec![reply]);
    let error = client(&base_url).register("Taro", SECRET_PASSWORD, "2026-12").await.unwrap_err();
    assert!(!format!("{error:#}").contains(SECRET_PASSWORD), "the password must not leak");
    register_error_from(&error).cloned().expect("a register error")
}

#[tokio::test]
async fn terms_are_fetched_without_credentials() {
    let (base_url, requests) = spawn_server(vec![Reply {
        status: "200 OK",
        headers: &[],
        body: r#"{"ok":true,"version":"2026-12","url":"https://example.invalid/terms","summary":"en","summary_ja":"ja"}"#,
    }]);
    let terms = client(&base_url).fetch_terms().await.unwrap();
    assert_eq!(terms.version, "2026-12");
    assert_eq!(terms.url, "https://example.invalid/terms");
    assert_eq!(terms.summary_for(true), "ja");
    assert_eq!(terms.summary_for(false), "en");
    let request = requests.recv().unwrap();
    assert!(request.starts_with("GET /api/bmz-player/v1/terms HTTP/1.1"));
    assert!(!request.to_ascii_lowercase().contains("authorization"));
}

#[test]
fn summary_falls_back_to_english_when_japanese_is_empty() {
    let terms = BmsIrTerms {
        version: "1".into(),
        url: String::new(),
        summary: "en".into(),
        summary_ja: "  ".into(),
    };
    assert_eq!(terms.summary_for(true), "en");
}

#[tokio::test]
async fn register_sends_the_contract_and_returns_the_token() {
    let (base_url, requests) = spawn_server(vec![Reply {
        status: "201 Created",
        headers: &[],
        body: r#"{"ok":true,"player_id":777,"player_name":"Taro","game_token":"tok-test"}"#,
    }]);
    let registration =
        client(&base_url).register("Taro", SECRET_PASSWORD, "2026-12").await.unwrap();
    assert_eq!(registration.player_id, 777);
    assert_eq!(registration.player_name, "Taro");
    assert_eq!(registration.game_token, "tok-test");
    assert!(!format!("{registration:?}").contains("tok-test"), "Debug hides the token");

    let request = requests.recv().unwrap();
    assert!(request.starts_with("POST /api/bmz-player/v1/register HTTP/1.1"));
    let json: serde_json::Value =
        serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(json["player_name"], "Taro");
    assert_eq!(json["password"], SECRET_PASSWORD);
    assert_eq!(json["terms_version"], "2026-12");
    assert_eq!(json["client"]["name"], "BMZ");
    assert_eq!(json["client"]["version"], env!("CARGO_PKG_VERSION"));
    assert!(["windows", "macos", "linux"].contains(&json["client"]["platform"].as_str().unwrap()));
}

#[tokio::test]
async fn each_server_error_maps_to_its_own_kind() {
    let body = |status, body| Reply { status, headers: &[], body };
    assert_eq!(
        register_error(body("400 Bad Request", r#"{"ok":false,"error":"invalid_name"}"#)).await,
        BmsIrRegisterError::InvalidName
    );
    assert_eq!(
        register_error(body("400 Bad Request", r#"{"ok":false,"error":"weak_password"}"#)).await,
        BmsIrRegisterError::WeakPassword
    );
    assert_eq!(
        register_error(body(
            "400 Bad Request",
            r#"{"ok":false,"error":"terms_required","current_terms_version":"2027-01"}"#
        ))
        .await,
        BmsIrRegisterError::TermsRequired { current: Some("2027-01".into()) }
    );
    assert_eq!(
        register_error(body("400 Bad Request", r#"{"ok":false,"error":"terms_required"}"#)).await,
        BmsIrRegisterError::TermsRequired { current: None }
    );
    assert_eq!(
        register_error(body("400 Bad Request", r#"{"ok":false,"error":"https_required"}"#)).await,
        BmsIrRegisterError::HttpsRequired
    );
    assert_eq!(
        register_error(body("400 Bad Request", r#"{"ok":false,"error":"invalid_json"}"#)).await,
        BmsIrRegisterError::InvalidJson
    );
    assert_eq!(
        register_error(body("403 Forbidden", r#"{"ok":false,"error":"registration_closed"}"#))
            .await,
        BmsIrRegisterError::RegistrationClosed
    );
    assert_eq!(
        register_error(body("503 Service Unavailable", r#"{"ok":false,"error":"db_busy"}"#)).await,
        BmsIrRegisterError::DbBusy
    );
    assert_eq!(
        register_error(body("500 Internal Server Error", "not json")).await,
        BmsIrRegisterError::Other { status: 500 }
    );
}

#[tokio::test]
async fn rate_limit_reports_the_wait_in_minutes() {
    let from_body = register_error(Reply {
        status: "429 Too Many Requests",
        headers: &[("Retry-After", "30")],
        body: r#"{"ok":false,"error":"rate_limited","retry_after":125}"#,
    })
    .await;
    assert_eq!(from_body, BmsIrRegisterError::RateLimited { retry_after_secs: Some(125) });
    assert_eq!(from_body.retry_after_minutes(), Some(3));

    let from_header = register_error(Reply {
        status: "429 Too Many Requests",
        headers: &[("Retry-After", "10")],
        body: r#"{"ok":false,"error":"rate_limited"}"#,
    })
    .await;
    assert_eq!(from_header, BmsIrRegisterError::RateLimited { retry_after_secs: Some(10) });
    assert_eq!(from_header.retry_after_minutes(), Some(1), "under a minute rounds up");
}

#[tokio::test]
async fn bad_input_is_refused_before_any_request() {
    // 接続先は何も待っていない。送ろうとすれば別のエラーになる。
    let client = client("http://127.0.0.1:9");
    let kind = |error: anyhow::Error| register_error_from(&error).cloned().unwrap();
    assert_eq!(
        kind(client.register("   ", SECRET_PASSWORD, "1").await.unwrap_err()),
        BmsIrRegisterError::InvalidName
    );
    assert_eq!(
        kind(client.register(&"a".repeat(65), SECRET_PASSWORD, "1").await.unwrap_err()),
        BmsIrRegisterError::InvalidName
    );
    assert_eq!(
        kind(client.register("a\nb", SECRET_PASSWORD, "1").await.unwrap_err()),
        BmsIrRegisterError::InvalidName
    );
    assert_eq!(
        kind(client.register("Taro", "12345", "1").await.unwrap_err()),
        BmsIrRegisterError::WeakPassword
    );
    assert_eq!(
        kind(client.register("Taro", &"a".repeat(1025), "1").await.unwrap_err()),
        BmsIrRegisterError::WeakPassword
    );
    assert_eq!(
        kind(client.register("Taro", SECRET_PASSWORD, " ").await.unwrap_err()),
        BmsIrRegisterError::TermsRequired { current: None }
    );
    assert!(validate_register_name(&"あ".repeat(64)).is_ok(), "length counts characters");
}

#[tokio::test]
async fn plain_http_to_a_remote_host_is_never_sent() {
    let client = BmsIrClient::new_with_timeout(
        "http://bms-ir.example.invalid",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    let error = client.register("Taro", SECRET_PASSWORD, "1").await.unwrap_err();
    assert_eq!(register_error_from(&error), Some(&BmsIrRegisterError::HttpsRequired));
}
