//! ID とパスワードで BMZ 専用の鍵を受け取る `token` と、鍵を無効にする
//! `token/revoke`。
//!
//! パスワードはリクエストに載せるだけで、保存もログ出力もしない。エラーには
//! サーバーが返した本文や JSON の読み取りエラーを含めない（送った値が写って
//! いても外へ出さないため）。

use serde::Deserialize;

use super::register::{is_loopback_host, platform_name};
use super::{BMS_IR_PROVIDER, BmsIrClient, parse_player_id};
use crate::ir::http_error::{parse_retry_after_seconds, retry_after_header};
use crate::ir::types::{IrAuthTokens, IrPlayerInfo};

/// `token` が出す鍵の頭。これで始まらない保存値は、今までのゲーム用トークン。
const BMZ_KEY_PREFIX: &str = "bmzk1_";

/// 保存してある値が `token` で受け取った鍵か。
pub(crate) fn is_bmz_key(value: &str) -> bool {
    value.starts_with(BMZ_KEY_PREFIX)
}

/// `token` / `token/revoke` の失敗。表示の文は呼び出し側が言語ごとに作る。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BmsIrTokenError {
    InvalidId,
    /// ID かパスワードが違う（401）。
    InvalidCredentials,
    HttpsRequired,
    RateLimited {
        retry_after_secs: Option<u64>,
    },
    DbBusy,
    /// 窓口がまだ無いサーバー（404）。
    Unavailable,
    Network,
    /// 上のどれでもない応答。
    Other {
        status: u16,
    },
}

impl BmsIrTokenError {
    /// 言語ファイルのキー。
    pub fn message_key(&self) -> &'static str {
        match self {
            Self::InvalidId => "ir-login-error-id",
            Self::InvalidCredentials => "ir-login-error-credentials",
            Self::HttpsRequired => "ir-login-error-https-required",
            Self::RateLimited { retry_after_secs: Some(_) } => "ir-login-error-rate-limited",
            Self::RateLimited { retry_after_secs: None } => "ir-login-error-rate-limited-unknown",
            Self::DbBusy => "ir-login-error-db-busy",
            Self::Unavailable => "ir-login-error-unavailable",
            Self::Network => "ir-login-error-network",
            Self::Other { .. } => "ir-login-error-other",
        }
    }

    /// 「あと N 分」の N。1 分未満は 1 に切り上げる。
    pub fn retry_after_minutes(&self) -> Option<u64> {
        match self {
            Self::RateLimited { retry_after_secs: Some(secs) } => Some(secs.div_ceil(60).max(1)),
            _ => None,
        }
    }
}

impl std::fmt::Display for BmsIrTokenError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidId => formatter.write_str("BMS-IR ID must be a positive integer"),
            Self::InvalidCredentials => formatter.write_str("BMS-IR login: wrong ID or password"),
            Self::HttpsRequired => formatter.write_str("BMS-IR login: HTTPS required"),
            Self::RateLimited { .. } => match self.retry_after_minutes() {
                Some(minutes) => write!(
                    formatter,
                    "BMS-IR login: rate limited, wait about {minutes} more minute(s)"
                ),
                None => formatter.write_str("BMS-IR login: rate limited, wait a while"),
            },
            Self::DbBusy => formatter.write_str("BMS-IR login: server busy"),
            Self::Unavailable => {
                formatter.write_str("BMS-IR does not support logging in with a password yet")
            }
            Self::Network => formatter.write_str("BMS-IR login: could not reach the server"),
            Self::Other { status } => write!(formatter, "BMS-IR login failed (HTTP {status})"),
        }
    }
}

impl std::error::Error for BmsIrTokenError {}

#[derive(Deserialize)]
struct TokenResponse {
    ok: bool,
    player_id: u64,
    #[serde(default)]
    player_name: String,
    game_token: String,
}

#[derive(Default, Deserialize)]
struct TokenErrorBody {
    #[serde(default)]
    error: String,
    #[serde(default)]
    retry_after: Option<u64>,
}

