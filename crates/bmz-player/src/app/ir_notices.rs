//! ライバルに抜かれたお知らせ（BMS-IR）の確認と表示。
//!
//! 通信とファイルの読み書きは背景のスレッドで行う。プレイ中は聞かず、出さない。

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::oneshot;

use super::*;
use crate::ir::bms_ir::BmsIrClient;
use crate::ir::bms_ir::capabilities::AccountKey;
use crate::ir::bms_ir::notices::{Notice, NoticeError, NoticeFetch, NoticeValues};
use crate::ir::bms_ir::site_settings::SiteSettingsError;
use crate::ir::table::RianTableIdentity;

const DEFAULT_INTERVAL: Duration = Duration::from_secs(240);
/// 1回の確認で最大4回聞くため、上限（10分に20回・1日600回）に収まる間隔にする。
const MIN_INTERVAL: Duration = Duration::from_secs(180);
const MAX_INTERVAL: Duration = Duration::from_secs(3600);
const MAX_RETRY_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
/// 1回に並べる件数。超えた分は件数だけを出す。
const SHOWN_LINES: usize = 3;
const REMEMBERED_IDS: usize = 500;

/// 続きの位置をどこから読むか。
#[derive(Debug, Clone, PartialEq)]
enum Cursor {
    /// まだファイルを読んでいない。
    Unread,
    /// `None` は初回。
    Known(Option<Value>),
}

/// ファイルに対する操作。背景のスレッドで行う。
#[derive(Debug, Clone, PartialEq)]
enum CursorWrite {
    Save(Value),
    Remove,
}

enum Reply {
    Unsupported,
    /// 聞く前に失敗した。
    Failed(SiteSettingsError),
    Fetched {
        /// 使った `after`。
        after: Option<Value>,
        fetch: NoticeFetch,
    },
}

struct InFlight {
    reply: Receiver<Reply>,
    /// 落とすと取得を打ち切る。
    _cancel: oneshot::Sender<()>,
}

pub(super) struct IrNoticeRuntime {
    account: Option<AccountKey>,
    next_at: Option<Instant>,
    /// 非対応か、ログインし直すまで聞かない。
    stopped: bool,
    cursor: Cursor,
    in_flight: Option<InFlight>,
    queue: Vec<Notice>,
    seen: VecDeque<String>,
}

impl Default for IrNoticeRuntime {
    fn default() -> Self {
        Self {
            account: None,
            next_at: None,
            stopped: false,
            cursor: Cursor::Unread,
            in_flight: None,
            queue: Vec::new(),
            seen: VecDeque::new(),
        }
    }
}

impl IrNoticeRuntime {
    /// アカウントが変わったら、前の内容と取得中の結果を捨てる。
    /// 続きの位置も捨てるべきなら true。
    fn sync_account(&mut self, account: &AccountKey) -> bool {
        if self.account.as_ref() == Some(account) {
            return false;
        }
        let changed = self.account.as_ref().is_some_and(|previous| {
            previous.account_id != account.account_id || previous.base_url != account.base_url
        });
        *self = Self { account: Some(account.clone()), ..Self::default() };
        changed
    }

    fn due(&self, now: Instant) -> bool {
        !self.stopped && self.in_flight.is_none() && self.next_at.is_none_or(|at| now >= at)
    }

    fn finish(&mut self, reply: Reply, now: Instant) -> Option<CursorWrite> {
        self.in_flight = None;
        let mut interval = DEFAULT_INTERVAL;
        let mut write = None;
        let error = match reply {
            Reply::Unsupported => {
                self.stopped = true;
                None
            }
            Reply::Failed(error) => Some(error),
            Reply::Fetched { after, fetch } => {
                if let Some(seconds) = fetch.poll_after_seconds {
                    interval = Duration::from_secs(seconds).clamp(MIN_INTERVAL, MAX_INTERVAL);
                }
                for notice in fetch.notices {
                    if !notice.id.is_empty() {
                        if self.seen.contains(&notice.id) {
                            continue;
                        }
                        if self.seen.len() >= REMEMBERED_IDS {
                            self.seen.pop_front();
                        }
                        self.seen.push_back(notice.id.clone());
                    }
                    self.queue.push(notice);
                }
                if let Some(cursor) = &fetch.cursor {
                    write = Some(CursorWrite::Save(cursor.clone()));
                }
                self.cursor = Cursor::Known(fetch.cursor.or(after));
                match fetch.error {
                    Some(NoticeError::InvalidCursor) => {
                        self.cursor = Cursor::Known(None);
                        write = Some(CursorWrite::Remove);
                        None
                    }
                    Some(NoticeError::Request(error)) => Some(error),
                    None => None,
                }
            }
        };
        match error {
            Some(SiteSettingsError::SignIn) => self.stopped = true,
            Some(SiteSettingsError::RateLimited { retry_after_seconds: Some(seconds) }) => {
                interval = interval.max(Duration::from_secs(seconds).min(MAX_RETRY_AFTER));
            }
            _ => {}
        }
        self.next_at = now.checked_add(interval);
        write
    }
}

