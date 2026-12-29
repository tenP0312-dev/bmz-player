//! BMS-IR への新規登録（規約の取得と `register`）。
//!
//! 登録に使うのは Web と同じプレイヤー名とパスワードだけ。パスワードは
//! リクエストに載せるだけで、保存もログ出力もしない。成功の応答にしか出ない
//! game token は呼び出し側が credential store へ保存する。

use anyhow::{Context, Result, bail};
use reqwest::StatusCode;
use serde::Deserialize;

use super::BmsIrClient;

/// 名前の長さの上限（文字数）。サーバーの規則に合わせる。
pub const REGISTER_NAME_MAX_CHARS: usize = 64;
/// パスワードの長さ（文字数）。
pub const REGISTER_PASSWORD_MIN_CHARS: usize = 6;
pub const REGISTER_PASSWORD_MAX_CHARS: usize = 1024;

/// `GET /api/bmz-player/v1/terms` の応答。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BmsIrTerms {
    pub version: String,
    pub url: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub summary_ja: String,
}

impl BmsIrTerms {
    /// 表示する要点。日本語の UI では `summary_ja` を優先し、空なら `summary`。
    pub fn summary_for(&self, japanese: bool) -> &str {
        if japanese && !self.summary_ja.trim().is_empty() {
            self.summary_ja.trim()
        } else {
            self.summary.trim()
        }
    }
}

/// 登録成功の応答。`game_token` はこの応答にしか出ない。
#[derive(Clone, PartialEq, Eq)]
pub struct BmsIrRegistration {
    pub player_id: u64,
    pub player_name: String,
    pub game_token: String,
}

impl std::fmt::Debug for BmsIrRegistration {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BmsIrRegistration")
            .field("player_id", &self.player_id)
            .field("player_name", &self.player_name)
            .field("game_token", &"<redacted>")
            .finish()
    }
}

/// 登録 API が返すエラー。表示の文は呼び出し側が言語ごとに作る。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BmsIrRegisterError {
    InvalidName,
    WeakPassword,
    /// 規約の版が無い・古い。`current` があれば取り直した版。
    TermsRequired {
        current: Option<String>,
    },
    HttpsRequired,
    InvalidJson,
    RegistrationClosed,
    RateLimited {
        retry_after_secs: Option<u64>,
    },
    DbBusy,
    /// 上のどれでもない応答。サーバーの文は載せない。
    Other {
        status: u16,
    },
}

impl BmsIrRegisterError {
    /// 言語ファイルのキー。
    pub fn message_key(&self) -> &'static str {
        match self {
            Self::InvalidName => "ir-register-error-invalid-name",
            Self::WeakPassword => "ir-register-error-weak-password",
            Self::TermsRequired { .. } => "ir-register-error-terms-required",
            Self::HttpsRequired => "ir-register-error-https-required",
            Self::InvalidJson => "ir-register-error-other",
            Self::RegistrationClosed => "ir-register-error-closed",
            Self::RateLimited { .. } => "ir-register-error-rate-limited",
            Self::DbBusy => "ir-register-error-db-busy",
            Self::Other { .. } => "ir-register-error-other",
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

impl std::fmt::Display for BmsIrRegisterError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidName => formatter.write_str("BMS-IR register: invalid name"),
            Self::WeakPassword => formatter.write_str("BMS-IR register: weak password"),
            Self::TermsRequired { .. } => formatter.write_str("BMS-IR register: terms required"),
            Self::HttpsRequired => formatter.write_str("BMS-IR register: HTTPS required"),
            Self::InvalidJson => formatter.write_str("BMS-IR register: invalid request"),
            Self::RegistrationClosed => formatter.write_str("BMS-IR register: registration closed"),
            Self::RateLimited { .. } => match self.retry_after_minutes() {
                Some(minutes) => write!(
                    formatter,
                    "BMS-IR register: rate limited, wait about {minutes} more minute(s)"
                ),
                None => formatter.write_str("BMS-IR register: rate limited, wait a while"),
            },
            Self::DbBusy => formatter.write_str("BMS-IR register: server busy"),
            Self::Other { status } => write!(formatter, "BMS-IR register failed (HTTP {status})"),
        }
    }
}

impl std::error::Error for BmsIrRegisterError {}

/// `error` の連鎖から登録エラーを取り出す。
pub fn register_error_from(error: &anyhow::Error) -> Option<&BmsIrRegisterError> {
    error.chain().find_map(|cause| cause.downcast_ref::<BmsIrRegisterError>())
}

#[derive(Debug, Deserialize)]
struct TermsResponse {
    ok: bool,
    #[serde(flatten)]
    terms: BmsIrTerms,
}

#[derive(Debug, Deserialize)]
struct RegisterResponse {
    ok: bool,
    player_id: u64,
    #[serde(default)]
    player_name: String,
    game_token: String,
}

#[derive(Debug, Default, Deserialize)]
struct RegisterErrorBody {
    #[serde(default)]
    error: String,
    #[serde(default)]
    current_terms_version: Option<String>,
    #[serde(default)]
    retry_after: Option<u64>,
}

/// 入力を送る前に確かめる。サーバーの規則（空・空白だけ・64 文字超・制御文字）と同じ。
pub fn validate_register_name(name: &str) -> Result<(), BmsIrRegisterError> {
    let count = name.chars().count();
    if name.trim().is_empty()
        || count > REGISTER_NAME_MAX_CHARS
        || name.chars().any(char::is_control)
    {
        return Err(BmsIrRegisterError::InvalidName);
    }
    Ok(())
}

