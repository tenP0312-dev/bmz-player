//! login 応答の `capabilities`。起動中はアカウントごとに覚えて、login を繰り返さない。
//!
//! 追加の窓口は、ここで対応を確かめられたときだけ使う。

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use serde_json::{Map, Value};

use super::site_settings::SiteSettingsError;
use super::{BmsIrClient, parse_player_id};
use crate::config::profile_config::IrConfig;
use crate::ir::http_error::{parse_retry_after_seconds, retry_after_header};
use crate::ir::provider_key::primary_provider_config;
use crate::ir::table::RianTableIdentity;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Capabilities {
    pub(crate) notices: bool,
    pub(crate) tables_only: bool,
}

/// 覚える単位。ログインし直すと変わる。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct AccountKey {
    pub(crate) base_url: String,
    pub(crate) account_id: String,
    pub(crate) last_login_at: Option<i64>,
}

impl AccountKey {
    /// ログイン中の BMS-IR のアカウント。未ログインや別の IR なら `None`。
    pub(crate) fn from_ir_config(config: &IrConfig) -> Option<(RianTableIdentity, Self)> {
        let identity = RianTableIdentity::from_ir_config(config)?;
        if !super::is_bms_ir_provider(&identity.provider_key) {
            return None;
        }
        let key = Self {
            base_url: identity.base_url.clone(),
            account_id: identity.account_id.clone(),
            last_login_at: primary_provider_config(config)?.last_login_at,
        };
        Some((identity, key))
    }
}

static KNOWN: LazyLock<Mutex<HashMap<AccountKey, Capabilities>>> = LazyLock::new(Mutex::default);
/// 同時に始まった取得が login を2回送らないようにする。
static FETCHING: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);

/// 確かめ済みの対応状況。まだ確かめていなければ `None`。通信しない。
pub(crate) fn known(key: &AccountKey) -> Option<Capabilities> {
    KNOWN.lock().unwrap_or_else(|error| error.into_inner()).get(key).copied()
}

/// `status` と本文。分類は呼び出し側で行う。
pub(super) struct RawResponse {
    pub(super) status: u16,
    pub(super) retry_after_seconds: Option<u64>,
    pub(super) json: Value,
}

impl RawResponse {
    pub(super) fn is_success(&self) -> bool {
        matches!(self.status, 200..=299)
            && self.json.is_object()
            && self.json.get("ok") != Some(&Value::Bool(false))
    }
}

impl BmsIrClient {
    /// 覚えていればそれを返し、無ければ login で確かめる。失敗は覚えない。
    pub(crate) async fn capabilities(
        &self,
        key: &AccountKey,
        player_id: &str,
        game_token: &str,
    ) -> Result<Capabilities, SiteSettingsError> {
        let _fetching = FETCHING.lock().await;
        if let Some(capabilities) = known(key) {
            return Ok(capabilities);
        }
        let response =
            self.post_raw("/api/bmz-player/v1/login", player_id, game_token, None).await?;
        if !response.is_success() {
            return Err(match response.status {
                401 => SiteSettingsError::SignIn,
                429 => SiteSettingsError::RateLimited {
                    retry_after_seconds: response.retry_after_seconds,
                },
                503 => SiteSettingsError::Busy,
                status => SiteSettingsError::Server { status },
            });
        }
        let flag = |name: &str| {
            response.json.pointer(&format!("/capabilities/{name}")).and_then(Value::as_bool)
                == Some(true)
        };
        let capabilities =
            Capabilities { notices: flag("notices"), tables_only: flag("tables_only") };
        KNOWN.lock().unwrap_or_else(|error| error.into_inner()).insert(key.clone(), capabilities);
        Ok(capabilities)
    }

    /// 再試行しない POST。認証情報を足して送る。
    pub(super) async fn post_raw(
        &self,
        path: &str,
        player_id: &str,
        game_token: &str,
        payload: Option<Value>,
    ) -> Result<RawResponse, SiteSettingsError> {
        let player_id = parse_player_id(player_id).map_err(|_| SiteSettingsError::SignIn)?;
        let mut body = match payload {
            Some(Value::Object(object)) => object,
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
        self.note_login(player_id, game_token, response.status());
        let status = response.status().as_u16();
        let retry_after_seconds =
            retry_after_header(&response).as_deref().and_then(parse_retry_after_seconds);
        let bytes = response.bytes().await.map_err(|_| SiteSettingsError::Network)?;
        let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Ok(RawResponse { status, retry_after_seconds, json })
    }
}
