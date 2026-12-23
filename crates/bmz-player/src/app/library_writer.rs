//! `library.db` writes that the window thread used to issue itself (Issue #219).
//!
//! A scan, a table store or the provisional refresh can hold the SQLite write lock for
//! hundreds of milliseconds (a batch commit, the search index rebuild) and a write that
//! meets it waits up to rusqlite's busy timeout. The window thread therefore hands such
//! writes to this worker, which owns its own connection and runs them in submission
//! order, and picks the result up on a later frame.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Weak};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};

use crate::screens::play_session::NormalizationAnalysisSaver;
use crate::storage::library_db::LibraryDatabase;

/// The worker may wait for a long writer (index rebuild); it blocks no frame.
const WRITER_BUSY_TIMEOUT: Duration = Duration::from_secs(60);

type Job = Box<dyn FnOnce(Result<&mut LibraryDatabase, String>) + Send>;

pub(super) struct LibraryWriter {
    /// Behind an `Arc` so that handles given to other threads hold it only weakly and
    /// cannot keep the worker alive past `drop`.
    tx: Option<Arc<Sender<(PathBuf, Job)>>>,
    worker: Option<thread::JoinHandle<()>>,
    /// Song scope publications still running, in submission order.
    publishes: Vec<Receiver<Result<()>>>,
}

impl LibraryWriter {
    pub(super) fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        match thread::Builder::new().name("library-write".into()).spawn(move || run_worker(rx)) {
            Ok(worker) => {
                Self { tx: Some(Arc::new(tx)), worker: Some(worker), publishes: Vec::new() }
            }
            Err(error) => {
                tracing::warn!(%error, "library write worker unavailable");
                Self { tx: None, worker: None, publishes: Vec::new() }
            }
        }
    }

    /// Runs `write` on the worker. The receiver yields its result.
    pub(super) fn submit<T: Send + 'static>(
        &self,
        library_db: &Path,
        write: impl FnOnce(&mut LibraryDatabase) -> Result<T> + Send + 'static,
    ) -> Receiver<Result<T>> {
        let (reply, result) = mpsc::channel();
        let job: Job = Box::new(move |database| {
            let outcome = match database {
                Ok(database) => write(database),
                Err(error) => Err(anyhow!(error)),
            };
            let _ = reply.send(outcome);
        });
        if let Some(tx) = &self.tx
            && tx.send((library_db.to_path_buf(), job)).is_ok()
        {
            return result;
        }
        // No worker: the reply sender was dropped with the job, so the receiver
        // reports a disconnect, which callers treat as a failed write.
        result
    }

    /// Saves volume analyses from a play preload thread without making it wait.
    /// The save is only a cache, so a failure is logged and dropped.
    pub(super) fn analysis_saver(&self, library_db: &Path) -> NormalizationAnalysisSaver {
        let tx = self.tx.as_ref().map(Arc::downgrade);
        let path = library_db.to_path_buf();
        NormalizationAnalysisSaver::new(move |chart_id, analysis| {
            let submitted = Instant::now();
            let job: Job = Box::new(move |database| {
                let outcome = match database {
                    Ok(database) => database.write_chart_normalization_analysis(chart_id, analysis),
                    Err(error) => Err(anyhow!(error)),
                };
                let waited_ms = submitted.elapsed().as_millis();
                match outcome {
                    // A long wait means another connection held the write lock.
                    Ok(()) if waited_ms >= 1_000 => tracing::info!(
                        chart_id,
                        waited_ms,
                        "saved chart volume normalization analysis after waiting for library.db"
                    ),
                    Ok(()) => {}
                    Err(error) => tracing::warn!(
                        chart_id,
                        waited_ms,
                        error = %format!("{error:#}"),
                        "failed to save chart volume normalization analysis"
                    ),
                }
            });
            let sent = tx
                .as_ref()
                .and_then(Weak::upgrade)
                .is_some_and(|tx| tx.send((path.clone(), job)).is_ok());
            if !sent {
                tracing::warn!(chart_id, "library write worker unavailable; analysis not saved");
            }
        })
    }

    pub(super) fn track_publish(&mut self, result: Receiver<Result<()>>) {
        self.publishes.push(result);
    }

    /// Finished song scope publications since the last call, as `(succeeded, failed)`.
    pub(super) fn take_finished_publishes(&mut self) -> (usize, usize) {
        let (mut succeeded, mut failed) = (0, 0);
        self.publishes.retain(|result| match result.try_recv() {
            Ok(Ok(())) => {
                succeeded += 1;
                false
            }
            Ok(Err(error)) => {
                tracing::error!(error = %format!("{error:#}"), "failed to update library song scope");
                failed += 1;
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(mpsc::TryRecvError::Disconnected) => {
                tracing::error!("library write worker stopped before updating the song scope");
                failed += 1;
                false
            }
        });
        (succeeded, failed)
    }

    #[cfg(test)]
    pub(super) fn has_pending_publish(&self) -> bool {
        !self.publishes.is_empty()
    }
}

