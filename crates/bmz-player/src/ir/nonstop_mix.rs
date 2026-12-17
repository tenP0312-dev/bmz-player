//! BMS-IR の NONSTOP MIX API のクライアント。
//!
//! `POST <BMS-IR>/new/api/oraja/nonstop_mix.json` へ、`action` ごとの JSON を送る
//! （list / get / publish / unpublish / submit_score / ranking）。認証は BMS-IR のログインと同じ
//! `player_id` と `game_token`。通信の失敗や断りは [`NonstopIrError`] で返し、ローカルの
//! プレイ・保存には影響させない。
//!
//! - 名乗り: HTTP `User-Agent: BMZ-Player-BMSIR/<version>` と、本文の `client_version`
//!   （どちらも BMZ のパッケージの版。空白を含まず64文字まで）。
//! - 書き込み（publish / unpublish / submit_score）は自動で再送しない。二重に登録しないため。
//! - 曲フォルダごとの IR 停止（[`super::folder_privacy`]）に従い、止めた曲を含むセットは
//!   publish / submit_score で送らない。
//! - game_token はログ・エラー・`Debug` に出さない。

use std::path::PathBuf;
use std::time::Duration;

use bmz_nonstop::ir_recipe::IrRecipe;
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::bms_ir::fixed_base_url;
use super::http_error::retry_after_header;

pub const NONSTOP_MIX_PATH: &str = "/new/api/oraja/nonstop_mix.json";
/// 応答の上限（バイト）。
pub const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
/// 送る本文の上限。サーバーは 640KiB を超えると 413 で断る。
pub const MAX_REQUEST_BYTES: usize = 600 * 1024;
pub const MAX_PAGE_SIZE: u32 = 50;
const MAX_CLIENT_VERSION: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NonstopIrError {
    /// BMS-IR にログインしていない（publish / unpublish / submit_score / 自分のセット一覧）。
    LoginRequired,
    /// ログイン情報が違う、または期限切れ。IR の設定を見直す。
    AuthenticationFailed,
    /// このクライアントの版ではスコアを受け付けない。更新が必要。再試行しない。
    ClientNotAllowed,
    NotOwner,
    NotFound,
    /// 公開済みの版と遊んだ内容が違う。セットを取り直す。
    RevisionMismatch,
    TooManySets,
    TooManyRevisions,
    TooLarge,
    RateLimited {
        retry_after_seconds: Option<u64>,
    },
    DbBusy,
    InvalidRecipe,
    InvalidScore,
    InvalidRequest,
    Unsupported,
    /// 404 で JSON が返らない。このサーバーはノンストップミックスに未対応。
    ServerUnsupported,
    /// 曲フォルダごとの IR 停止に当たる曲がある。
    FolderDisabled,
    Server(String),
    Transport(String),
    BadResponse(String),
    Local(String),
}

impl std::fmt::Display for NonstopIrError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LoginRequired => f.write_str("BMS-IR login is required"),
            Self::AuthenticationFailed => f.write_str("BMS-IR authentication failed"),
            Self::ClientNotAllowed => {
                f.write_str("this player version is not allowed to submit scores")
            }
            Self::NotOwner => f.write_str("only the owner can change this set"),
            Self::NotFound => f.write_str("the set was not found"),
            Self::RevisionMismatch => {
                f.write_str("the set was updated or differs from the published revision")
            }
            Self::TooManySets => f.write_str("too many published sets"),
            Self::TooManyRevisions => f.write_str("too many revisions for this set"),
            Self::TooLarge => f.write_str("the request is too large"),
            Self::RateLimited { retry_after_seconds } => match retry_after_seconds {
                Some(s) => write!(f, "rate limited (retry after {s}s)"),
                None => f.write_str("rate limited"),
            },
            Self::DbBusy => f.write_str("the server is busy"),
            Self::InvalidRecipe => f.write_str("the recipe was refused by BMS-IR"),
            Self::InvalidScore => f.write_str("the score was refused by BMS-IR"),
            Self::InvalidRequest => f.write_str("the request was refused by BMS-IR"),
            Self::Unsupported => f.write_str("BMS-IR does not support this request"),
            Self::ServerUnsupported => {
                f.write_str("this server does not support nonstop mixes yet")
            }
            Self::FolderDisabled => {
                f.write_str("IR communication is disabled for a song folder of this set")
            }
            Self::Server(m) => write!(f, "BMS-IR returned an error: {m}"),
            Self::Transport(m) => write!(f, "network error: {m}"),
            Self::BadResponse(m) => write!(f, "unexpected response from BMS-IR: {m}"),
            Self::Local(m) => write!(f, "cannot send: {m}"),
        }
    }
}

