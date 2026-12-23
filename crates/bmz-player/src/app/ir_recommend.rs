//! 曲のあとに、おすすめのフォルダだけを取り直す（BMS-IR）。
//!
//! 「サイトの設定に合わせる」が ON で、サーバーが `tables_only` に対応するときだけ動く。
//! 聞くのは選曲画面だけで、通信と保存は背景のスレッドで行う。

use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::oneshot;

use super::*;
use crate::ir::bms_ir::BmsIrClient;
use crate::ir::bms_ir::capabilities::{self, AccountKey};
use crate::ir::bms_ir::recommend::{
    LAMP_SOURCE, RATING_SOURCE, RecommendError, RecommendTables, RefreshTiming,
};
use crate::ir::bms_ir::site_settings::SiteSettingsError;
use crate::ir::table::RianTableIdentity;

const MAX_RETRY_AFTER: u64 = 24 * 60 * 60;

/// サイトの設定の `(LAMP リコメンド, レートおすすめ)`。
type Folders = (bool, bool);

struct Reply {
    /// 読み直していれば、その値。
    folders: Option<Folders>,
    /// 実際に聞いた source。
    only: Vec<&'static str>,
    result: Option<Result<RecommendTables, RecommendError>>,
}

#[derive(Clone, Copy)]
struct Due {
    at: Instant,
    /// `pending` を受けた後の1回。これがまた `pending` でも繰り返さない。
    retry: bool,
}

struct InFlight {
    reply: Receiver<Reply>,
    due: Due,
    /// 落とすと取得を打ち切る。
    _cancel: oneshot::Sender<()>,
}

/// 手元の表への反映。
#[derive(Debug)]
enum Action {
    Nothing,
    /// サイトの設定が変わったので、全部を取り直す。
    FetchAll,
    Replace {
        sources: Vec<&'static str>,
        tables: RecommendTables,
    },
}

#[derive(Default)]
pub(super) struct RecommendRefresh {
    account: Option<AccountKey>,
    /// 見終わった受け付けの通し番号。
    seen: u64,
    due: Option<Due>,
    last_started: Option<Instant>,
    last_rating: Option<Instant>,
    blocked_until: Option<Instant>,
    /// ログインし直すまで聞かない。
    signed_out: bool,
    /// この起動の間は聞かない。
    stopped: bool,
    timing: RefreshTiming,
    settings_version: Option<Value>,
    /// 全部の取り直しのたびに忘れて、次に聞くときに読み直す。
    folders: Option<Folders>,
    in_flight: Option<InFlight>,
}

impl RecommendRefresh {
    fn sync_account(&mut self, account: &AccountKey, latest: Option<(u64, Instant)>) {
        if self.account.as_ref() == Some(account) {
            return;
        }
        *self = Self {
            account: Some(account.clone()),
            // ログインより前の受け付けは数えない。
            seen: latest.map_or(0, |(seq, _)| seq),
            stopped: self.stopped,
            ..Self::default()
        };
    }

    /// 全部の取り直しに成功した。
    pub(super) fn full_fetched(&mut self, settings_version: Option<Value>) {
        self.settings_version = settings_version;
        self.folders = None;
    }

    /// 次のスコアが受け付けられたら、待ち直す。
    fn observe(&mut self, latest: Option<(u64, Instant)>) {
        if let Some((seq, at)) = latest
            && seq != self.seen
        {
            self.seen = seq;
            self.due = at
                .checked_add(Duration::from_secs(self.timing.wait))
                .map(|at| Due { at, retry: false });
        }
    }

    fn rating_allowed(&self, now: Instant) -> bool {
        self.last_rating.is_none_or(|last| {
            now.duration_since(last) >= Duration::from_secs(self.timing.rating_min_interval)
        })
    }

    /// 取得を始めてよければ、待っていた予定を取り出す。
    fn take_due(&mut self, now: Instant) -> Option<Due> {
        let interval = Duration::from_secs(self.timing.min_interval);
        let ready = !self.stopped
            && !self.signed_out
            && self.in_flight.is_none()
            && self.blocked_until.is_none_or(|until| now >= until)
            && self.last_started.is_none_or(|last| now.duration_since(last) >= interval)
            && self.due.is_some_and(|due| now >= due.at);
        if !ready {
            return None;
        }
        // 打ち切った分もサーバーでは数えられるので、始めた時点から間隔を数える。
        self.last_started = Some(now);
        if self.folders.is_some_and(|folders| folders.1) && self.rating_allowed(now) {
            self.last_rating = Some(now);
        }
        self.due.take()
    }

