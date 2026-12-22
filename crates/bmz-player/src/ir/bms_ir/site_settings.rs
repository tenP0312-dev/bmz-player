//! IR サイトの「ゲーム内に出すもの」の設定を読み書きする。
//!
//! 設定の本体は JSON のまま持ち、BMZ が知っている項目だけを画面に出して差分を取る。
//! 知らない項目は読み飛ばし、欠けた項目は画面に出さない。

use serde_json::{Map, Value};

use super::{BmsIrClient, parse_player_id};
use crate::ir::http_error::{parse_retry_after_seconds, retry_after_header};

/// ゲーム内に出すフォルダ。
pub(crate) const FOLDER_KEYS: &[&str] =
    &["score_attack", "tournaments", "dan", "popular", "rivals", "lamp_irt", "rating_recommend"];

/// ライバルフォルダの中身（真偽値）。件数は [`RIVAL_LIMIT_KEY`]。
pub(crate) const RIVAL_KEYS: &[&str] = &[
    "score",
    "bp",
    "lamp",
    "score_tie",
    "bp_tie",
    "lamp_tie",
    "no_my_score",
    "no_rival_score",
    "score_lose_gap",
    "score_win_gap",
    "bp_lose_gap",
    "bp_win_gap",
    "table_star",
    "table_ng",
    "table_sl",
    "table_st",
    "recent_score",
    "recent_bp",
    "recent_lamp",
];
pub(crate) const RIVAL_LIMIT_KEY: &str = "folder_limit";

pub(crate) const LAMP_TABLE_KEYS: &str = "table_keys";
pub(crate) const LAMP_MINIMUM_PERCENT: &str = "minimum_percent";
pub(crate) const LAMP_BAND_PERCENT: &str = "band_percent";
pub(crate) const LAMP_HARD_RATING: &str = "show_hard_rating";
pub(crate) const CLIENT_RANK_VIEW: &str = "client_rank_view";

/// 保存で送る項目の場所。`(親, 子)`。親の無い項目は子が `None`。
pub(crate) fn leaf_paths() -> impl Iterator<Item = (&'static str, Option<&'static str>)> {
    FOLDER_KEYS
        .iter()
        .map(|key| ("folders", Some(*key)))
        .chain(RIVAL_KEYS.iter().map(|key| ("rivals", Some(*key))))
        .chain([("rivals", Some(RIVAL_LIMIT_KEY))])
        .chain(
            [LAMP_TABLE_KEYS, LAMP_MINIMUM_PERCENT, LAMP_BAND_PERCENT, LAMP_HARD_RATING]
                .into_iter()
                .map(|key| ("lamp_recommend", Some(key))),
        )
        .chain([(CLIENT_RANK_VIEW, None)])
}

pub(crate) fn leaf<'a>(settings: &'a Value, group: &str, key: Option<&str>) -> Option<&'a Value> {
    let value = settings.get(group)?;
    match key {
        Some(key) => value.get(key),
        None => Some(value),
    }
}

/// 変えた葉の項目だけを集める。変更が無ければ `None`。
pub(crate) fn changes(base: &Value, draft: &Value) -> Option<Value> {
    let mut changes = Map::new();
    for (group, key) in leaf_paths() {
        let Some(value) = leaf(draft, group, key) else { continue };
        if leaf(base, group, key) == Some(value) {
            continue;
        }
        match key {
            Some(key) => {
                if let Some(object) = changes
                    .entry(group)
                    .or_insert_with(|| Value::Object(Map::new()))
                    .as_object_mut()
                {
                    object.insert(key.to_string(), value.clone());
                }
            }
            None => {
                changes.insert(group.to_string(), value.clone());
            }
        }
    }
    (!changes.is_empty()).then_some(Value::Object(changes))
}

