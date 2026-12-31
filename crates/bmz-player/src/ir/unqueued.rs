//! `network.db` に追加できなかった送信 job を、後で追加するためにプロファイルへ残す。
//!
//! 残すのは job の内容（送る本文と idempotency key を含む）だけで、認証情報は含まない。
//! 次の送信の前に追加する。同じ履歴の job がすでにあれば、追加せずに消す。

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::ln_policy::LnScorePolicy;
use crate::storage::network_db::{IrJobKind, NetworkDatabase, NewIrScoreJob};

const DIRECTORY: &str = "ir_unqueued";

#[derive(Serialize, Deserialize)]
struct UnqueuedJob {
    provider: String,
    account_id: String,
    kind: String,
    local_score_id: i64,
    chart_sha256: [u8; 32],
    ln_policy: LnScorePolicy,
    payload_json: String,
    created_at: i64,
}

/// 追加できなかった job を残す。ここでも失敗したら記録だけする。
pub(crate) fn keep(profile_root: &Path, job: &NewIrScoreJob) {
    if let Err(error) = write(profile_root, job) {
        tracing::warn!(provider = job.provider, %error, "failed to keep IR job for later");
    }
}

fn write(profile_root: &Path, job: &NewIrScoreJob) -> Result<()> {
    let directory = profile_root.join(DIRECTORY);
    std::fs::create_dir_all(&directory)?;
    let name = format!("{}-{}-{}", job.kind.as_str(), job.local_score_id, job.provider);
    let json = serde_json::to_vec(&UnqueuedJob {
        provider: job.provider.clone(),
        account_id: job.account_id.clone(),
        kind: job.kind.as_str().to_string(),
        local_score_id: job.local_score_id,
        chart_sha256: job.chart_sha256,
        ln_policy: job.ln_policy,
        payload_json: job.payload_json.clone(),
        created_at: job.now,
    })?;
    // 書きかけのファイルを読まないように、書き終えてから名前を付ける。
    let temporary = directory.join(format!("{name}.tmp"));
    std::fs::write(&temporary, json)?;
    std::fs::rename(&temporary, directory.join(format!("{name}.json")))?;
    Ok(())
}

/// 残した job を queue に追加する。追加できないものは次の機会まで残す。
pub(crate) fn import(network_db: &mut NetworkDatabase, profile_root: &Path) {
    let Ok(entries) = std::fs::read_dir(profile_root.join(DIRECTORY)) else {
        return;
    };
    for path in entries.filter_map(|entry| entry.ok().map(|entry| entry.path())) {
        if path.extension().is_some_and(|extension| extension == "json")
            && let Err(error) = import_file(network_db, &path)
        {
            tracing::warn!(path = %path.display(), %error, "failed to queue a kept IR job");
        }
    }
}

fn import_file(network_db: &mut NetworkDatabase, path: &Path) -> Result<()> {
    let job: UnqueuedJob = serde_json::from_slice(&std::fs::read(path)?)?;
    let kind = IrJobKind::from_str_or_score(&job.kind);
    if !network_db.has_ir_score_job_for(&job.provider, &job.account_id, kind, job.local_score_id)? {
        network_db.enqueue_ir_score_job(&NewIrScoreJob {
            provider: job.provider,
            account_id: job.account_id,
            kind,
            local_score_id: job.local_score_id,
            chart_sha256: job.chart_sha256,
            ln_policy: job.ln_policy,
            payload_json: job.payload_json,
            now: job.created_at,
        })?;
    }
    // 別の送信処理が先に追加して消した場合は、無くてよい。
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).context("failed to remove a queued IR job file")
        }
        _ => Ok(()),
    }
}