impl std::error::Error for NonstopIrError {}

impl NonstopIrError {
    /// 同じ内容を送り直しても通らない。自動の再送・再試行をやめる。
    pub fn is_permanent(&self) -> bool {
        !matches!(
            self,
            Self::RateLimited { .. } | Self::DbBusy | Self::Transport(_) | Self::Server(_)
        )
    }

    fn from_code(code: &str, retry_after_seconds: Option<u64>) -> Self {
        match code {
            "authentication_failed" => Self::AuthenticationFailed,
            "client_not_allowed" => Self::ClientNotAllowed,
            "not_owner" => Self::NotOwner,
            "not_found" => Self::NotFound,
            "revision_mismatch" => Self::RevisionMismatch,
            "too_many_sets" => Self::TooManySets,
            "too_many_revisions" => Self::TooManyRevisions,
            "rate_limited" => Self::RateLimited { retry_after_seconds },
            "db_busy" => Self::DbBusy,
            "invalid_recipe" => Self::InvalidRecipe,
            "invalid_score" => Self::InvalidScore,
            "invalid_request" => Self::InvalidRequest,
            "unsupported" => Self::Unsupported,
            other => Self::Server(other.chars().take(80).collect()),
        }
    }
}

/// BMZ が名乗る版。パッケージの版から空白を除き、64文字までにする。
pub fn client_version() -> String {
    normalize_client_version(env!("CARGO_PKG_VERSION"))
}

fn normalize_client_version(version: &str) -> String {
    version.chars().filter(|c| !c.is_whitespace()).take(MAX_CLIENT_VERSION).collect()
}

pub fn user_agent(version: &str) -> String {
    format!("BMZ-Player-BMSIR/{version}")
}

#[derive(Clone)]
pub struct NonstopIrAuth {
    player_id: u64,
    game_token: String,
}

impl NonstopIrAuth {
    pub fn new(player_id: &str, game_token: &str) -> Result<Self, NonstopIrError> {
        let player_id = player_id
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|id| *id > 0)
            .ok_or(NonstopIrError::LoginRequired)?;
        if game_token.trim().is_empty() {
            return Err(NonstopIrError::LoginRequired);
        }
        Ok(Self { player_id, game_token: game_token.to_string() })
    }
}

impl std::fmt::Debug for NonstopIrAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NonstopIrAuth")
            .field("player_id", &self.player_id)
            .field("game_token", &"<redacted>")
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListSort {
    #[default]
    New,
    Popular,
    Mine,
}