async fn request(
    client: BmsIrClient,
    identity: &RianTableIdentity,
    key: &AccountKey,
    profile_root: &Path,
    now_unix: i64,
    cursor: Cursor,
) -> Reply {
    let Ok(credentials) = crate::ir::sync::ensure_fresh_credentials(
        profile_root,
        &identity.provider_key,
        &identity.base_url,
        now_unix,
    )
    .await
    else {
        return Reply::Failed(SiteSettingsError::Network);
    };
    if credentials.account_id != identity.account_id {
        return Reply::Failed(SiteSettingsError::SignIn);
    }
    request_with(client, identity, key, profile_root, &credentials.access_token, cursor).await
}

/// 認証情報を読んだ後の本体。
async fn request_with(
    client: BmsIrClient,
    identity: &RianTableIdentity,
    key: &AccountKey,
    profile_root: &Path,
    game_token: &str,
    cursor: Cursor,
) -> Reply {
    match client.capabilities(key, &identity.account_id, game_token).await {
        Ok(capabilities) if !capabilities.notices => return Reply::Unsupported,
        Ok(_) => {}
        Err(error) => return Reply::Failed(error),
    }
    let after = match cursor {
        Cursor::Known(cursor) => cursor,
        Cursor::Unread => crate::ir::notice_cursor::load(profile_root, identity.source_prefix()),
    };
    let fetch = client.fetch_notices(&identity.account_id, game_token, after.clone()).await;
    Reply::Fetched { after, fetch }
}