    /// 取得中のものを打ち切り、予定を戻す。
    fn cancel(&mut self) {
        if let Some(in_flight) = self.in_flight.take()
            && self.due.is_none()
        {
            self.due = Some(in_flight.due);
        }
    }

    fn finish(&mut self, reply: Reply, due: Due, now: Instant) -> Action {
        if let Some(folders) = reply.folders {
            self.folders = Some(folders);
        }
        if reply.only.contains(&RATING_SOURCE) {
            self.last_rating = Some(now);
        }
        let after = |seconds: u64| now.checked_add(Duration::from_secs(seconds));
        match reply.result {
            // 聞くものが無かった。レートおすすめの間隔待ちだけなら、明けてから聞く。
            None => {
                if self.folders == Some((false, true))
                    && let Some(at) = self.last_rating.and_then(|last| {
                        last.checked_add(Duration::from_secs(self.timing.rating_min_interval))
                    })
                {
                    self.due.get_or_insert(Due { at, ..due });
                }
                Action::Nothing
            }
            Some(Err(RecommendError::Stop)) => {
                self.stopped = true;
                self.due = None;
                Action::Nothing
            }
            Some(Err(RecommendError::Request(error))) => {
                match error {
                    SiteSettingsError::SignIn => self.signed_out = true,
                    SiteSettingsError::RateLimited { retry_after_seconds } => {
                        let wait = retry_after_seconds
                            .unwrap_or(self.timing.min_interval)
                            .min(MAX_RETRY_AFTER);
                        self.blocked_until = after(wait);
                        if let Some(at) = self.blocked_until {
                            self.due.get_or_insert(Due { at, ..due });
                        }
                    }
                    _ => {}
                }
                Action::Nothing
            }
            Some(Ok(tables)) => {
                self.timing = tables.timing;
                if !tables.pending.is_empty()
                    && !due.retry
                    && let Some(at) = after(self.timing.retry)
                {
                    self.due.get_or_insert(Due { at, retry: true });
                }
                let previous = self.settings_version.take();
                self.settings_version = tables.settings_version.clone().or(previous.clone());
                if previous.is_some() && previous != self.settings_version {
                    self.folders = None;
                    return Action::FetchAll;
                }
                if !tables.applied {
                    return Action::Nothing;
                }
                Action::Replace { sources: reply.only, tables }
            }
        }
    }
}

