//! `POST /api/bmz-player/v1/ranking-list`: the whole global ranking of a chart in one
//! compact, gzip-compressed response. Read only.

use std::collections::HashSet;
use std::io::Read as _;
use std::sync::Mutex;

use anyhow::{Context, Result, bail, ensure};
use bmz_render::snapshot::{PlayIrRanking, PlayIrRankingEntry};
use reqwest::{StatusCode, header};
use serde_json::Value;

use super::{BmsIrClient, authenticated_fields_value, parse_player_id};
use crate::ir::bmz_official::IrRankingRequest;
use crate::ir::http_error::{http_response_error, retry_after_header, status_code_from_error};

const PATH: &str = "/api/bmz-player/v1/ranking-list";
const LABEL: &str = "BMS-IR ranking list fetch";
/// Only a guard against a broken or hostile answer: 100,000 rows are about 2.4 MB, so
/// this is room for more than a million. Applies to the bytes received and to the
/// bytes after decompression.
const MAX_RESPONSE_BYTES: usize = 32 * 1024 * 1024;

/// The BMS-IR servers that answered that they have no `ranking-list`, for this run of
/// the app only. Nothing is asked beforehand: a login would be recorded by the server,
/// and reading a ranking must not write anything there.
#[derive(Debug, Default)]
pub(crate) struct RankingListSupport(Mutex<HashSet<String>>);

impl RankingListSupport {
    fn is_missing(&self, base_url: &str) -> bool {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains(base_url)
    }

    fn set_missing(&self, base_url: &str) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(base_url.into());
    }
}

/// Statuses after which the paging requests would be refused too, or would add load.
/// 403 is not one: a server without the endpoint may answer an unknown path with it.
fn refuses_more_requests(error: &anyhow::Error) -> bool {
    matches!(
        status_code_from_error(error),
        Some(
            StatusCode::UNAUTHORIZED
                | StatusCode::TOO_MANY_REQUESTS
                | StatusCode::SERVICE_UNAVAILABLE
        )
    )
}

impl BmsIrClient {
    /// The list, or `None` when the paged `/ranking` has to be used instead. One request
    /// without retries. See [`crate::ir::ranking::fetch_ranking_list`] for when this is
    /// an error.
    pub(crate) async fn try_ranking_list(
        &self,
        chart_sha256: &str,
        chart_md5: Option<&str>,
        request: &IrRankingRequest,
        player_id: &str,
        game_token: &str,
        support: &RankingListSupport,
    ) -> Result<Option<PlayIrRanking>> {
        if support.is_missing(self.base_url.as_str()) {
            return Ok(None);
        }
        let player_id = parse_player_id(player_id)?;
        let mut body = serde_json::json!({
            "chart_sha256": chart_sha256,
            "ln_policy": request.ln_policy,
            "double_option": request.double_option.ir_value(),
            "rule_mode": request.rule_mode.as_str(),
        });
        if let Some(chart_md5) = chart_md5 {
            body["chart_md5"] = Value::String(chart_md5.to_string());
        }
        let body = authenticated_fields_value(player_id, game_token, body)?;
        match self.request_ranking_list(&body, MAX_RESPONSE_BYTES).await {
            Ok(list) => Ok(Some(list)),
            Err(error) if refuses_more_requests(&error) => Err(error),
            Err(error) => {
                if matches!(
                    status_code_from_error(&error),
                    Some(StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED)
                ) {
                    support.set_missing(self.base_url.as_str());
                }
                tracing::warn!(
                    error = %format!("{error:#}"),
                    "BMS-IR ranking list is unusable; using the paged ranking"
                );
                Ok(None)
            }
        }
    }

