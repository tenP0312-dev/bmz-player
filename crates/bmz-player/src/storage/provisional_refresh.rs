//! 仮登録の行を BMZ の解析で置き換える（Issue #66）。
//!
//! 仮の行は beatoraja の曲 DB から取り込んだ値で、普通のスキャンは読み直さない。
//! 置き換えは次の 2 つだけで起きる：
//!
//! - 遊んだ譜面：プレイの読み込みのあと、別スレッドで [`refresh_provisional_file`]。
//! - 裏の置き換え：選曲画面で止まっている間に [`refresh_provisional_batch`] を少しずつ呼ぶ。
//!
//! どちらも普通のスキャンと同じ取り込み（`import_chart_file`）を 1 ファイルずつ呼ぶ。
//! 書き込みの後は `import_version` が今の版になる。

use std::time::Duration;

use anyhow::Result;

use super::import::import_chart_file;
use super::library_db::{LibraryDatabase, ProvisionalFile};

/// 裏の置き換えで、1 回に取り出す行数。
pub const REFRESH_BATCH: usize = 16;
/// 裏の置き換えで、1 譜面ごとに休む時間。CPU を使いすぎないため。
pub const REFRESH_PAUSE: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RefreshReport {
    pub refreshed: u64,
    pub failed: u64,
    /// 止める合図で途中で終わった。
    pub stopped: bool,
    /// これ以上、置き換える行がない。
    pub finished: bool,
}

/// 1 ファイルを BMZ の解析で置き換える。
pub fn refresh_provisional_file(db: &mut LibraryDatabase, file: &ProvisionalFile) -> Result<()> {
    import_chart_file(db, &file.path, file.root_id, None, now_unix_seconds())?;
    Ok(())
}

/// 仮の行を最大 `limit` 件置き換える。`cursor` は呼び出しをまたいで持つ（失敗した行を
/// 何度も試さないため）。`should_stop` が真になったら、次の譜面の前で止まる。
/// 譜面ごとに `pause` だけ休む。
pub fn refresh_provisional_batch(
    db: &mut LibraryDatabase,
    cursor: &mut i64,
    limit: usize,
    pause: Duration,
    should_stop: &dyn Fn() -> bool,
) -> Result<RefreshReport> {
    let mut report = RefreshReport::default();
    let files = db.provisional_chart_files(*cursor, limit)?;
    report.finished = files.is_empty();
    for file in files {
        if should_stop() {
            report.stopped = true;
            report.finished = false;
            return Ok(report);
        }
        *cursor = file.chart_file_id;
        match refresh_provisional_file(db, &file) {
            Ok(()) => report.refreshed += 1,
            Err(error) => {
                report.failed += 1;
                tracing::warn!(path = %file.path.display(), error = %format!("{error:#}"), "provisional chart refresh failed");
            }
        }
        if !pause.is_zero() {
            std::thread::sleep(pause);
        }
    }
    Ok(report)
}

fn now_unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}
