use super::*;
use crate::ir::bms_ir::test_server::{Reply, spawn_server};

const PASSWORD: &str = "pw for test only 秘密";

fn reply(status: &'static str, body: &'static str) -> Reply {
    Reply { status, headers: &[], body }
}

fn body_of(request: &str) -> serde_json::Value {
    serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
}

#[tokio::test]
async fn a_successful_request_returns_only_the_key() {
    let (base_url, requests) = spawn_server(vec![reply(
        "200 OK",
        r#"{"ok":true,"player_id":42,"player_name":"Taro","game_token":"bmzk1_abc"}"#,
    )]);
    let client = BmsIrClient::for_test(&base_url).unwrap();
    let tokens = client.issue_token("42", PASSWORD).await.unwrap();
    assert_eq!(tokens.access_token, "bmzk1_abc");
    assert_eq!(tokens.player.id, "42");
    assert_eq!(tokens.player.display_name.as_deref(), Some("Taro"));
    let debug = format!("{tokens:?}");
    assert!(!debug.contains("bmzk1_abc"), "{debug}");

    let request = requests.recv().unwrap();
    assert!(request.starts_with("POST /api/bmz-player/v1/token "));
    let json = body_of(&request);
    assert_eq!(json["player_id"], 42);
    assert_eq!(json["password"], PASSWORD);
    assert_eq!(json["client"]["name"], "BMZ");
}

#[tokio::test]
async fn each_failure_is_classified_without_the_password_or_the_server_text() {
    let cases: [(&str, &[(&str, &str)], &str, BmsIrTokenError); 7] = [
        (
            "401 Unauthorized",
            &[],
            r#"{"ok":false,"error":"invalid_credentials","message":"pw for test only 秘密"}"#,
            BmsIrTokenError::InvalidCredentials,
        ),
        ("404 Not Found", &[], r#"{"error":"unknown_endpoint"}"#, BmsIrTokenError::Unavailable),
        (
            "429 Too Many Requests",
            &[("Retry-After", "120")],
            r#"{"error":"rate_limited"}"#,
            BmsIrTokenError::RateLimited { retry_after_secs: Some(120) },
        ),
        ("503 Service Unavailable", &[], r#"{"error":"db_busy"}"#, BmsIrTokenError::DbBusy),
        ("400 Bad Request", &[], r#"{"error":"https_required"}"#, BmsIrTokenError::HttpsRequired),
        // 鍵でない値が返ったら保存しない。
        (
            "200 OK",
            &[],
            r#"{"ok":true,"player_id":42,"game_token":"pw for test only 秘密"}"#,
            BmsIrTokenError::Other { status: 200 },
        ),
        (
            "200 OK",
            &[],
            r#"{"ok":true,"player_id":"pw for test only 秘密","game_token":"bmzk1_a"}"#,
            BmsIrTokenError::Other { status: 200 },
        ),
    ];
    for (status, headers, body, expected) in cases {
        let (base_url, _requests) = spawn_server(vec![Reply { status, headers, body }]);
        let client = BmsIrClient::for_test(&base_url).unwrap();
        let error = client.issue_token("42", PASSWORD).await.unwrap_err();
        assert_eq!(error, expected, "{status}");
        let text = format!("{error} {error:?} {:?}", anyhow::Error::new(error));
        assert!(!text.contains(PASSWORD), "{text}");
    }
}

#[tokio::test]
async fn a_network_failure_and_a_bad_id_are_reported() {
    // 受け付けてすぐ閉じる。
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || drop(listener.accept()));
    let client = BmsIrClient::for_test(&base_url).unwrap();
    assert_eq!(client.issue_token("42", PASSWORD).await.unwrap_err(), BmsIrTokenError::Network);
    assert_eq!(client.issue_token("name", PASSWORD).await.unwrap_err(), BmsIrTokenError::InvalidId);
}

#[tokio::test]
async fn nothing_is_sent_over_plain_http_to_another_host() {
    let client = BmsIrClient::for_test("http://bms-ir.invalid").unwrap();
    assert_eq!(
        client.issue_token("42", PASSWORD).await.unwrap_err(),
        BmsIrTokenError::HttpsRequired
    );
}

#[tokio::test]
async fn revoke_treats_an_already_invalid_key_as_done() {
    for (status, body, expected) in [
        ("200 OK", r#"{"ok":true}"#, Ok(())),
        ("401 Unauthorized", r#"{"error":"invalid_credentials"}"#, Ok(())),
        ("503 Service Unavailable", r#"{"error":"db_busy"}"#, Err(BmsIrTokenError::DbBusy)),
    ] {
        let (base_url, requests) = spawn_server(vec![reply(status, body)]);
        let client = BmsIrClient::for_test(&base_url).unwrap();
        assert_eq!(client.revoke_token("42", "bmzk1_abc").await, expected, "{status}");
        let request = requests.recv().unwrap();
        assert!(request.starts_with("POST /api/bmz-player/v1/token/revoke "));
        assert_eq!(body_of(&request)["game_token"], "bmzk1_abc");
    }
}