impl Drop for LibraryWriter {
    fn drop(&mut self) {
        // Queued writes finish before the app exits.
        self.tx = None;
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            tracing::error!("library write worker panicked");
        }
    }
}

fn run_worker(jobs: Receiver<(PathBuf, Job)>) {
    let mut open: Option<(PathBuf, LibraryDatabase)> = None;
    while let Ok((path, job)) = jobs.recv() {
        if open.as_ref().is_none_or(|(opened, _)| *opened != path) {
            open = None;
            match LibraryDatabase::open(&path) {
                Ok(database) => {
                    if let Err(error) = database.conn().busy_timeout(WRITER_BUSY_TIMEOUT) {
                        tracing::warn!(%error, "failed to set the library write timeout");
                    }
                    open = Some((path.clone(), database));
                }
                Err(error) => {
                    job(Err(format!("failed to open library.db for writing: {error:#}")));
                    continue;
                }
            }
        }
        if let Some((_, database)) = open.as_mut() {
            job(Ok(database));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_run_in_order_off_the_caller_and_report_failures() {
        let dir = std::env::temp_dir().join(format!("bmz-library-writer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.db");
        crate::storage::migration::migrate_library_db(&path).unwrap();
        let writer = LibraryWriter::new();
        let caller = thread::current().id();
        let first = writer.submit(&path, move |_| Ok(thread::current().id()));
        let second = writer.submit(&path, |db| {
            db.conn().execute_batch("CREATE TABLE IF NOT EXISTS probe(x)")?;
            Ok(1)
        });
        let failing = writer.submit(&path, |db| {
            db.conn().execute_batch("THIS IS NOT SQL")?;
            Ok(())
        });
        let timeout = Duration::from_secs(10);
        assert_ne!(first.recv_timeout(timeout).unwrap().unwrap(), caller);
        assert_eq!(second.recv_timeout(timeout).unwrap().unwrap(), 1);
        assert!(failing.recv_timeout(timeout).unwrap().is_err());
        drop(writer);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn publishes_are_counted_when_they_finish() {
        let dir = std::env::temp_dir().join(format!("bmz-library-publish-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.db");
        crate::storage::migration::migrate_library_db(&path).unwrap();
        let mut writer = LibraryWriter::new();
        let ok = writer.submit(&path, |db| db.set_configured_song_roots(&[]));
        writer.track_publish(ok);
        let bad = writer.submit(&path, |_| -> Result<()> { Err(anyhow!("busy")) });
        writer.track_publish(bad);
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut totals = (0, 0);
        while writer.has_pending_publish() && std::time::Instant::now() < deadline {
            let (ok, bad) = writer.take_finished_publishes();
            totals = (totals.0 + ok, totals.1 + bad);
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(totals, (1, 1));
        drop(writer);
        let _ = std::fs::remove_dir_all(dir);
    }
}