fn classify(status: u16, body: &[u8], retry_after_header: Option<&str>) -> BmsIrTokenError {
    let parsed: TokenErrorBody = serde_json::from_slice(body).unwrap_or_default();
    let rate_limited = || BmsIrTokenError::RateLimited {
        retry_after_secs: parsed
            .retry_after
            .or_else(|| retry_after_header.and_then(parse_retry_after_seconds)),
    };
    match (status, parsed.error.as_str()) {
        (404, _) => BmsIrTokenError::Unavailable,
        (401, _) => BmsIrTokenError::InvalidCredentials,
        (429, _) => rate_limited(),
        (503, _) => BmsIrTokenError::DbBusy,
        (400, "https_required") => BmsIrTokenError::HttpsRequired,
        _ => BmsIrTokenError::Other { status },
    }
}

impl BmsIrClient {
    /// パスワードを平文で送らないよう、HTTPS 以外（ローカルの結合確認用の
    /// loopback を除く）では何も送らない。
    async fn post_secret(
        &self,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<Vec<u8>, BmsIrTokenError> {
        if self.base_url.scheme() != "https" && !is_loopback_host(&self.base_url) {
            return Err(BmsIrTokenError::HttpsRequired);
        }
        let endpoint = self.endpoint(path).map_err(|_| BmsIrTokenError::Network)?;
        let response = self
            .http
            .post(endpoint)
            .json(body)
            .send()
            .await
            .map_err(|_| BmsIrTokenError::Network)?;
        let status = response.status();
        let retry_after = retry_after_header(&response);
        let body = response.bytes().await.map_err(|_| BmsIrTokenError::Network)?;
        if !status.is_success() {
            return Err(classify(status.as_u16(), &body, retry_after.as_deref()));
        }
        Ok(body.to_vec())
    }

    /// ID とパスワードで鍵を受け取り、保存する形にして返す。`password` には、
    /// 保存してある今のゲーム用トークンも入れられる（引きかえ）。
    pub async fn issue_token(
        &self,
        player_id: &str,
        password: &str,
    ) -> Result<IrAuthTokens, BmsIrTokenError> {
        let player_id = parse_player_id(player_id).map_err(|_| BmsIrTokenError::InvalidId)?;
        let body = self
            .post_secret(
                "/api/bmz-player/v1/token",
                &serde_json::json!({
                    "player_id": player_id,
                    "password": password,
                    "client": {
                        "name": "BMZ",
                        "version": env!("CARGO_PKG_VERSION"),
                        "platform": platform_name(),
                    },
                }),
            )
            .await?;
        let invalid = BmsIrTokenError::Other { status: 200 };
        let decoded: TokenResponse = serde_json::from_slice(&body).map_err(|_| invalid)?;
        // 鍵でない値は保存しない。
        if !decoded.ok || decoded.player_id != player_id || !is_bmz_key(&decoded.game_token) {
            return Err(invalid);
        }
        let name = decoded.player_name.trim();
        Ok(IrAuthTokens {
            provider_key: BMS_IR_PROVIDER.to_string(),
            access_token: decoded.game_token,
            refresh_token: String::new(),
            expires_at: None,
            player: IrPlayerInfo {
                id: player_id.to_string(),
                email: None,
                display_name: Some(if name.is_empty() {
                    player_id.to_string()
                } else {
                    name.to_string()
                }),
            },
        })
    }

    /// 鍵を無効にする。すでに無効（401）なら成功とする。送るのは1回だけ。
    pub async fn revoke_token(
        &self,
        player_id: &str,
        game_token: &str,
    ) -> Result<(), BmsIrTokenError> {
        let player_id = parse_player_id(player_id).map_err(|_| BmsIrTokenError::InvalidId)?;
        let body = serde_json::json!({ "player_id": player_id, "game_token": game_token });
        match self.post_secret("/api/bmz-player/v1/token/revoke", &body).await {
            Ok(_) | Err(BmsIrTokenError::InvalidCredentials) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests;