/// 差し替える source。`pending` で応答に表が無いものは、手元の表を残す。
fn replaced_sources(sources: &[&'static str], tables: &RecommendTables) -> Vec<&'static str> {
    sources
        .iter()
        .copied()
        .filter(|source| {
            tables.data.iter().any(|table| table.source.as_deref() == Some(source))
                || !tables.pending.iter().any(|pending| pending == source)
        })
        .collect()
}

async fn request_with(
    client: BmsIrClient,
    player_id: &str,
    game_token: &str,
    folders: Option<Folders>,
    rating_allowed: bool,
) -> Reply {
    let mut reply = Reply { folders: None, only: Vec::new(), result: None };
    let folders = match folders {
        Some(folders) => folders,
        None => match client.fetch_recommend_folders(player_id, game_token).await {
            Ok(folders) => {
                reply.folders = Some(folders);
                folders
            }
            Err(error) => {
                reply.result = Some(Err(RecommendError::Request(error)));
                return reply;
            }
        },
    };
    if folders.0 {
        reply.only.push(LAMP_SOURCE);
    }
    if folders.1 && rating_allowed {
        reply.only.push(RATING_SOURCE);
    }
    if !reply.only.is_empty() {
        reply.result =
            Some(client.fetch_recommend_tables(player_id, game_token, &reply.only).await);
    }
    reply
}

async fn request(
    identity: &RianTableIdentity,
    profile_root: &Path,
    now_unix: i64,
    folders: Option<Folders>,
    rating_allowed: bool,
) -> Reply {
    let failed = |error| Reply {
        folders: None,
        only: Vec::new(),
        result: Some(Err(RecommendError::Request(error))),
    };
    let Ok(client) = BmsIrClient::new(&identity.base_url) else {
        return failed(SiteSettingsError::Network);
    };
    let Ok(credentials) = crate::ir::sync::ensure_fresh_credentials(
        profile_root,
        &identity.provider_key,
        &identity.base_url,
        now_unix,
    )
    .await
    else {
        return failed(SiteSettingsError::Network);
    };
    if credentials.account_id != identity.account_id {
        return failed(SiteSettingsError::SignIn);
    }
    request_with(client, &identity.account_id, &credentials.access_token, folders, rating_allowed)
        .await
}

impl WinitApp {
    pub(super) fn cancel_ir_recommend(&mut self) {
        self.jobs.ir_recommend.cancel();
    }

    /// Select の maintenance から毎フレーム呼ぶ。
    pub(super) fn tick_ir_recommend(&mut self) {
        let ir = &self.boot.profile_config.ir;
        if self.view_state() != AppViewState::Select
            || self.viewer_mode
            || !ir.follows_site_settings()
        {
            self.jobs.ir_recommend.cancel();
            if !self.boot.profile_config.ir.follows_site_settings() {
                // OFF の間の受け付けは、ON にした後で数えない。
                self.jobs.ir_recommend.account = None;
                self.jobs.ir_recommend.due = None;
            }
            return;
        }
        let Some((identity, account)) = AccountKey::from_ir_config(ir) else {
            self.jobs.ir_recommend.cancel();
            return;
        };
        let latest =
            crate::ir::score_accepted::latest(&identity.provider_key, &identity.account_id);
        self.jobs.ir_recommend.sync_account(&account, latest);
        if !capabilities::known(&account).is_some_and(|capabilities| capabilities.tables_only) {
            return;
        }
        self.jobs.ir_recommend.observe(latest);
        // 全部の取り直しと重ねない。始まっていれば、こちらは打ち切る。
        if self.jobs.table_fetch.pending_rian.is_some()
            || self.jobs.table_fetch.pending_store.is_some()
        {
            self.jobs.ir_recommend.cancel();
            return;
        }
        self.poll_ir_recommend(&identity);
        self.start_ir_recommend(identity);
    }

    fn poll_ir_recommend(&mut self, identity: &RianTableIdentity) {
        let Some(in_flight) = &self.jobs.ir_recommend.in_flight else {
            return;
        };
        let reply = match in_flight.reply.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.jobs.ir_recommend.in_flight = None;
                return;
            }
        };
        let due = in_flight.due;
        self.jobs.ir_recommend.in_flight = None;
        match self.jobs.ir_recommend.finish(reply, due, Instant::now()) {
            Action::Nothing => {}
            Action::FetchAll => self.refetch_ir_tables(),
            Action::Replace { sources, tables } => {
                let sources = replaced_sources(&sources, &tables);
                if sources.is_empty() {
                    return;
                }
                let prefixes = sources
                    .iter()
                    .map(|source| crate::ir::table::source_prefix_of(identity, source))
                    .collect();
                // 聞いていない source の表が混ざっていても使わない。
                let resources = tables
                    .data
                    .into_iter()
                    .filter(|table| {
                        table.source.as_deref().is_some_and(|source| sources.contains(&source))
                    })
                    .collect();
                let tables =
                    crate::ir::table::convert_resources(identity, resources, now_unix_seconds());
                self.jobs.table_fetch.pending_store = Some(PendingTableStore::account_sources(
                    self.boot.app_paths.library_db.clone(),
                    self.jobs.table_fetch.rian_generation,
                    identity.clone(),
                    prefixes,
                    tables,
                ));
            }
        }
    }

    fn start_ir_recommend(&mut self, identity: RianTableIdentity) {
        if self.jobs.table_fetch.pending_store.is_some() {
            return;
        }
        let now = Instant::now();
        // `take_due` はレートおすすめの時刻を進めるので、先に確かめる。
        let rating_allowed = self.jobs.ir_recommend.rating_allowed(now);
        let Some(due) = self.jobs.ir_recommend.take_due(now) else {
            return;
        };
        let folders = self.jobs.ir_recommend.folders;
        let profile_root = self.boot.profile_paths.root_dir.clone();
        let (reply_tx, reply) = mpsc::channel();
        let (cancel, cancelled) = oneshot::channel::<()>();
        let event_proxy = self.event_proxy.clone();
        let now_unix = now_unix_seconds();
        let spawned = thread::Builder::new().name("ir-recommend".into()).spawn(move || {
            let result =
                tokio::runtime::Builder::new_current_thread().enable_all().build().map(|runtime| {
                    runtime.block_on(async {
                        tokio::select! {
                            biased;
                            _ = cancelled => None,
                            reply = request(
                                &identity,
                                &profile_root,
                                now_unix,
                                folders,
                                rating_allowed,
                            ) => Some(reply),
                        }
                    })
                });
            if let Ok(Some(reply)) = result {
                let _ = reply_tx.send(reply);
                let _ = event_proxy.send_event(AppUserEvent::IrBackground);
            }
        });
        match spawned {
            Ok(_) => {
                self.jobs.ir_recommend.in_flight = Some(InFlight { reply, due, _cancel: cancel });
            }
            Err(error) => tracing::warn!(%error, "failed to start the BMS-IR recommend worker"),
        }
    }
}

#[cfg(test)]
#[path = "ir_recommend/tests.rs"]
mod tests;