/// [`changes`] の結果を `settings` へ重ねる。
pub(crate) fn apply_changes(settings: &mut Value, changes: &Value) {
    for (group, key) in leaf_paths() {
        let Some(value) = leaf(changes, group, key) else { continue };
        let Some(object) = settings.as_object_mut() else { return };
        match key {
            Some(key) => {
                if let Some(group) =
                    object.entry(group).or_insert_with(|| Value::Object(Map::new())).as_object_mut()
                {
                    group.insert(key.to_string(), value.clone());
                }
            }
            None => {
                object.insert(group.to_string(), value.clone());
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LampTableOption {
    pub(crate) key: String,
    pub(crate) label: String,
}

/// 選べる値と上限。サーバーの応答から作る。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SiteSettingsOptions {
    pub(crate) folder_limit: Vec<i64>,
    pub(crate) lamp_tables: Vec<LampTableOption>,
    pub(crate) lamp_tables_max: Option<usize>,
    pub(crate) minimum_percent: Vec<i64>,
    pub(crate) band_percent: Vec<i64>,
    /// `(key, label)`
    pub(crate) client_rank_components: Vec<(String, String)>,
}

impl SiteSettingsOptions {
    fn parse(value: &Value) -> Self {
        let array = |key: &str| value.get(key).and_then(Value::as_array).cloned();
        let integers = |key: &str| {
            array(key).unwrap_or_default().iter().filter_map(Value::as_i64).collect::<Vec<_>>()
        };
        let text = |value: &Value, key: &str| {
            value.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
        };
        Self {
            folder_limit: integers("folder_limit"),
            lamp_tables: array("lamp_tables")
                .unwrap_or_default()
                .iter()
                .filter_map(|table| {
                    let key = text(table, "key");
                    let label = format!("{} {}", text(table, "symbol"), text(table, "name"));
                    let label = label.trim();
                    let label = if label.is_empty() { key.clone() } else { label.to_string() };
                    (!key.is_empty()).then_some(LampTableOption { key, label })
                })
                .collect(),
            lamp_tables_max: value
                .get("lamp_tables_max")
                .and_then(Value::as_u64)
                .and_then(|max| usize::try_from(max).ok()),
            minimum_percent: integers("minimum_percent"),
            band_percent: integers("band_percent"),
            client_rank_components: array("client_rank_components")
                .unwrap_or_default()
                .iter()
                .filter_map(|component| {
                    let key = text(component, "key");
                    let label = text(component, "label");
                    let label = if label.is_empty() { key.clone() } else { label };
                    (!key.is_empty()).then_some((key, label))
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SiteSettings {
    /// 空なら保存できない。
    pub(crate) version: String,
    pub(crate) settings: Value,
    pub(crate) options: SiteSettingsOptions,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SiteSettingsSaved {
    pub(crate) version: String,
    /// 変更後の全体。応答に無ければ `None`。
    pub(crate) settings: Option<Value>,
    /// サーバーが作り直している項目があるか。
    pub(crate) pending: bool,
}

/// 画面に出す失敗の種類。サーバーの文面や認証情報は持たない。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SiteSettingsError {
    /// ログイン情報が使えない。
    SignIn,
    /// サーバーが設定に対応していない。
    Unsupported,
    RateLimited {
        retry_after_seconds: Option<u64>,
    },
    Busy,
    Conflict {
        version: String,
        settings: Option<Value>,
    },
    Invalid {
        field: Option<String>,
    },
    Network,
    Server {
        status: u16,
    },
}

impl BmsIrClient {
    /// 対応を確かめてから設定を読む。非対応のサーバーは `Ok(None)`。
    pub(crate) async fn load_site_settings(
        &self,
        player_id: &str,
        game_token: &str,
    ) -> Result<Option<SiteSettings>, SiteSettingsError> {
        let login =
            self.post_once("/api/bmz-player/v1/login", player_id, game_token, Value::Null).await?;
        if login.pointer("/capabilities/game_settings").and_then(Value::as_bool) != Some(true) {
            return Ok(None);
        }
        let response = self
            .post_once("/api/bmz-player/v1/settings", player_id, game_token, Value::Null)
            .await?;
        let Some(settings) = response.get("settings").filter(|value| value.is_object()) else {
            return Err(SiteSettingsError::Server { status: 200 });
        };
        Ok(Some(SiteSettings {
            version: version_of(&response),
            settings: settings.clone(),
            options: SiteSettingsOptions::parse(response.get("options").unwrap_or(&Value::Null)),
        }))
    }

    /// 変えた項目だけを1回送る。失敗しても自動では送り直さない。
    pub(crate) async fn update_site_settings(
        &self,
        player_id: &str,
        game_token: &str,
        base_version: &str,
        changes: &Value,
    ) -> Result<SiteSettingsSaved, SiteSettingsError> {
        let response = self
            .post_once(
                "/api/bmz-player/v1/settings/update",
                player_id,
                game_token,
                serde_json::json!({ "base_version": base_version, "changes": changes }),
            )
            .await?;
        Ok(SiteSettingsSaved {
            version: version_of(&response),
            settings: response.get("settings").filter(|value| value.is_object()).cloned(),
            pending: response
                .get("pending")
                .and_then(Value::as_array)
                .is_some_and(|pending| !pending.is_empty()),
        })
    }

    /// 再試行しない POST。応答の本文は失敗の分類にだけ使う。
    async fn post_once(
        &self,
        path: &str,
        player_id: &str,
        game_token: &str,
        payload: Value,
    ) -> Result<Value, SiteSettingsError> {
        let player_id = parse_player_id(player_id).map_err(|_| SiteSettingsError::SignIn)?;
        let mut body = match payload {
            Value::Object(object) => object,
            _ => Map::new(),
        };
        body.insert("player_id".to_string(), Value::from(player_id));
        body.insert("game_token".to_string(), Value::from(game_token));
        let endpoint = self.endpoint(path).map_err(|_| SiteSettingsError::Network)?;
        let response = self
            .http
            .post(endpoint)
            .json(&Value::Object(body))
            .send()
            .await
            .map_err(|_| SiteSettingsError::Network)?;
        let status = response.status().as_u16();
        let retry_after = retry_after_header(&response);
        let bytes = response.bytes().await.map_err(|_| SiteSettingsError::Network)?;
        let json: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        match status {
            200..=299 if json.is_object() && json.get("ok") != Some(&Value::Bool(false)) => {
                Ok(json)
            }
            400 => Err(SiteSettingsError::Invalid { field: field_of(&json) }),
            401 => Err(SiteSettingsError::SignIn),
            404 => Err(SiteSettingsError::Unsupported),
            409 => {
                let data = json.get("data").unwrap_or(&Value::Null);
                Err(SiteSettingsError::Conflict {
                    version: [version_of(&json), version_of(data)]
                        .into_iter()
                        .find(|version| !version.is_empty())
                        .unwrap_or_default(),
                    settings: json
                        .get("settings")
                        .or_else(|| data.get("settings"))
                        .filter(|value| value.is_object())
                        .cloned(),
                })
            }
            429 => Err(SiteSettingsError::RateLimited {
                retry_after_seconds: retry_after.as_deref().and_then(parse_retry_after_seconds),
            }),
            503 => Err(SiteSettingsError::Busy),
            status => Err(SiteSettingsError::Server { status }),
        }
    }
}

fn version_of(value: &Value) -> String {
    value.get("version").and_then(Value::as_str).unwrap_or_default().to_string()
}

/// エラーの `field`。項目名の形のものだけを画面に出す。
fn field_of(json: &Value) -> Option<String> {
    let field = json.get("field").or_else(|| json.pointer("/data/field"))?.as_str()?;
    (!field.is_empty()
        && field.len() <= 64
        && field.bytes().all(|byte| byte.is_ascii_lowercase() || b"_.".contains(&byte)))
    .then(|| field.to_string())
}

#[cfg(test)]
mod tests {
    use super::super::test_server::{Reply, spawn_server};
    use super::*;

    const LOGIN: &str = r#"{"ok":true,"player_id":42,"capabilities":{"game_settings":true}}"#;

    fn reply(status: &'static str, body: &'static str) -> Reply {
        Reply { status, headers: &[], body }
    }

    fn request_body(request: &str) -> Value {
        serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
    }

    #[tokio::test]
    async fn server_without_the_capability_is_not_asked_for_settings() {
        for login in [
            r#"{"ok":true,"player_id":42}"#,
            r#"{"ok":true,"player_id":42,"capabilities":{"game_settings":false}}"#,
        ] {
            let (url, requests) = spawn_server(vec![reply("200 OK", login)]);
            let client = BmsIrClient::for_test(&url).unwrap();
            assert_eq!(client.load_site_settings("42", "token").await, Ok(None));
            assert!(requests.recv().unwrap().starts_with("POST /api/bmz-player/v1/login "));
            assert!(requests.try_recv().is_err());
        }
    }

    #[tokio::test]
    async fn loading_skips_unknown_and_missing_items() {
        let (url, _requests) = spawn_server(vec![
            reply("200 OK", LOGIN),
            reply(
                "200 OK",
                r#"{"ok":true,"format":9,"version":"v1","future":1,
                    "settings":{"folders":{"dan":false,"future":true},"future":{}},
                    "options":{"folder_limit":[50,"x",100],"lamp_tables":[{"key":"a","symbol":"sl","name":"Satellite","x":1},{}],
                    "client_rank_components":[{"key":"bmz"}]}}"#,
            ),
        ]);
        let client = BmsIrClient::for_test(&url).unwrap();

        let loaded = client.load_site_settings("42", "token").await.unwrap().unwrap();

        assert_eq!(loaded.version, "v1");
        assert_eq!(leaf(&loaded.settings, "folders", Some("dan")), Some(&Value::Bool(false)));
        assert_eq!(leaf(&loaded.settings, "rivals", Some("score")), None);
        assert_eq!(loaded.options.folder_limit, vec![50, 100]);
        assert_eq!(loaded.options.lamp_tables.len(), 1);
        assert_eq!(loaded.options.lamp_tables[0].label, "sl Satellite");
        assert_eq!(loaded.options.lamp_tables_max, None);
        assert!(loaded.options.minimum_percent.is_empty());
        assert_eq!(loaded.options.client_rank_components, vec![("bmz".into(), "bmz".into())]);
    }

    #[test]
    fn only_changed_leaves_are_sent() {
        let base = serde_json::json!({
            "folders": {"dan": false, "popular": false},
            "rivals": {"score": true, "folder_limit": 50},
            "lamp_recommend": {"table_keys": ["a"], "minimum_percent": 30},
            "client_rank_view": ["bmz"],
            "future": 1,
        });
        assert_eq!(changes(&base, &base), None);

        let mut draft = base.clone();
        draft["folders"]["dan"] = Value::Bool(true);
        draft["lamp_recommend"]["minimum_percent"] = Value::from(40);
        draft["client_rank_view"] = serde_json::json!(["bmz", "lr2"]);
        draft["future"] = Value::from(2);
        let sent = changes(&base, &draft).unwrap();

        assert_eq!(
            sent,
            serde_json::json!({
                "folders": {"dan": true},
                "lamp_recommend": {"minimum_percent": 40},
                "client_rank_view": ["bmz", "lr2"],
            })
        );
        let mut applied = base.clone();
        apply_changes(&mut applied, &sent);
        draft["future"] = Value::from(1);
        assert_eq!(applied, draft);
    }

    #[tokio::test]
    async fn update_sends_the_base_version_and_reads_pending() {
        let (url, requests) = spawn_server(vec![reply(
            "200 OK",
            r#"{"ok":true,"version":"v2","changed":["folders.dan"],"pending":["rivals"],"settings":{"folders":{"dan":true}}}"#,
        )]);
        let client = BmsIrClient::for_test(&url).unwrap();

        let saved = client
            .update_site_settings("42", "token", "v1", &serde_json::json!({"folders":{"dan":true}}))
            .await
            .unwrap();

        assert_eq!(saved.version, "v2");
        assert!(saved.pending);
        assert!(saved.settings.is_some());
        let request = requests.recv().unwrap();
        assert!(request.starts_with("POST /api/bmz-player/v1/settings/update "));
        assert_eq!(
            request_body(&request),
            serde_json::json!({
                "player_id": 42,
                "game_token": "token",
                "base_version": "v1",
                "changes": {"folders": {"dan": true}},
            })
        );
    }

    #[tokio::test]
    async fn failures_are_classified_without_resending() {
        let cases = [
            (
                reply(
                    "409 Conflict",
                    r#"{"ok":false,"error":"version_conflict","version":"v9","settings":{"folders":{}}}"#,
                ),
                SiteSettingsError::Conflict {
                    version: "v9".into(),
                    settings: Some(serde_json::json!({"folders": {}})),
                },
            ),
            (
                reply("401 Unauthorized", r#"{"error":"game_token_required"}"#),
                SiteSettingsError::SignIn,
            ),
            (
                Reply {
                    status: "429 Too Many Requests",
                    headers: &[("Retry-After", "120")],
                    body: r#"{"error":"rate_limited"}"#,
                },
                SiteSettingsError::RateLimited { retry_after_seconds: Some(120) },
            ),
            (reply("503 Service Unavailable", r#"{"error":"db_busy"}"#), SiteSettingsError::Busy),
            (
                reply("400 Bad Request", r#"{"error":"invalid_value","field":"folders.dan"}"#),
                SiteSettingsError::Invalid { field: Some("folders.dan".into()) },
            ),
            (
                reply("400 Bad Request", r#"{"error":"invalid_value","field":"<token>"}"#),
                SiteSettingsError::Invalid { field: None },
            ),
        ];
        for (response, expected) in cases {
            let (url, requests) = spawn_server(vec![response]);
            let client = BmsIrClient::for_test(&url).unwrap();
            let result =
                client.update_site_settings("42", "token", "v1", &serde_json::json!({})).await;
            assert_eq!(result, Err(expected));
            requests.recv().unwrap();
            assert!(requests.try_recv().is_err());
        }
    }
}
