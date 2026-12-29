use std::sync::mpsc::Receiver;

use super::*;
use crate::config::profile_config::IrProviderConfig;
use crate::ir::bms_ir::test_server::{Reply, spawn_server};
use crate::ir::credentials::{delete_credentials, save_credentials};

const KEY_BODY: &str = r#"{"ok":true,"player_id":42,"game_token":"bmzk1_new"}"#;

struct Fixture {
    root: tempfile::TempDir,
    ir: IrConfig,
    base_url: String,
}

/// `token` を保存してログインしているプロファイル。`label` はテストごとに変える。
fn fixture(label: &str, token: &str) -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let mut entry = IrProviderConfig::bms_ir();
    // 送ったかどうかの記録がテストどうしで当たらないようにする。
    entry.base_url = crate::ir::bms_ir::BMS_IR_DEFAULT_BASE_URL.to_string();
    entry.provider_key = "bms-ir".into();
    entry.account_id = "42".into();
    entry.enabled = true;
    let base_url = entry.base_url.clone();
    let ir = IrConfig { providers: vec![entry], ..Default::default() };
    let token = if is_bmz_key(token) { token.to_string() } else { format!("{token}-{label}") };
    save_credentials(
        root.path(),
        &IrStoredCredentials {
            provider: "bms-ir".into(),
            origin: crate::ir::credentials::credential_origin(&base_url).unwrap(),
            account_id: "42".into(),
            display_name: "Taro".into(),
            access_token: token,
            refresh_token: String::new(),
            expires_at: None,
        },
    )
    .unwrap();
    Fixture { root, ir, base_url }
}

impl Fixture {
    fn stored(&self) -> Option<String> {
        load_credentials(self.root.path(), "bms-ir", &self.base_url)
            .unwrap()
            .map(|credentials| credentials.access_token)
    }

    fn tick(&self, exchange: &mut TokenExchange, server: &str) -> bool {
        exchange.tick(&self.ir, self.root.path(), |_| BmsIrClient::for_test(server))
    }

    /// 通信を始める。ほかのテストの通信中は始まるまで待つ。
    async fn start(&self, exchange: &mut TokenExchange, server: &str) {
        for _ in 0..1000 {
            self.tick(exchange, server);
            if exchange.checked.is_some() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("the exchange did not start");
    }

    /// 通信を始めて、結果を反映するまで進める。
    async fn run(&self, exchange: &mut TokenExchange, server: &str) -> bool {
        self.start(exchange, server).await;
        self.finish(exchange, server).await
    }

    async fn finish(&self, exchange: &mut TokenExchange, server: &str) -> bool {
        for _ in 0..1000 {
            let changed = self.tick(exchange, server);
            if exchange.in_flight.is_none() {
                return changed;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("the exchange did not finish");
    }
}

fn server(status: &'static str, body: &'static str) -> (String, Receiver<String>) {
    spawn_server(vec![Reply { status, headers: &[], body }])
}

#[tokio::test]
async fn a_stored_token_is_exchanged_once_and_the_account_is_kept() {
    let fixture = fixture("success", "old");
    let (base_url, requests) = server("200 OK", KEY_BODY);
    let before = fixture.ir.clone();
    let mut exchange = TokenExchange::default();
    assert!(fixture.run(&mut exchange, &base_url).await);
    assert_eq!(fixture.stored().as_deref(), Some("bmzk1_new"));
    let stored =
        load_credentials(fixture.root.path(), "bms-ir", &fixture.base_url).unwrap().unwrap();
    assert_eq!((stored.account_id.as_str(), stored.display_name.as_str()), ("42", "Taro"));
    assert_eq!(fixture.ir, before, "queued scores and sync records keep the same account");
    let request = requests.recv().unwrap();
    assert!(request.starts_with("POST /api/bmz-player/v1/token "));
    assert!(request.contains("old-success"));
    // 鍵になったあとは送らない（サーバーは1回しか応答しない）。
    assert!(
        !TokenExchange::default()
            .tick(&fixture.ir, fixture.root.path(), |url| { BmsIrClient::for_test(url) })
    );
}

#[tokio::test]
async fn every_failure_keeps_the_stored_token_and_is_not_repeated() {
    for (label, status, body, rejected) in [
        ("401", "401 Unauthorized", r#"{"error":"invalid_credentials"}"#, true),
        ("404", "404 Not Found", r#"{"error":"unknown_endpoint"}"#, false),
        ("429", "429 Too Many Requests", r#"{"error":"rate_limited"}"#, false),
        ("503", "503 Service Unavailable", r#"{"error":"db_busy"}"#, false),
        ("bad", "200 OK", "{}", false),
    ] {
        let fixture = fixture(label, "kept");
        let token = format!("kept-{label}");
        let (base_url, requests) = server(status, body);
        assert!(!fixture.run(&mut TokenExchange::default(), &base_url).await, "{label}");
        assert_eq!(fixture.stored(), Some(token.clone()), "{label}");
        let key = login_rejection::key(&fixture.base_url, "42", &token);
        assert_eq!(login_rejection::is_rejected(key), rejected, "{label}");
        requests.recv().unwrap();

        // 同じ起動では送り直さない。
        let (second, resent) = server("200 OK", KEY_BODY);
        assert!(!fixture.run(&mut TokenExchange::default(), &second).await, "{label}");
        assert!(resent.try_recv().is_err(), "{label}");
        login_rejection::note(&fixture.base_url, "42", &token, 200);
    }
}

#[tokio::test]
async fn a_network_failure_keeps_the_stored_token() {
    let fixture = fixture("network", "kept");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || drop(listener.accept()));
    assert!(!fixture.run(&mut TokenExchange::default(), &base_url).await);
    assert_eq!(fixture.stored().as_deref(), Some("kept-network"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_logout_or_a_new_login_in_the_middle_wins() {
    for logout in [true, false] {
        let label = if logout { "logout" } else { "relogin" };
        let fixture = fixture(label, "old");
        let (base_url, requests) = server("200 OK", KEY_BODY);
        let mut exchange = TokenExchange::default();
        fixture.start(&mut exchange, &base_url).await;
        requests.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        if logout {
            delete_credentials(fixture.root.path(), "bms-ir", &fixture.base_url).unwrap();
        } else {
            let mut newer = load_credentials(fixture.root.path(), "bms-ir", &fixture.base_url)
                .unwrap()
                .unwrap();
            newer.access_token = "bmzk1_newer".into();
            save_credentials(fixture.root.path(), &newer).unwrap();
        }
        assert!(!fixture.finish(&mut exchange, &base_url).await, "{label}");
        assert_eq!(fixture.stored(), (!logout).then(|| "bmzk1_newer".to_string()), "{label}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_for_another_profile_is_dropped() {
    let first = fixture("switched", "old");
    let (base_url, requests) = server("200 OK", KEY_BODY);
    let mut exchange = TokenExchange::default();
    first.start(&mut exchange, &base_url).await;
    requests.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    let second = fixture("other", "bmzk1_other");
    assert!(!second.finish(&mut exchange, &base_url).await);
    assert_eq!(first.stored().as_deref(), Some("old-switched"));
    assert_eq!(second.stored().as_deref(), Some("bmzk1_other"));
}
