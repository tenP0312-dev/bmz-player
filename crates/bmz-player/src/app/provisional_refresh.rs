//! beatoraja の曲 DB から取り込んだ仮の行の置き換え（Issue #66）。
//!
//! - 遊んだ譜面：プレイの読み込みのあと、別スレッドで 1 件だけ置き換える。
//! - 裏の置き換え：選曲画面で止まっている間だけ、1 スレッドで少しずつ置き換える。
//!   Select 以外（Decide・Play・Result など）では止まり、戻ると続きから進む。

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::storage::library_db::LibraryDatabase;
use crate::storage::provisional_refresh::{
    REFRESH_BATCH, REFRESH_PAUSE, refresh_provisional_batch, refresh_provisional_file,
};
use crate::storage::scan::ScanPause;

use super::*;

/// 遊ぶ譜面の行が仮なら、別スレッドで BMZ の解析に置き換える。プレイの開始を待たせない。
pub(super) fn spawn_replace_played_chart(
    library: &LibraryDatabase,
    library_db_path: &Path,
    chart_id: i64,
) {
    let file = match library.provisional_chart_file_for_chart(chart_id) {
        Ok(Some(file)) => file,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(chart_id, error = %format!("{error:#}"), "provisional row lookup failed");
            return;
        }
    };
    let path = library_db_path.to_path_buf();
    let spawned =
        std::thread::Builder::new().name("provisional-replace".to_string()).spawn(move || {
            let result = LibraryDatabase::open(&path)
                .and_then(|mut db| refresh_provisional_file(&mut db, &file));
            match result {
                Ok(()) => tracing::info!(chart_id, "replaced the provisional chart row"),
                Err(error) => tracing::warn!(
                    chart_id,
                    error = %format!("{error:#}"),
                    "failed to replace the provisional chart row"
                ),
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "failed to spawn the provisional replace thread");
    }
}

/// 裏の置き換えスレッドの持ち主。
#[derive(Default)]
pub(super) struct ProvisionalRefreshRuntime {
    pause: ScanPause,
    started: bool,
    finished: Arc<AtomicBool>,
}

impl ProvisionalRefreshRuntime {
    pub(super) fn new() -> Self {
        Self { pause: ScanPause::new(), started: false, finished: Arc::default() }
    }

    pub(super) fn set_paused(&self, paused: bool) {
        self.pause.set_paused(paused);
    }

    /// 取り込みで仮の行が増えたとき、仮の行がなくて終わっていたスレッドを、また起こせるようにする。
    /// まだ動いているスレッドは、増えた行も順に拾う。
    pub(super) fn wake_after_import(&mut self) {
        if self.finished.load(Ordering::Relaxed) {
            self.started = false;
            self.finished = Arc::default();
        }
    }
}

impl WinitApp {
    /// Select で静かなときに呼ぶ。設定が ON なら、裏の置き換えスレッドを 1 つ起こして進める。
    pub(super) fn tick_provisional_refresh(&mut self) {
        let runtime = &mut self.jobs.provisional_refresh;
        let enabled = self.boot.app_config.scan.refresh_provisional_in_background;
        // 曲スキャンも library.db に長く書くので、重ならないよう待つ。
        let busy = self.jobs.song_scan.pending.is_some()
            || self.jobs.table_fetch.pending_store.is_some()
            || self.jobs.pending_song_import.is_some();
        runtime.pause.set_paused(!enabled || busy);
        if !enabled || runtime.started || runtime.finished.load(Ordering::Relaxed) {
            return;
        }
        runtime.started = true;
        let path = self.boot.app_paths.library_db.clone();
        let pause = runtime.pause.clone();
        let finished = Arc::clone(&runtime.finished);
        let spawned = std::thread::Builder::new()
            .name("provisional-refresh".to_string())
            .spawn(move || {
                if let Err(error) = run_background_refresh(&path, &pause) {
                    tracing::warn!(error = %format!("{error:#}"), "background provisional refresh stopped");
                }
                finished.store(true, Ordering::Relaxed);
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "failed to spawn the provisional refresh thread");
            runtime.finished.store(true, Ordering::Relaxed);
        }
    }
}

fn run_background_refresh(library_db_path: &Path, pause: &ScanPause) -> anyhow::Result<()> {
    let mut db = LibraryDatabase::open(library_db_path)?;
    let total = db.count_provisional_charts()?;
    if total == 0 {
        return Ok(());
    }
    tracing::info!(total, "background provisional refresh started");
    let (mut cursor, mut refreshed, mut failed) = (0_i64, 0_u64, 0_u64);
    loop {
        while pause.is_paused() {
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        let report =
            refresh_provisional_batch(&mut db, &mut cursor, REFRESH_BATCH, REFRESH_PAUSE, &|| {
                pause.is_paused()
            })?;
        refreshed += report.refreshed;
        failed += report.failed;
        if report.finished {
            break;
        }
    }
    tracing::info!(refreshed, failed, "background provisional refresh finished");
    Ok(())
}
