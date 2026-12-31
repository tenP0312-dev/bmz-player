//! 401・429 のあと、同じ送信先の job をしばらく取らない。覚えるのはこのプロセスの間だけ。
//!
//! 取らなかった job の試行回数と再試行の時刻は変わらない。ログイン情報が変わると、
//! ログイン切れで待っていた job の再試行の時刻を今にする。送る間隔は呼び出し側が空ける。

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::*;
use crate::ir::http_error::{IrSignInRequired, status_code_from_error};

/// ログイン情報の指紋。未ログインは `None`。
type Login = Option<u64>;

#[derive(Debug, Default)]
struct Hold {
    /// 直前に確かめたログイン情報。
    seen: Option<Login>,
    /// 断られた（または無かった）ログイン情報。
    rejected: Option<Login>,
    rate_limited_until: Option<Instant>,
}

static HOLDS: LazyLock<Mutex<HashMap<(PathBuf, String), Hold>>> = LazyLock::new(Mutex::default);

fn holds() -> MutexGuard<'static, HashMap<(PathBuf, String), Hold>> {
    HOLDS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn fingerprint(credentials: &IrStoredCredentials) -> u64 {
    let mut hasher = DefaultHasher::new();
    (&credentials.account_id, &credentials.access_token).hash(&mut hasher);
    hasher.finish()
}

fn saved_login(profile_root: &Path, provider: &IrProviderConfig, key: &str) -> Result<Login> {
    Ok(load_credentials(profile_root, key, &provider.base_url)?.as_ref().map(fingerprint))
}

/// 今は job を取らない送信先。ログインし直した送信先は、待っていた job を送れる状態にする。
pub(super) fn held_providers(
    network_db: &mut NetworkDatabase,
    profile_root: &Path,
    ir_config: &IrConfig,
    now: i64,
) -> Result<Vec<String>> {
    let mut held = Vec::new();
    for provider in ir_config.providers.iter().filter(|provider| provider.enabled) {
        let Some(key) = crate::ir::provider_key::configured_provider_key(provider) else {
            continue;
        };
        if !network_db.has_unsent_ir_score_jobs(key)? {
            continue;
        }
        let credentials = match load_credentials(profile_root, key, &provider.base_url) {
            Ok(credentials) => credentials,
            // 読めない理由は送信側が job に記録する。
            Err(error) => {
                tracing::warn!(provider = provider.provider, %error, "failed to load IR credentials");
                continue;
            }
        };
        let current = credentials.as_ref().map(fingerprint);
        let mut holds = holds();
        let hold = holds.entry((profile_root.to_path_buf(), key.to_string())).or_default();
        let rejected = hold.rejected == Some(current);
        if !rejected {
            if hold.seen != Some(current)
                && let Some(credentials) = &credentials
            {
                network_db.release_login_waiting_ir_score_jobs(
                    key,
                    &credentials.account_id,
                    now,
                )?;
            }
            hold.rejected = None;
        }
        hold.seen = Some(current);
        if rejected || hold.rate_limited_until.is_some_and(|until| Instant::now() < until) {
            held.push(key.to_string());
        }
    }
    Ok(held)
}

/// 送信の失敗を覚える。`used` は要求に使ったログイン情報で、要求の前に失敗した場合は `None`。
pub(super) fn record_failure(
    profile_root: &Path,
    provider: &IrProviderConfig,
    provider_key: &str,
    used: Option<u64>,
    error: &anyhow::Error,
) {
    let signed_out = error.chain().any(|cause| cause.is::<IrSignInRequired>());
    let status = status_code_from_error(error);
    let mut holds = holds();
    let hold = holds.entry((profile_root.to_path_buf(), provider_key.to_string())).or_default();
    if signed_out {
        hold.rejected = Some(None);
    } else if status == Some(reqwest::StatusCode::UNAUTHORIZED) {
        match used.map_or_else(
            || saved_login(profile_root, provider, provider_key),
            |used| Ok(Some(used)),
        ) {
            Ok(login) => hold.rejected = Some(login),
            Err(error) => tracing::warn!(%error, "failed to load IR credentials"),
        }
    } else if status == Some(reqwest::StatusCode::TOO_MANY_REQUESTS) {
        let wait = retry_after_seconds_from_error(error).unwrap_or(IR_SYNC_LOOP_INTERVAL_SECS);
        hold.rate_limited_until = Instant::now().checked_add(Duration::from_secs(wait));
    }
}

/// 送れたら、ログイン切れの扱いを解く。待っていた job は次の確認で送れる状態にする。
pub(super) fn record_success(profile_root: &Path, provider_key: &str) {
    if let Some(hold) = holds().get_mut(&(profile_root.to_path_buf(), provider_key.to_string()))
        && hold.rejected.take().is_some()
    {
        hold.seen = None;
    }
}
