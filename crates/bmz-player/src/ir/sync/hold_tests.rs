//! 401・429 のあと、常駐同期が残りの job を送らないこと。通信先は手元の偽サーバーだけ。

use std::path::PathBuf;

use super::*;
use crate::ir::test_http::{MockReply, mock_posts};
use crate::ln_policy::LnScorePolicy;
use crate::storage::migration::{migrate_network_db, migrate_score_db};

const NOW: i64 = 1_000;
const ACCEPTED: &str = r#"{"accepted":true,"score_id":"1","best_updated":true}"#;

/// BMS-IR が受け付ける内容の本文。
fn payload(local_score_id: i64) -> String {
    let json =
        tests::sample_score_submission_json(&"07".repeat(32), &format!("key-{local_score_id}"));
    let mut payload: IrScoreSubmission = serde_json::from_str(&json).unwrap();
    payload.chart.kaleid = bmz_chart::kaleid::KaleidProvenance::imported();
    payload.chart.source_format = "bms".into();
    crate::ir::bms_ir::ensure_score_payload_supported(&payload).unwrap();
    serde_json::to_string(&payload).unwrap()
}

struct Fixture {
    root: tempfile::TempDir,
    config: IrConfig,
    db: NetworkDatabase,
}

impl Fixture {
    fn new(base_url: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        migrate_network_db(&root.path().join("network.db")).unwrap();
        migrate_score_db(&root.path().join("score.db")).unwrap();
        let mut provider = IrProviderConfig::bms_ir();
        provider.provider_key = crate::ir::bms_ir::BMS_IR_PROVIDER.into();
        provider.base_url = base_url.into();
        provider.account_id = "1".into();
        provider.enabled = true;
        let db = NetworkDatabase::open(&root.path().join("network.db")).unwrap();
        Self { root, config: IrConfig { providers: vec![provider], ..Default::default() }, db }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn login(&self, token: &str) {
        save_credentials(
            self.root.path(),
            &IrStoredCredentials {
                provider: crate::ir::bms_ir::BMS_IR_PROVIDER.into(),
                origin: credential_origin(&self.config.providers[0].base_url).unwrap(),
                account_id: "1".into(),
                display_name: String::new(),
                access_token: token.into(),
                refresh_token: String::new(),
                expires_at: None,
            },
        )
        .unwrap();
    }

    fn enqueue(&mut self, local_score_id: i64) -> i64 {
        self.db
            .enqueue_ir_score_job(&NewIrScoreJob {
                provider: crate::ir::bms_ir::BMS_IR_PROVIDER.into(),
                account_id: "1".into(),
                kind: IrJobKind::Score,
                local_score_id,
                chart_sha256: [7; 32],
                ln_policy: LnScorePolicy::ForceLn,
                payload_json: payload(local_score_id),
                now: 100,
            })
            .unwrap()
    }

    fn job(&self, local_score_id: i64) -> IrScoreJobRecord {
        self.db.ir_score_jobs_for_local_score(IrJobKind::Score, local_score_id).unwrap().remove(0)
    }

    /// 常駐同期の1手。
    async fn step(&mut self) -> IrBatchStep {
        let (score_db, logs) = (self.path("score.db"), self.path("logs"));
        sync_next_ir_jobs(
            &mut self.db,
            &score_db,
            self.root.path(),
            &logs,
            &self.config,
            NOW,
            IR_BATCH_MAX_SCORES,
        )
        .await
        .unwrap()
    }

    fn assert_untouched(&self, local_score_id: i64) {
        let job = self.job(local_score_id);
        assert_eq!(
            (job.status.as_str(), job.attempt_count, job.next_attempt_at),
            ("pending", 0, 100),
            "job {local_score_id}: {}",
            job.last_error
        );
    }
}

#[tokio::test]
async fn rejected_login_stops_sending_until_the_player_logs_in_again() {
    let (url, server) = mock_posts(vec![
        MockReply::send("401 Unauthorized", "", "{}"),
        MockReply::send("200 OK", "", ACCEPTED),
        MockReply::send("200 OK", "", ACCEPTED),
        MockReply::send("200 OK", "", ACCEPTED),
    ])
    .await;
    let mut fixture = Fixture::new(&url);
    fixture.login("bmzk1_old");
    for id in 1..=3 {
        fixture.enqueue(id);
    }
    // ログイン以外の理由で待っている job。
    let other = fixture.enqueue(4);
    fixture.db.mark_ir_score_job_failed(other, NOW, "500 Internal Server Error", None).unwrap();
    let other_next = fixture.job(4).next_attempt_at;

    for _ in 0..4 {
        fixture.step().await;
    }
    let first = fixture.job(1);
    assert_eq!((first.status.as_str(), first.attempt_count), ("failed", 1), "{}", first.last_error);
    fixture.assert_untouched(2);
    fixture.assert_untouched(3);

    fixture.login("bmzk1_new");
    // 1手で送るのは1件。間隔は呼び出し側が空ける。
    for sent in 1..=3 {
        assert_eq!(fixture.step().await.report.submitted, 1, "send {sent}");
    }
    assert_eq!(fixture.step().await.jobs, 0);
    for id in 1..=3 {
        assert_eq!(fixture.job(id).status, "succeeded", "job {id}");
    }
    assert_eq!(fixture.job(4).next_attempt_at, other_next);
    assert_eq!(server.await.unwrap().len(), 4);
}

#[tokio::test]
async fn jobs_left_waiting_by_an_earlier_run_are_sent_after_logging_in() {
    let (url, server) = mock_posts(vec![MockReply::send("200 OK", "", ACCEPTED)]).await;
    let mut fixture = Fixture::new(&url);
    let id = fixture.enqueue(1);
    fixture
        .db
        .mark_ir_score_job_failed(
            id,
            NOW,
            "BMS-IR score submission failed: 401 Unauthorized",
            Some(86_400),
        )
        .unwrap();
    fixture.login("bmzk1_new");

    assert_eq!(fixture.step().await.report.submitted, 1);
    assert_eq!(server.await.unwrap().len(), 1);
}

#[tokio::test]
async fn logged_out_jobs_wait_without_growing_their_backoff() {
    let (url, server) = mock_posts(vec![
        MockReply::send("200 OK", "", ACCEPTED),
        MockReply::send("200 OK", "", ACCEPTED),
    ])
    .await;
    let mut fixture = Fixture::new(&url);
    fixture.enqueue(1);
    fixture.enqueue(2);

    for _ in 0..3 {
        fixture.step().await;
    }
    assert_eq!(fixture.job(1).attempt_count, 1);
    fixture.assert_untouched(2);

    fixture.login("bmzk1_new");
    for _ in 0..2 {
        assert_eq!(fixture.step().await.report.submitted, 1);
    }
    assert_eq!(server.await.unwrap().len(), 2);
}

#[tokio::test]
async fn rate_limit_holds_the_other_jobs_for_retry_after() {
    let (url, server) =
        mock_posts(vec![MockReply::send("429 Too Many Requests", "Retry-After: 120\r\n", "{}")])
            .await;
    let mut fixture = Fixture::new(&url);
    fixture.login("bmzk1_token");
    fixture.enqueue(1);
    fixture.enqueue(2);

    for _ in 0..3 {
        fixture.step().await;
    }
    let first = fixture.job(1);
    assert_eq!(first.attempt_count, 1);
    assert!(first.next_attempt_at >= NOW + 120, "{}", first.next_attempt_at);
    fixture.assert_untouched(2);
    assert_eq!(server.await.unwrap().len(), 1);
}
