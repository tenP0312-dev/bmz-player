//! 保存してある BMS-IR のゲーム用トークンを、利用者の操作なしで BMZ 専用の鍵へ
//! 引きかえる。
//!
//! 送るのは、同じ保存値につきこのプロセスで1回だけ。失敗したら今の値を残し、
//! 次の起動でまた試す。結果の保存は [`TokenExchange::tick`] の呼び出し側
//! （プレイ中でないとき）で行い、その間にログアウト・ログインし直し・
//! プロファイルの切り替えがあれば捨てる。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, mpsc};

use anyhow::Result;

use crate::config::profile_config::IrConfig;
use crate::ir::bms_ir::{BmsIrClient, BmsIrTokenError, is_bmz_key};
use crate::ir::credentials::{
    IrStoredCredentials, load_credentials, replace_refreshed_credentials,
};
use crate::ir::login_rejection;

/// 送った保存値（接続先・ID・値のハッシュ）。
static TRIED: LazyLock<Mutex<HashSet<u64>>> = LazyLock::new(Mutex::default);
/// プロファイルを切り替えても、引きかえの通信は同時に2つ走らせない。
static RUNNING: AtomicBool = AtomicBool::new(false);

struct Running;

impl Running {
    fn claim() -> Option<Self> {
        (!RUNNING.swap(true, Ordering::SeqCst)).then_some(Self)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.store(false, Ordering::SeqCst);
    }
}

/// この保存値を今回の起動では送らない。初めてなら true。
pub(crate) fn mark_tried(base_url: &str, account_id: &str, value: &str) -> bool {
    TRIED
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(login_rejection::key(base_url, account_id, value))
}

struct Exchanged {
    previous: IrStoredCredentials,
    refreshed: IrStoredCredentials,
}

/// どのログインについて確かめたか。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Login {
    profile_root: PathBuf,
    base_url: String,
    provider_key: String,
    account_id: String,
    last_login_at: Option<i64>,
}

#[derive(Default)]
pub(crate) struct TokenExchange {
    checked: Option<Login>,
    in_flight: Option<mpsc::Receiver<Option<Exchanged>>>,
}

impl TokenExchange {
    /// 呼び出し側はプレイ中でないときに毎フレーム呼ぶ。通信は別タスクで行う。
    /// 保存した鍵へ替わったときだけ true。
    pub(crate) fn tick(
        &mut self,
        ir: &IrConfig,
        profile_root: &Path,
        client: impl FnOnce(&str) -> Result<BmsIrClient>,
    ) -> bool {
        if let Some(receiver) = &self.in_flight {
            let exchanged = match receiver.try_recv() {
                Ok(exchanged) => exchanged,
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => None,
            };
            self.in_flight = None;
            let current =
                self.checked.as_ref().is_some_and(|login| login.profile_root == profile_root);
            return current && exchanged.is_some_and(|exchanged| save(profile_root, &exchanged));
        }
        let Some(provider) =
            ir.providers.iter().find(|provider| crate::ir::bms_ir::is_bms_ir_config(provider))
        else {
            return false;
        };
        let Some(provider_key) = crate::ir::provider_key::configured_provider_key(provider) else {
            return false;
        };
        let login = Login {
            profile_root: profile_root.to_path_buf(),
            base_url: provider.base_url.clone(),
            provider_key: provider_key.to_string(),
            account_id: provider.account_id.clone(),
            last_login_at: provider.last_login_at,
        };
        if self.checked.as_ref() == Some(&login) || tokio::runtime::Handle::try_current().is_err() {
            return false;
        }
        let Some(running) = Running::claim() else {
            return false;
        };
        self.checked = Some(login.clone());
        let Ok(client) = client(&login.base_url) else {
            return false;
        };
        let (sender, receiver) = mpsc::channel();
        self.in_flight = Some(receiver);
        tokio::spawn(async move {
            let exchanged = request(client, login).await;
            drop(running);
            let _ = sender.send(exchanged);
        });
        false
    }
}

async fn request(client: BmsIrClient, login: Login) -> Option<Exchanged> {
    let target = login.clone();
    let previous = tokio::task::spawn_blocking(move || {
        load_credentials(&target.profile_root, &target.provider_key, &target.base_url)
    })
    .await
    .ok()?
    .map_err(|error| tracing::warn!(%error, "failed to read the BMS-IR login"))
    .ok()??;
    let value = previous.access_token.as_str();
    if value.is_empty() || is_bmz_key(value) {
        return None;
    }
    // 断られたと分かっている値は送らない。
    if login_rejection::is_rejected(login_rejection::key(
        &login.base_url,
        &previous.account_id,
        value,
    )) || !mark_tried(&login.base_url, &previous.account_id, value)
    {
        return None;
    }
    match client.issue_token(&previous.account_id, value).await {
        Ok(tokens) => {
            let refreshed =
                IrStoredCredentials { access_token: tokens.access_token, ..previous.clone() };
            Some(Exchanged { previous, refreshed })
        }
        Err(error) => {
            if error == BmsIrTokenError::InvalidCredentials {
                login_rejection::note(&login.base_url, &previous.account_id, value, 401);
            }
            tracing::info!(%error, "kept the stored BMS-IR token");
            None
        }
    }
}

/// 保存値が送ったときのままなら鍵へ替える。失敗したら今の値が残る。
fn save(profile_root: &Path, exchanged: &Exchanged) -> bool {
    match replace_refreshed_credentials(profile_root, &exchanged.previous, &exchanged.refreshed) {
        Ok(()) => {
            tracing::info!("replaced the stored BMS-IR token with a BMZ key");
            true
        }
        Err(error) => {
            tracing::warn!(%error, "failed to store the BMZ key; kept the stored BMS-IR token");
            false
        }
    }
}

#[cfg(test)]
mod tests;
