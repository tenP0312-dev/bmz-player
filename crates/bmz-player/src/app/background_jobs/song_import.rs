//! beatoraja の曲 DB の確認（dry-run）と取り込み（Issue #94、S3）。
//!
//! 読み取りと書き込みは別スレッドで行い、進み具合を画面へ返す。取り込み中は、
//! 曲のスキャン・難易度表の保存・裏の置き換えを始めない（`maintenance.rs` など）。
//! 逆に、それらが動いているときは取り込みを始めない。

use super::*;
use crate::storage::beatoraja_song_import::{
    ImportCancelled, ImportRequest, SongRoot, plan_import_with_progress, resolve_beatoraja_dir,
    write_import_with_progress,
};

impl WinitApp {
    fn song_import_localizer(&self) -> Localizer {
        Localizer::new(self.boot.profile_config.ui.locale())
    }

    /// 取り込みを始められない理由（翻訳した文）。始められるなら `None`。
    fn song_import_blocked_reason(&self) -> Option<String> {
        let text = self.song_import_localizer();
        if self.jobs.pending_song_import.is_some() {
            return Some(text.text("settings-song-import-error-running"));
        }
        let scanning = self.jobs.song_scan.pending.is_some()
            || !self.jobs.song_scan.queued.is_empty()
            || self.jobs.table_fetch.pending_store.is_some()
            || !self.select_maintenance_allowed();
        scanning.then(|| text.text("settings-song-import-error-busy"))
    }

    pub(in crate::app) fn spawn_beatoraja_song_import(&mut self, request: SongImportRequest) {
        let text = self.song_import_localizer();
        if let Some(reason) = self.song_import_blocked_reason() {
            if let Some(egui) = self.ui.egui.as_mut() {
                egui.reject_song_import(reason);
            }
            return;
        }
        // 確認（dry-run）も取り込みも、曲フォルダが未登録・全部無効なら始めない。
        if !SongRoot::any_user_registered(&self.boot.app_config) {
            if let Some(egui) = self.ui.egui.as_mut() {
                egui.reject_song_import(text.text("settings-song-import-error-no-roots"));
            }
            return;
        }
        let entries =
            crate::songs_cmd::configured_library_roots(&self.boot.app_config, &self.boot.app_paths);
        let roots = SongRoot::from_entries(&entries);
        let scanned_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX));
        let mode = request.mode;
        let import_request = ImportRequest {
            beatoraja_dir: resolve_beatoraja_dir(&request.dir),
            roots,
            mappings: request.mappings,
            scanned_at,
        };
        let library_db_path = self.boot.app_paths.library_db.clone();
        let (tx, rx) = mpsc::channel();
        let done = Arc::new(AtomicU64::new(0));
        let total = Arc::new(AtomicU64::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (worker_done, worker_total, worker_cancel) =
            (Arc::clone(&done), Arc::clone(&total), Arc::clone(&cancel));
        let spawned =
            thread::Builder::new().name("beatoraja-song-import".to_string()).spawn(move || {
                let progress = |done: u64, total: u64| {
                    worker_done.store(done, Ordering::Relaxed);
                    worker_total.store(total, Ordering::Relaxed);
                    !worker_cancel.load(Ordering::Relaxed)
                };
                let result = match mode {
                    SongImportMode::Preview => {
                        plan_import_with_progress(&import_request, |_| Ok(()), progress)
                            .map(SongImportOutcome::Previewed)
                    }
                    SongImportMode::Import => (|| {
                        migrate_library_db(&library_db_path)?;
                        let mut db = LibraryDatabase::open(&library_db_path)?;
                        write_import_with_progress(&mut db, &import_request, progress)
                    })()
                    .map(SongImportOutcome::Imported),
                };
                let _ = tx.send(result);
            });
        if let Err(error) = spawned {
            tracing::error!(%error, "failed to spawn the beatoraja song import thread");
            if let Some(egui) = self.ui.egui.as_mut() {
                egui.reject_song_import(tr_failed(text, &error.to_string()));
            }
            return;
        }
        self.jobs.pending_song_import =
            Some(PendingSongImport { mode, finished: rx, done, total, cancel });
        if let Some(egui) = self.ui.egui.as_mut() {
            egui.begin_song_import(mode);
        }
        tracing::info!(?mode, "started beatoraja song db import");
    }

    pub(in crate::app) fn cancel_beatoraja_song_import(&mut self) {
        if let Some(pending) = &self.jobs.pending_song_import {
            pending.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub(in crate::app) fn poll_pending_song_import(&mut self) {
        let Some(pending) = self.jobs.pending_song_import.take() else {
            return;
        };
        if let Some(egui) = self.ui.egui.as_mut() {
            egui.set_song_import_progress(
                pending.done.load(Ordering::Relaxed),
                pending.total.load(Ordering::Relaxed),
            );
        }
        let text = self.song_import_localizer();
        let result = match pending.finished.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                self.jobs.pending_song_import = Some(pending);
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(anyhow::anyhow!("the import worker stopped unexpectedly"))
            }
        };
        let mode = pending.mode;
        match result {
            Ok(SongImportOutcome::Previewed(report)) => {
                tracing::info!(importable = report.importable, "beatoraja song db checked");
                if let Some(egui) = self.ui.egui.as_mut() {
                    egui.finish_song_import_preview(report);
                }
            }
            Ok(SongImportOutcome::Imported(report)) => {
                tracing::info!(written = report.written, "beatoraja song db imported");
                self.after_song_import_wrote_rows();
                if let Some(egui) = self.ui.egui.as_mut() {
                    egui.finish_song_import(report);
                }
            }
            Err(error) if error.downcast_ref::<ImportCancelled>().is_some() => {
                tracing::info!(?mode, "beatoraja song db import cancelled");
                if mode == SongImportMode::Import {
                    // 止めるまでに書いた行は残る。選曲画面へ反映する。
                    self.after_song_import_wrote_rows();
                }
                if let Some(egui) = self.ui.egui.as_mut() {
                    egui.finish_song_import_cancelled();
                }
            }
            Err(error) => {
                tracing::error!(error = %format_error_chain(&error), "beatoraja song db import failed");
                if let Some(egui) = self.ui.egui.as_mut() {
                    egui.fail_song_import(tr_failed(text, &format!("{error:#}")));
                }
            }
        }
    }

    fn after_song_import_wrote_rows(&mut self) {
        self.invalidate_select_folder_summaries();
        self.reload_select_items();
        self.jobs.provisional_refresh.wake_after_import();
    }
}

fn tr_failed(text: Localizer, detail: &str) -> String {
    let mut args = FluentArgs::new();
    args.set("detail", detail.to_string());
    text.format("settings-song-import-error-failed", &args)
}