fn write_cursor(profile_root: PathBuf, account: String, write: CursorWrite) {
    let spawned = thread::Builder::new().name("ir-notice-cursor".into()).spawn(move || {
        let result = match write {
            CursorWrite::Save(cursor) => {
                crate::ir::notice_cursor::save(&profile_root, &account, &cursor)
            }
            CursorWrite::Remove => crate::ir::notice_cursor::remove(&profile_root),
        };
        if let Err(error) = result {
            tracing::warn!(%error, "failed to store the BMS-IR notice cursor");
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "failed to start the BMS-IR notice cursor writer");
    }
}

/// 左上に出す文。
fn notices_message(notices: &[Notice], text: Localizer) -> String {
    let mut lines = vec![text.text("toast-ir-notices-title")];
    for notice in notices.iter().take(SHOWN_LINES) {
        let mut args = FluentArgs::new();
        args.set("rival", notice.rival_name.as_str());
        args.set("title", notice.title.as_str());
        let key = match &notice.values {
            NoticeValues::Score { mine, theirs } => {
                args.set("mine", mine.to_string());
                args.set("theirs", theirs.to_string());
                "toast-ir-notices-score"
            }
            NoticeValues::Bp { mine, theirs } => {
                args.set("mine", mine.to_string());
                args.set("theirs", theirs.to_string());
                "toast-ir-notices-bp"
            }
            NoticeValues::Lamp { mine, theirs } => {
                args.set("mine", mine.as_str());
                args.set("theirs", theirs.as_str());
                "toast-ir-notices-lamp"
            }
        };
        lines.push(text.format(key, &args));
    }
    if notices.len() > SHOWN_LINES {
        let mut args = FluentArgs::new();
        args.set("count", notices.len() - SHOWN_LINES);
        lines.push(text.format("toast-ir-notices-more", &args));
    }
    lines.join("\n")
}

impl WinitApp {
    /// 毎フレーム呼ぶ。選曲とリザルト以外では、取得中のものを打ち切って何もしない。
    pub(super) fn tick_ir_notices(&mut self) {
        let visible = matches!(self.view_state(), AppViewState::Select | AppViewState::Result);
        if !visible
            || self.viewer_mode
            || !self.boot.profile_config.ir.notify_rival_beats
            || !self.first_frame_startup_completed
            || self.deferred_boot.is_some()
            || self.jobs.profile_change.is_some()
            || crate::cli::latency_validation_enabled()
        {
            self.jobs.ir_notices.in_flight = None;
            if !self.boot.profile_config.ir.notify_rival_beats {
                self.jobs.ir_notices.queue.clear();
            }
            return;
        }
        let Some((identity, key)) = AccountKey::from_ir_config(&self.boot.profile_config.ir) else {
            self.jobs.ir_notices.in_flight = None;
            self.jobs.ir_notices.queue.clear();
            return;
        };
        let profile_root = self.boot.profile_paths.root_dir.clone();
        if self.jobs.ir_notices.sync_account(&key) {
            write_cursor(
                profile_root.clone(),
                identity.source_prefix().to_string(),
                CursorWrite::Remove,
            );
            // 消すのを待たずに、次の取得は初回にする。
            self.jobs.ir_notices.cursor = Cursor::Known(None);
        }

        if let Some(in_flight) = &self.jobs.ir_notices.in_flight {
            let reply = match in_flight.reply.try_recv() {
                Ok(reply) => Some(reply),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Reply::Failed(SiteSettingsError::Network))
                }
            };
            if let Some(reply) = reply
                && let Some(write) = self.jobs.ir_notices.finish(reply, Instant::now())
            {
                write_cursor(profile_root.clone(), identity.source_prefix().to_string(), write);
            }
        }

        self.show_ir_notices();

        if !self.jobs.ir_notices.due(Instant::now()) {
            return;
        }
        let (reply_tx, reply) = mpsc::channel();
        let (cancel, cancelled) = oneshot::channel::<()>();
        let cursor = self.jobs.ir_notices.cursor.clone();
        let event_proxy = self.event_proxy.clone();
        let now_unix = now_unix_seconds();
        let spawned = thread::Builder::new().name("ir-notices".into()).spawn(move || {
            let result =
                tokio::runtime::Builder::new_current_thread().enable_all().build().map(|runtime| {
                    runtime.block_on(async {
                        let work = async {
                            match BmsIrClient::new(&identity.base_url) {
                                Ok(client) => {
                                    request(
                                        client,
                                        &identity,
                                        &key,
                                        &profile_root,
                                        now_unix,
                                        cursor,
                                    )
                                    .await
                                }
                                Err(_) => Reply::Failed(SiteSettingsError::Network),
                            }
                        };
                        tokio::select! {
                            biased;
                            _ = cancelled => None,
                            reply = work => Some(reply),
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
                self.jobs.ir_notices.in_flight = Some(InFlight { reply, _cancel: cancel });
                // 打ち切った分もサーバーでは数えられる。結果が無くても間隔は空ける。
                self.jobs.ir_notices.next_at = Instant::now().checked_add(MIN_INTERVAL);
            }
            Err(error) => {
                tracing::warn!(%error, "failed to start the BMS-IR notice worker");
                self.jobs.ir_notices.next_at = Instant::now().checked_add(DEFAULT_INTERVAL);
            }
        }
    }

    /// ほかの知らせが出ていないときに、たまった分をまとめて出す。
    fn show_ir_notices(&mut self) {
        let busy = self
            .smoke
            .left_overlay_toast
            .as_ref()
            .is_some_and(|toast| toast.shown_at.elapsed() < toast.duration);
        if busy || self.jobs.ir_notices.queue.is_empty() {
            return;
        }
        let notices = std::mem::take(&mut self.jobs.ir_notices.queue);
        let message =
            notices_message(&notices, Localizer::new(self.boot.profile_config.ui.locale()));
        self.show_left_overlay_toast_for(message, LEFT_OVERLAY_DETAIL_TOAST_DURATION);
    }
}

#[cfg(test)]
#[path = "ir_notices/tests.rs"]
mod tests;
