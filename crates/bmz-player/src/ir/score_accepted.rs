//! BMS-IR がスコアを受け付けたことを、送信側から画面側へ伝える。
//!
//! 送信はリザルト・背景・手動のどれからでも起きるため、アカウントごとの件数と時刻だけを持つ。

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

type Latest = HashMap<(String, String), (u64, Instant)>;

static ACCEPTED: LazyLock<Mutex<Latest>> = LazyLock::new(Mutex::default);

pub(crate) fn note(provider_key: &str, account_id: &str) {
    let mut accepted = ACCEPTED.lock().unwrap_or_else(|error| error.into_inner());
    let entry = accepted
        .entry((provider_key.to_string(), account_id.to_string()))
        .or_insert((0, Instant::now()));
    *entry = (entry.0 + 1, Instant::now());
}

/// `(通し番号, 受け付けた時刻)`。
pub(crate) fn latest(provider_key: &str, account_id: &str) -> Option<(u64, Instant)> {
    ACCEPTED
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(&(provider_key.to_string(), account_id.to_string()))
        .copied()
}
