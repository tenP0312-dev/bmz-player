//! キーコンフィグの入力待ちで、E4に割り当て済みのボタンを押している間の判定。
//!
//! 待ち受け中は最初に押したボタンがそのまま割り当てになる。E4を割り当て済みの人が
//! E4を割り当て直せるように、E4は離したときに決める。短押しで割り当て、
//! [`SYSTEM_BUTTON_LONG_HOLD`] 以上押し続けると取り消す。

use std::time::Instant;

use super::layer::SYSTEM_BUTTON_LONG_HOLD;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) struct ListenE4Hold {
    /// 解決前の生のボタン名。割り当てにそのまま使う。
    raw: String,
    down_at: Instant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) enum ListenE4Outcome {
    /// 短押し。押したボタン自身を割り当てる。
    Assign(String),
    /// 長押し。割り当てを変えずに待ち受けをやめる。
    Cancel,
}

impl ListenE4Hold {
    pub(in crate::app) fn new(raw: &str, now: Instant) -> Self {
        Self { raw: raw.to_string(), down_at: now }
    }

    pub(in crate::app) fn raw(&self) -> &str {
        &self.raw
    }

    /// 押し続けて長押しの時間に届いたか。frameごとの判定に使う。
    pub(in crate::app) fn long_held(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.down_at) >= SYSTEM_BUTTON_LONG_HOLD
    }

    /// 離したときの結果。frameの更新より先にReleaseが届いた場合も長押しとして扱う。
    pub(in crate::app) fn release(self, now: Instant) -> ListenE4Outcome {
        if self.long_held(now) {
            ListenE4Outcome::Cancel
        } else {
            ListenE4Outcome::Assign(self.raw)
        }
    }
}