    async fn request_ranking_list(&self, body: &Value, max_bytes: usize) -> Result<PlayIrRanking> {
        if let Some(privacy) = &self.privacy {
            privacy.check()?;
        }
        let mut response = self
            .http
            .post(self.endpoint(PATH)?)
            .header(header::ACCEPT_ENCODING, "gzip")
            .json(body)
            .send()
            .await
            .with_context(|| format!("failed to send {LABEL} request"))?;
        let status = response.status();
        if let (Some(player_id), Some(game_token)) =
            (body["player_id"].as_u64(), body["game_token"].as_str())
        {
            self.note_login(player_id, game_token, status);
        }
        let retry_after = retry_after_header(&response);
        let encoding = response
            .headers()
            .get(header::CONTENT_ENCODING)
            .map(|value| value.to_str().unwrap_or("unknown").trim().to_ascii_lowercase());
        let received = async {
            let mut bytes = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .with_context(|| format!("failed to read {LABEL} response"))?
            {
                ensure!(bytes.len() + chunk.len() <= max_bytes, "{LABEL} response is too large");
                bytes.extend_from_slice(&chunk);
            }
            decompress(bytes, encoding.as_deref(), max_bytes)
        }
        .await;
        if !status.is_success() {
            // The status decides what happens next, even when the body cannot be read.
            return Err(http_response_error(
                LABEL,
                status,
                &String::from_utf8_lossy(&received.unwrap_or_default()),
                retry_after.as_deref(),
            ));
        }
        decode(&received?)
    }
}

fn decompress(bytes: Vec<u8>, encoding: Option<&str>, max_bytes: usize) -> Result<Vec<u8>> {
    match encoding {
        None | Some("identity") => Ok(bytes),
        Some("gzip") => {
            let mut decoded = Vec::new();
            flate2::read::MultiGzDecoder::new(bytes.as_slice())
                .take(max_bytes as u64 + 1)
                .read_to_end(&mut decoded)
                .with_context(|| format!("failed to decompress {LABEL} response"))?;
            ensure!(decoded.len() <= max_bytes, "{LABEL} response is too large");
            Ok(decoded)
        }
        Some(other) => bail!("{LABEL} response has an unexpected encoding '{other}'"),
    }
}

#[derive(serde::Deserialize)]
struct RankingListResponse {
    format: u64,
    total: u32,
    #[serde(default)]
    self_index: Option<i64>,
    #[serde(default)]
    old_ir_truncated: bool,
    columns: Vec<String>,
    rows: Vec<Vec<Value>>,
}

fn decode(body: &[u8]) -> Result<PlayIrRanking> {
    let response: RankingListResponse = serde_json::from_slice(body)
        .with_context(|| format!("failed to decode {LABEL} response"))?;
    ensure!(response.format == 1, "{LABEL} response has an unknown format {}", response.format);
    let mut names = HashSet::new();
    ensure!(
        response.columns.iter().all(|column| names.insert(column.as_str())),
        "{LABEL} response repeats a column"
    );
    let column = |name: &str| {
        response
            .columns
            .iter()
            .position(|column| column == name)
            .with_context(|| format!("{LABEL} response has no '{name}' column"))
    };
    let (rank, display_name, ex_score) =
        (column("rank")?, column("display_name")?, column("ex_score")?);
    let width = response.columns.len();
    // Out of range means the player is not in the list.
    let own = response
        .self_index
        .and_then(|index| usize::try_from(index).ok())
        .filter(|index| *index < response.rows.len());
    if response.old_ir_truncated {
        tracing::info!(
            rows = response.rows.len(),
            total = response.total,
            "BMS-IR ranking list says the old IR records are truncated"
        );
    }
    let number = |value: &Value| value.as_u64().and_then(|value| u32::try_from(value).ok());
    let mut entries = Vec::with_capacity(response.rows.len());
    for (index, mut row) in response.rows.into_iter().enumerate() {
        ensure!(row.len() == width, "{LABEL} response has a row of the wrong width");
        let (Some(rank), Some(ex_score), Value::String(name)) =
            (number(&row[rank]), number(&row[ex_score]), row[display_name].take())
        else {
            bail!("{LABEL} response has a value of the wrong type");
        };
        entries.push(PlayIrRankingEntry { rank, name, ex_score, is_self: own == Some(index) });
    }
    // Already in rank order; skins rely on it.
    entries.sort_by_key(|entry| entry.rank);
    Ok(PlayIrRanking::new(entries, response.total, own.is_some()))
}

#[cfg(test)]
mod tests;