/// パスワードの長さ（6 文字以上 1024 文字以下）。
pub fn validate_register_password(password: &str) -> Result<(), BmsIrRegisterError> {
    let count = password.chars().count();
    if !(REGISTER_PASSWORD_MIN_CHARS..=REGISTER_PASSWORD_MAX_CHARS).contains(&count) {
        return Err(BmsIrRegisterError::WeakPassword);
    }
    Ok(())
}

pub(super) fn platform_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

pub(super) fn is_loopback_host(url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

fn parse_retry_after_header(value: Option<&str>) -> Option<u64> {
    value.and_then(crate::ir::http_error::parse_retry_after_seconds)
}

fn classify_register_error(
    status: StatusCode,
    body: &[u8],
    retry_after_header: Option<&str>,
) -> BmsIrRegisterError {
    let parsed: RegisterErrorBody = serde_json::from_slice(body).unwrap_or_default();
    match parsed.error.as_str() {
        "invalid_name" => BmsIrRegisterError::InvalidName,
        "weak_password" => BmsIrRegisterError::WeakPassword,
        "terms_required" => {
            BmsIrRegisterError::TermsRequired { current: parsed.current_terms_version }
        }
        "https_required" => BmsIrRegisterError::HttpsRequired,
        "invalid_json" => BmsIrRegisterError::InvalidJson,
        "registration_closed" => BmsIrRegisterError::RegistrationClosed,
        "rate_limited" => BmsIrRegisterError::RateLimited {
            retry_after_secs: parsed
                .retry_after
                .or_else(|| parse_retry_after_header(retry_after_header)),
        },
        "db_busy" => BmsIrRegisterError::DbBusy,
        _ if status == StatusCode::TOO_MANY_REQUESTS => BmsIrRegisterError::RateLimited {
            retry_after_secs: parsed
                .retry_after
                .or_else(|| parse_retry_after_header(retry_after_header)),
        },
        _ if status == StatusCode::SERVICE_UNAVAILABLE => BmsIrRegisterError::DbBusy,
        _ => BmsIrRegisterError::Other { status: status.as_u16() },
    }
}

impl BmsIrClient {
    /// 現在の規約（版・全文の URL・要点）を取る。認証は要らない。
    pub async fn fetch_terms(&self) -> Result<BmsIrTerms> {
        let response = self
            .http
            .get(self.endpoint("/api/bmz-player/v1/terms")?)
            .send()
            .await
            .context("failed to send BMS-IR terms request")?;
        let status = response.status();
        let body = response.bytes().await.context("failed to read BMS-IR terms response")?;
        if !status.is_success() {
            bail!("BMS-IR terms request failed (HTTP {})", status.as_u16());
        }
        let decoded: TermsResponse =
            serde_json::from_slice(&body).context("failed to decode BMS-IR terms response")?;
        if !decoded.ok || decoded.terms.version.trim().is_empty() {
            bail!("BMS-IR terms response is not valid");
        }
        Ok(decoded.terms)
    }

    /// 新しく登録する。`terms_version` は利用者が同意した版。
    ///
    /// パスワードを平文で送らないよう、HTTPS 以外（ローカルの結合確認用の
    /// loopback を除く）では何も送らずに失敗する。
    pub async fn register(
        &self,
        player_name: &str,
        password: &str,
        terms_version: &str,
    ) -> Result<BmsIrRegistration> {
        validate_register_name(player_name)?;
        validate_register_password(password)?;
        if terms_version.trim().is_empty() {
            return Err(BmsIrRegisterError::TermsRequired { current: None }.into());
        }
        if self.base_url.scheme() != "https" && !is_loopback_host(&self.base_url) {
            return Err(BmsIrRegisterError::HttpsRequired.into());
        }
        let response = self
            .http
            .post(self.endpoint("/api/bmz-player/v1/register")?)
            .json(&serde_json::json!({
                "player_name": player_name,
                "password": password,
                "terms_version": terms_version,
                "client": {
                    "name": "BMZ",
                    "version": env!("CARGO_PKG_VERSION"),
                    "platform": platform_name(),
                },
            }))
            .send()
            .await
            .map_err(|error| {
                // reqwest のエラーは URL だけを含み、本文（パスワード）は含まない。
                anyhow::Error::new(error.without_url())
                    .context("failed to send BMS-IR register request")
            })?;
        let status = response.status();
        let retry_after = crate::ir::http_error::retry_after_header(&response);
        let body = response.bytes().await.context("failed to read BMS-IR register response")?;
        if status != StatusCode::CREATED && !status.is_success() {
            return Err(classify_register_error(status, &body, retry_after.as_deref()).into());
        }
        let decoded: RegisterResponse =
            serde_json::from_slice(&body).context("failed to decode BMS-IR register response")?;
        if !decoded.ok || decoded.game_token.trim().is_empty() {
            bail!("BMS-IR register response is not valid");
        }
        Ok(BmsIrRegistration {
            player_id: decoded.player_id,
            player_name: if decoded.player_name.trim().is_empty() {
                player_name.trim().to_string()
            } else {
                decoded.player_name
            },
            game_token: decoded.game_token,
        })
    }
}

#[cfg(test)]
mod tests;