impl ListSort {
    fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Popular => "popular",
            Self::Mine => "mine",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ListQuery {
    pub query: String,
    /// `beat-7k` など。空なら全て。
    pub mode: String,
    pub sort: ListSort,
    pub page: u32,
    pub page_size: u32,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SummaryTrack {
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub md5: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SetSummary {
    pub id: String,
    #[serde(default)]
    pub revision: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub author_name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub track_count: u32,
    #[serde(default)]
    pub duration_ms: i64,
    #[serde(default)]
    pub plays: u64,
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub own: bool,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub tracks: Vec<SummaryTrack>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListPage {
    pub total: u64,
    pub sets: Vec<SetSummary>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemoteSet {
    pub id: String,
    pub revision: u32,
    pub author_name: String,
    pub own: bool,
    pub recipe: IrRecipe,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    pub id: String,
    pub revision: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TrackScore {
    pub sha256: String,
    pub notes: u32,
    /// PG, GR, GD, BD, PR, MS の順。
    pub judges: [u32; 6],
    pub unreached: u32,
}

/// 通しプレイの結果。`finished` は常に true（途中までは送らない）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreSubmission {
    pub id: String,
    pub revision: u32,
    pub identity: String,
    pub notes: u32,
    pub ex_score: u32,
    /// BMS-IR のクリア種別（0 NO PLAY … 10 MAX）。
    pub clear: u8,
    pub gauge: u8,
    pub bad_poor: u32,
    pub max_combo: u32,
    pub tracks: Vec<TrackScore>,
}

impl ScoreSubmission {
    fn validate(&self) -> Result<(), NonstopIrError> {
        let local = |m: &str| Err(NonstopIrError::Local(m.to_string()));
        if self.id.trim().is_empty() || self.identity.len() != 64 {
            return local("the set is not linked to a published revision");
        }
        if self.notes == 0 {
            return local("the set has no notes");
        }
        if self.ex_score > self.notes.saturating_mul(2) {
            return local("the EX score is higher than the maximum");
        }
        if self.clear > 10 {
            return local("unknown clear type");
        }
        let total: u64 = self.tracks.iter().map(|t| u64::from(t.notes)).sum();
        if self.tracks.is_empty() || total != u64::from(self.notes) {
            return local("the per-song notes do not add up");
        }
        Ok(())
    }

    fn to_body(&self) -> Value {
        json!({
            "id": self.id,
            "revision": self.revision,
            "identity": self.identity,
            "finished": true,
            "notes": self.notes,
            "max_ex_score": u64::from(self.notes) * 2,
            "ex_score": self.ex_score,
            "clear": self.clear,
            "gauge": self.gauge,
            "bad_poor": self.bad_poor,
            "max_combo": self.max_combo,
            "tracks": self.tracks,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreResult {
    pub rank: u32,
    /// IR に残っている自己ベスト（EX スコア）。サーバーが返したとき。
    pub best_ex_score: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RankingEntry {
    #[serde(default)]
    pub player_name: String,
    #[serde(default)]
    pub ex_score: u32,
    #[serde(default)]
    pub max_ex_score: u32,
    #[serde(default)]
    pub clear: u8,
    #[serde(default)]
    pub bad_poor: u32,
    #[serde(default)]
    pub played_at: i64,
}

#[derive(Clone)]
pub struct NonstopIrClient {
    endpoint: Url,
    http: reqwest::Client,
    client_version: String,
    auth: Option<NonstopIrAuth>,
    profile_root: Option<PathBuf>,
}

impl std::fmt::Debug for NonstopIrClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NonstopIrClient")
            .field("endpoint", &self.endpoint.as_str())
            .field("client_version", &self.client_version)
            .field("auth", &self.auth)
            .finish()
    }
}

impl NonstopIrClient {
    /// 今の BMS-IR の設定のサーバーへ向けるクライアント。
    pub fn new(base_url: &str) -> Result<Self, NonstopIrError> {
        let base = fixed_base_url(Some(base_url))
            .map_err(|e| NonstopIrError::Local(format!("invalid BMS-IR address: {e}")))?;
        Self::with_options(&base, &client_version(), Duration::from_secs(20))
    }

    pub(crate) fn with_options(
        base_url: &str,
        version: &str,
        timeout: Duration,
    ) -> Result<Self, NonstopIrError> {
        let version = normalize_client_version(version);
        let mut base = Url::parse(base_url.trim())
            .map_err(|e| NonstopIrError::Local(format!("invalid BMS-IR address: {e}")))?;
        base.set_query(None);
        base.set_fragment(None);
        let endpoint = base
            .join(NONSTOP_MIX_PATH)
            .map_err(|e| NonstopIrError::Local(format!("invalid BMS-IR address: {e}")))?;
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .user_agent(user_agent(&version))
            .redirect(super::credentials::same_origin_redirects())
            .build()
            .map_err(|e| NonstopIrError::Local(format!("failed to build the HTTP client: {e}")))?;
        Ok(Self { endpoint, http, client_version: version, auth: None, profile_root: None })
    }

    pub fn with_auth(mut self, auth: NonstopIrAuth) -> Self {
        self.auth = Some(auth);
        self
    }

    /// 曲フォルダごとの IR 停止を調べるプロファイル。無いときは調べない（テスト用）。
    pub fn with_profile_root(mut self, profile_root: PathBuf) -> Self {
        self.profile_root = Some(profile_root);
        self
    }

    pub fn is_logged_in(&self) -> bool {
        self.auth.is_some()
    }

    /// 止めた曲フォルダの曲が1つでもあれば `FolderDisabled`。
    fn ensure_folders_allow(&self, sha256s: &[String]) -> Result<(), NonstopIrError> {
        let Some(root) = &self.profile_root else {
            return Ok(());
        };
        for sha in sha256s {
            match super::folder_privacy::check_chart(root, None, Some(sha), None) {
                Ok(()) => {}
                Err(error) if error.is::<super::folder_privacy::FolderIrDisabled>() => {
                    return Err(NonstopIrError::FolderDisabled);
                }
                // 方針を読めないときは送らない（止めているかもしれない）。
                Err(_) => return Err(NonstopIrError::FolderDisabled),
            }
        }
        Ok(())
    }

    async fn call(
        &self,
        action: &str,
        mut body: Value,
        auth: Auth,
    ) -> Result<Value, NonstopIrError> {
        if auth == Auth::Required && self.auth.is_none() {
            return Err(NonstopIrError::LoginRequired);
        }
        let object = body.as_object_mut().expect("a request body is an object");
        object.insert("action".to_string(), json!(action));
        object.insert("client_version".to_string(), json!(self.client_version));
        if let Some(auth) = &self.auth {
            object.insert("player_id".to_string(), json!(auth.player_id));
            object.insert("game_token".to_string(), json!(auth.game_token));
        }
        let bytes = serde_json::to_vec(&body)
            .map_err(|e| NonstopIrError::Local(format!("failed to encode the request: {e}")))?;
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err(NonstopIrError::TooLarge);
        }
        let response = self
            .http
            .post(self.endpoint.clone())
            .header(reqwest::header::CONTENT_TYPE, "application/json; charset=utf-8")
            .body(bytes)
            .send()
            .await
            .map_err(|e| NonstopIrError::Transport(describe_transport(&e)))?;
        let status = response.status();
        let retry_after = retry_after_header(&response)
            .and_then(|v| super::http_error::parse_retry_after_seconds(&v));
        if response.content_length().is_some_and(|len| len > MAX_RESPONSE_BYTES as u64) {
            return Err(NonstopIrError::BadResponse("the response is too large".into()));
        }
        let mut response = response;
        let mut collected = Vec::new();
        while let Some(chunk) =
            response.chunk().await.map_err(|e| NonstopIrError::Transport(describe_transport(&e)))?
        {
            if collected.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err(NonstopIrError::BadResponse("the response is too large".into()));
            }
            collected.extend_from_slice(&chunk);
        }
        decode(status, &collected, retry_after)
    }

    pub async fn list(&self, query: &ListQuery) -> Result<ListPage, NonstopIrError> {
        let auth = if query.sort == ListSort::Mine { Auth::Required } else { Auth::Optional };
        let body = json!({
            "query": query.query.chars().take(80).collect::<String>(),
            "mode": query.mode,
            "sort": query.sort.as_str(),
            "page": query.page,
            "page_size": query.page_size.clamp(1, MAX_PAGE_SIZE),
        });
        let value = self.call("list", body, auth).await?;
        let sets = value
            .get("sets")
            .cloned()
            .map(serde_json::from_value::<Vec<SetSummary>>)
            .transpose()
            .map_err(|e| NonstopIrError::BadResponse(e.to_string()))?
            .ok_or_else(|| NonstopIrError::BadResponse("no sets".into()))?;
        let total = value.get("total").and_then(Value::as_u64).unwrap_or(sets.len() as u64);
        Ok(ListPage { total, sets })
    }

    pub async fn get(&self, id: &str) -> Result<RemoteSet, NonstopIrError> {
        let value = self.call("get", json!({ "id": id }), Auth::Optional).await?;
        let set = value.get("set").ok_or_else(|| NonstopIrError::BadResponse("no set".into()))?;
        let recipe = IrRecipe::from_value(set.get("recipe").unwrap_or(&Value::Null))
            .map_err(|e| NonstopIrError::BadResponse(e.to_string()))?;
        Ok(RemoteSet {
            id: set.get("id").and_then(Value::as_str).unwrap_or(id).to_string(),
            revision: set.get("revision").and_then(Value::as_u64).unwrap_or(0) as u32,
            author_name: set
                .get("author_name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            own: set.get("own").and_then(Value::as_bool).unwrap_or(false),
            recipe,
        })
    }

    /// 公開する。`id` を付けると、自分のセットの新しい版になる。
    pub async fn publish(
        &self,
        recipe: &IrRecipe,
        duration_ms: i64,
        id: Option<&str>,
    ) -> Result<Published, NonstopIrError> {
        if self.auth.is_none() {
            return Err(NonstopIrError::LoginRequired);
        }
        let shas: Vec<String> = recipe.tracks.iter().map(|t| t.sha256.clone()).collect();
        self.ensure_folders_allow(&shas)?;
        let mut body = json!({
            "recipe": recipe.to_value(),
            "identity": recipe.identity(),
            "duration_ms": duration_ms.max(0),
        });
        if let Some(id) = id {
            body["id"] = json!(id);
        }
        let value = self.call("publish", body, Auth::Required).await?;
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| NonstopIrError::BadResponse("no id".into()))?;
        let revision = value
            .get("revision")
            .and_then(Value::as_u64)
            .ok_or_else(|| NonstopIrError::BadResponse("no revision".into()))?
            as u32;
        Ok(Published { id: id.to_string(), revision })
    }

    pub async fn unpublish(&self, id: &str) -> Result<(), NonstopIrError> {
        self.call("unpublish", json!({ "id": id }), Auth::Required).await.map(|_| ())
    }

    pub async fn submit_score(
        &self,
        score: &ScoreSubmission,
    ) -> Result<ScoreResult, NonstopIrError> {
        if self.auth.is_none() {
            return Err(NonstopIrError::LoginRequired);
        }
        score.validate()?;
        let shas: Vec<String> = score.tracks.iter().map(|t| t.sha256.clone()).collect();
        self.ensure_folders_allow(&shas)?;
        let value = self.call("submit_score", score.to_body(), Auth::Required).await?;
        let rank = value
            .get("rank")
            .and_then(Value::as_u64)
            .ok_or_else(|| NonstopIrError::BadResponse("no rank".into()))?
            as u32;
        let best_ex_score = value.get("best_ex_score").and_then(Value::as_u64).map(|v| v as u32);
        Ok(ScoreResult { rank, best_ex_score })
    }

    /// 上位のランキング（最大100件）。
    pub async fn ranking(
        &self,
        id: &str,
        revision: Option<u32>,
    ) -> Result<Vec<RankingEntry>, NonstopIrError> {
        let mut body = json!({ "id": id });
        if let Some(revision) = revision {
            body["revision"] = json!(revision);
        }
        let value = self.call("ranking", body, Auth::Optional).await?;
        value
            .get("scores")
            .cloned()
            .map(serde_json::from_value::<Vec<RankingEntry>>)
            .transpose()
            .map_err(|e| NonstopIrError::BadResponse(e.to_string()))?
            .ok_or_else(|| NonstopIrError::BadResponse("no scores".into()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Auth {
    Required,
    Optional,
}

/// 通信エラーの説明。URL や認証情報を含めない。
fn describe_transport(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "timed out".to_string()
    } else if error.is_connect() {
        "could not connect".to_string()
    } else if error.is_redirect() {
        "unexpected redirect".to_string()
    } else {
        "request failed".to_string()
    }
}

fn decode(
    status: StatusCode,
    body: &[u8],
    retry_after_seconds: Option<u64>,
) -> Result<Value, NonstopIrError> {
    let json: Option<Value> = serde_json::from_slice(body).ok().filter(Value::is_object);
    let Some(json) = json else {
        return Err(match status {
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => {
                NonstopIrError::ServerUnsupported
            }
            StatusCode::TOO_MANY_REQUESTS => NonstopIrError::RateLimited { retry_after_seconds },
            StatusCode::PAYLOAD_TOO_LARGE => NonstopIrError::TooLarge,
            s if s.is_success() => NonstopIrError::BadResponse("not a JSON object".into()),
            s => NonstopIrError::Server(format!("HTTP {}", s.as_u16())),
        });
    };
    match json.get("ok").and_then(Value::as_bool) {
        Some(true) => Ok(json),
        _ => {
            let code = json.get("error").and_then(Value::as_str).unwrap_or_default();
            if code.is_empty() {
                return Err(match status {
                    StatusCode::TOO_MANY_REQUESTS => {
                        NonstopIrError::RateLimited { retry_after_seconds }
                    }
                    StatusCode::PAYLOAD_TOO_LARGE => NonstopIrError::TooLarge,
                    s if s.is_success() => NonstopIrError::BadResponse("no ok field".into()),
                    s => NonstopIrError::Server(format!("HTTP {}", s.as_u16())),
                });
            }
            Err(NonstopIrError::from_code(code, retry_after_seconds))
        }
    }
}

#[cfg(test)]
pub(crate) mod test_server;
#[cfg(test)]
mod tests;
