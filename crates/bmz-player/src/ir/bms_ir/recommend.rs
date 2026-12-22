//! 1曲ごとのおすすめの取り直し。`capabilities.tables_only` があるサーバーだけで使う。

use serde_json::{Value, json};

use super::site_settings::SiteSettingsError;
use super::{BmsIrClient, BmsIrTablesResponse, ensure_complete_snapshot, validate_table_resources};
use crate::ir::rian_ir::RianTableResource;

pub(crate) const LAMP_SOURCE: &str = "lamp_irt";
pub(crate) const RATING_SOURCE: &str = "rating_recommend";

/// サーバーが指定する待ち時間（秒）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RefreshTiming {
    pub(crate) wait: u64,
    pub(crate) retry: u64,
    pub(crate) min_interval: u64,
    pub(crate) rating_min_interval: u64,
}

impl Default for RefreshTiming {
    fn default() -> Self {
        Self { wait: 20, retry: 40, min_interval: 60, rating_min_interval: 600 }
    }
}

impl RefreshTiming {
    /// 無い値は既定、極端な値は範囲に収める。下限は1人10分に15回の上限に合わせる。
    fn parse(value: Option<&Value>) -> Self {
        let default = Self::default();
        let seconds = |key: &str, fallback: u64, min: u64, max: u64| {
            value
                .and_then(|value| value.get(key))
                .and_then(Value::as_u64)
                .map_or(fallback, |seconds| seconds.clamp(min, max))
        };
        Self {
            wait: seconds("wait_sec", default.wait, 5, 300),
            retry: seconds("retry_sec", default.retry, 10, 600),
            min_interval: seconds("min_interval_sec", default.min_interval, 45, 3600),
            rating_min_interval: seconds(
                "rating_min_interval_sec",
                default.rating_min_interval,
                300,
                86_400,
            ),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct RecommendTables {
    pub(crate) data: Vec<RianTableResource>,
    /// サイトの設定に従った応答か。違うときは手元の表を変えない。
    pub(crate) applied: bool,
    pub(crate) settings_version: Option<Value>,
    /// 作り直し中の source。
    pub(crate) pending: Vec<String>,
    pub(crate) timing: RefreshTiming,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RecommendError {
    /// この起動の間はやめる。
    Stop,
    Request(SiteSettingsError),
}

impl BmsIrClient {
    /// サイトの設定の「LAMP リコメンド」と「レートおすすめ」が ON か。
    /// 設定の窓口が無いサーバーでは、LAMP だけを聞く。
    pub(crate) async fn fetch_recommend_folders(
        &self,
        player_id: &str,
        game_token: &str,
    ) -> Result<(bool, bool), SiteSettingsError> {
        let response =
            self.post_raw("/api/bmz-player/v1/settings", player_id, game_token, None).await?;
        if response.status == 404 {
            return Ok((true, false));
        }
        if !response.is_success() {
            return Err(failure(response.status, response.retry_after_seconds));
        }
        let folder = |key: &str| {
            response.json.pointer(&format!("/settings/folders/{key}")).and_then(Value::as_bool)
                == Some(true)
        };
        Ok((folder(LAMP_SOURCE), folder(RATING_SOURCE)))
    }

    /// `only` の表だけを取る。失敗しても自動では送り直さない。
    pub(crate) async fn fetch_recommend_tables(
        &self,
        player_id: &str,
        game_token: &str,
        only: &[&str],
    ) -> Result<RecommendTables, RecommendError> {
        let response = self
            .post_raw(
                "/api/bmz-player/v1/tables",
                player_id,
                game_token,
                Some(json!({ "follow_settings": true, "only": only })),
            )
            .await
            .map_err(RecommendError::Request)?;
        if !response.is_success() {
            let code = ["/error", "/code", "/data/error"]
                .iter()
                .find_map(|path| response.json.pointer(path)?.as_str());
            if response.status == 400
                && matches!(code, Some("invalid_only" | "only_requires_follow_settings"))
            {
                return Err(RecommendError::Stop);
            }
            return Err(RecommendError::Request(failure(
                response.status,
                response.retry_after_seconds,
            )));
        }
        let invalid = || RecommendError::Request(SiteSettingsError::Server { status: 200 });
        let timing = RefreshTiming::parse(response.json.get("refresh"));
        let pending = response
            .json
            .get("pending")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|source| source.as_str().map(str::to_string))
            .collect();
        let tables: BmsIrTablesResponse =
            serde_json::from_value(response.json).map_err(|_| invalid())?;
        ensure_complete_snapshot(
            tables.error.as_ref(),
            tables.complete,
            tables.truncated,
            "BMS-IR tables",
        )
        .and_then(|()| validate_table_resources(&tables.data))
        .map_err(|_| invalid())?;
        Ok(RecommendTables {
            applied: tables.settings_applied == Some(Value::Bool(true)),
            settings_version: tables.settings_version,
            data: tables.data,
            pending,
            timing,
        })
    }
}

fn failure(status: u16, retry_after_seconds: Option<u64>) -> SiteSettingsError {
    match status {
        401 => SiteSettingsError::SignIn,
        429 => SiteSettingsError::RateLimited { retry_after_seconds },
        503 => SiteSettingsError::Busy,
        status => SiteSettingsError::Server { status },
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_server::{Reply, spawn_server};
    use super::*;

    fn reply(status: &'static str, body: &'static str) -> Reply {
        Reply { status, headers: &[], body }
    }

    fn request_body(request: &str) -> Value {
        serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
    }

    #[tokio::test]
    async fn partial_request_names_the_sources_and_reads_the_response() {
        let (url, requests) = spawn_server(vec![reply(
            "200 OK",
            r#"{"ok":true,"settings_applied":true,"settings_version":"v2","pending":["rating_recommend"],
                "only":["lamp_irt"],"refresh":{"wait_sec":1,"retry_sec":99999,"min_interval_sec":0},
                "data":[{"id":"0","source":"lamp_irt","attributes":{"name":"LAMP 80%"}}]}"#,
        )]);
        let client = BmsIrClient::for_test(&url).unwrap();

        let fetched = client.fetch_recommend_tables("42", "token", &[LAMP_SOURCE]).await.unwrap();

        assert!(fetched.applied);
        assert_eq!(fetched.settings_version, Some(json!("v2")));
        assert_eq!(fetched.pending, vec![RATING_SOURCE]);
        assert_eq!(fetched.data[0].source.as_deref(), Some(LAMP_SOURCE));
        assert_eq!(
            fetched.timing,
            RefreshTiming { wait: 5, retry: 600, min_interval: 45, rating_min_interval: 600 }
        );
        let request = requests.recv().unwrap();
        assert!(request.starts_with("POST /api/bmz-player/v1/tables "));
        assert_eq!(
            request_body(&request),
            json!({"player_id": 42, "game_token": "token", "follow_settings": true,
                "only": ["lamp_irt"]})
        );
    }

    #[tokio::test]
    async fn refused_parameters_stop_and_other_failures_do_not_resend() {
        let cases = [
            (reply("400 Bad Request", r#"{"error":"invalid_only"}"#), RecommendError::Stop),
            (
                reply("400 Bad Request", r#"{"error":"only_requires_follow_settings"}"#),
                RecommendError::Stop,
            ),
            (
                Reply {
                    status: "429 Too Many Requests",
                    headers: &[("Retry-After", "90")],
                    body: "{}",
                },
                RecommendError::Request(SiteSettingsError::RateLimited {
                    retry_after_seconds: Some(90),
                }),
            ),
            (
                reply("503 Service Unavailable", "{}"),
                RecommendError::Request(SiteSettingsError::Busy),
            ),
        ];
        for (response, expected) in cases {
            let (url, requests) = spawn_server(vec![response]);
            let client = BmsIrClient::for_test(&url).unwrap();
            let result = client.fetch_recommend_tables("42", "token", &[LAMP_SOURCE]).await;
            assert_eq!(result.unwrap_err(), expected);
            requests.recv().unwrap();
            assert!(requests.try_recv().is_err());
        }
    }
}
