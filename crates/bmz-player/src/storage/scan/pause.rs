use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use rayon::prelude::*;

use crate::song_archive::ArchiveControl;

/// Holds a background scan while the app is outside Select, and cancels it on request.
///
/// A scan stops only where it holds no SQLite write transaction. Rayon workers never
/// wait on the pause: work not yet started is handed back, and an archive read in
/// progress is cancelled and repeated after the scan resumes. A cancel is final:
/// the scan returns what it has committed and does no further work. Without a handle
/// ([`ScanPause::default`]) a scan never pauses and cannot be cancelled.
#[derive(Clone, Default)]
pub struct ScanPause {
    state: Option<Arc<PauseState>>,
}

struct PauseState {
    /// Read by archive readers through [`ArchiveControl::cancelled`].
    flag: Arc<AtomicBool>,
    /// Counts pauses, so an interruption is recognized after a quick resume too.
    epoch: AtomicU64,
    /// Whether [`ScanPause::set_paused`] has any effect. A cancel-only handle ignores it.
    pausable: bool,
    cancelled: AtomicBool,
    paused: Mutex<bool>,
    resumed: Condvar,
}

impl ScanPause {
    pub fn new() -> Self {
        Self::with_pausable(true)
    }

    /// A handle that can only cancel; the scan never waits on it.
    pub fn cancel_only() -> Self {
        Self::with_pausable(false)
    }

    fn with_pausable(pausable: bool) -> Self {
        Self {
            state: Some(Arc::new(PauseState {
                flag: Arc::new(AtomicBool::new(false)),
                epoch: AtomicU64::new(0),
                pausable,
                cancelled: AtomicBool::new(false),
                paused: Mutex::new(false),
                resumed: Condvar::new(),
            })),
        }
    }

    /// Stops the scan at its next safe point. Archive reads in progress give up at once
    /// and a scan waiting on a pause wakes. Cannot be undone for this handle.
    pub fn cancel(&self) {
        let Some(state) = &self.state else {
            return;
        };
        state.cancelled.store(true, Ordering::SeqCst);
        // Archive readers watch this flag.
        state.flag.store(true, Ordering::SeqCst);
        let _guard = state.paused.lock().unwrap_or_else(|error| error.into_inner());
        state.resumed.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        self.state.as_ref().is_some_and(|state| state.cancelled.load(Ordering::SeqCst))
    }

    pub fn set_paused(&self, paused: bool) {
        let Some(state) = &self.state else {
            return;
        };
        if !state.pausable || state.cancelled.load(Ordering::SeqCst) {
            return;
        }
        let mut current = state.paused.lock().unwrap_or_else(|error| error.into_inner());
        if *current == paused {
            return;
        }
        *current = paused;
        if paused {
            state.epoch.fetch_add(1, Ordering::SeqCst);
        }
        state.flag.store(paused, Ordering::SeqCst);
        if !paused {
            state.resumed.notify_all();
        }
    }

    pub fn is_paused(&self) -> bool {
        self.state.as_ref().is_some_and(|state| state.flag.load(Ordering::SeqCst))
    }

    /// Blocks the calling scan thread until the app resumes the scan. Never call it
    /// on a rayon worker.
    pub(super) fn wait(&self) {
        let Some(state) = &self.state else {
            return;
        };
        let mut paused = state.paused.lock().unwrap_or_else(|error| error.into_inner());
        if !*paused || self.is_cancelled() {
            return;
        }
        let started = Instant::now();
        tracing::info!("song scan paused outside Select");
        while *paused && !self.is_cancelled() {
            paused = state.resumed.wait(paused).unwrap_or_else(|error| error.into_inner());
        }
        tracing::info!(paused_ms = started.elapsed().as_millis(), "song scan resumed");
    }

    pub(super) fn epoch(&self) -> u64 {
        self.state.as_ref().map_or(0, |state| state.epoch.load(Ordering::SeqCst))
    }

    /// Whether work begun at `epoch` may have been cut short by a pause.
    pub(super) fn interrupted_since(&self, epoch: u64) -> bool {
        self.is_paused() || self.epoch() != epoch
    }

    fn cancelled_error() -> anyhow::Error {
        anyhow::anyhow!("song scan cancelled")
    }

    /// Archive reads give up as soon as the scan pauses.
    pub(super) fn archive_control(&self) -> ArchiveControl {
        ArchiveControl {
            cancelled: self.state.as_ref().map(|state| Arc::clone(&state.flag)),
            ..Default::default()
        }
    }

    /// Repeats an archive operation that a pause cancelled, waiting on this thread.
    pub(super) fn retry_archive<T>(
        &self,
        mut operation: impl FnMut(&ArchiveControl) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let control = self.archive_control();
        loop {
            self.wait();
            if self.is_cancelled() {
                return Err(Self::cancelled_error());
            }
            let epoch = self.epoch();
            match operation(&control) {
                Err(_) if self.is_cancelled() => return Err(Self::cancelled_error()),
                Err(_) if self.interrupted_since(epoch) => continue,
                result => return result,
            }
        }
    }

    /// Maps `items` in parallel and returns the results in order. `work` returns
    /// `None` when a pause interrupted it; such items, and items not started while
    /// paused, run again after this thread waits for the scan to resume. After a cancel
    /// the items that did not complete stay `None`.
    pub(super) fn par_map<T: Sync, R: Send>(
        &self,
        items: &[T],
        work: impl Fn(&T) -> Option<R> + Sync,
    ) -> Vec<Option<R>> {
        let mut results: Vec<Option<R>> = items.iter().map(|_| None).collect();
        let mut pending: Vec<usize> = (0..items.len()).collect();
        loop {
            let done: Vec<(usize, Option<R>)> = super::pool::install(|| {
                pending
                    .par_iter()
                    .map(|&index| {
                        let result = if self.is_paused() { None } else { work(&items[index]) };
                        (index, result)
                    })
                    .collect()
            });
            pending.clear();
            for (index, result) in done {
                match result {
                    Some(result) => results[index] = Some(result),
                    None => pending.push(index),
                }
            }
            if pending.is_empty() || self.is_cancelled() {
                break;
            }
            self.wait();
        }
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    #[test]
    fn default_handle_never_pauses() {
        let pause = ScanPause::default();
        pause.set_paused(true);
        assert!(!pause.is_paused());
        pause.wait();
        assert!(pause.archive_control().cancelled.is_none());
    }

    #[test]
    fn wait_blocks_until_resumed() {
        let pause = ScanPause::new();
        pause.set_paused(true);
        let worker = {
            let pause = pause.clone();
            std::thread::spawn(move || {
                pause.wait();
                Instant::now()
            })
        };
        std::thread::sleep(Duration::from_millis(50));
        assert!(!worker.is_finished());
        let resumed_at = Instant::now();
        pause.set_paused(false);
        assert!(worker.join().unwrap() >= resumed_at);
    }

    #[test]
    fn par_map_repeats_paused_items_in_order_without_blocking_workers() {
        let pause = ScanPause::new();
        let calls = AtomicUsize::new(0);
        let items: Vec<usize> = (0..64).collect();
        let (paused_tx, paused_rx) = std::sync::mpsc::channel();
        // Resume only after the pause. Under a parallel test run the shared rayon pool can
        // start the paused item late; a resume sent before it would be lost and par_map
        // would wait forever.
        let resumer = {
            let pause = pause.clone();
            std::thread::spawn(move || {
                paused_rx.recv().unwrap();
                std::thread::sleep(Duration::from_millis(20));
                pause.set_paused(false);
            })
        };
        let results = pause.par_map(&items, |&item| {
            if calls.fetch_add(1, Ordering::SeqCst) == 3 {
                // The pause arrives while this item is in progress.
                pause.set_paused(true);
                paused_tx.send(()).unwrap();
                return None;
            }
            Some(item * 2)
        });
        drop(paused_tx);
        resumer.join().unwrap();
        let results: Vec<_> = results.into_iter().map(|result| result.unwrap()).collect();
        assert_eq!(results, items.iter().map(|item| item * 2).collect::<Vec<_>>());
        assert!(calls.load(Ordering::SeqCst) > items.len());
    }

    #[test]
    fn retry_archive_repeats_an_operation_cancelled_by_a_pause() {
        let pause = ScanPause::new();
        let mut attempts = 0;
        let result = pause.retry_archive(|control| {
            attempts += 1;
            if attempts == 1 {
                pause.set_paused(true);
                let error = control.check().unwrap_err();
                let resumer = pause.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(20));
                    resumer.set_paused(false);
                });
                return Err(error);
            }
            control.check()?;
            Ok(attempts)
        });
        assert_eq!(result.unwrap(), 2);
        // A real failure is not repeated.
        let failed: anyhow::Result<()> = pause.retry_archive(|_| anyhow::bail!("broken"));
        assert!(failed.is_err());
    }

    #[test]
    fn cancel_wakes_a_waiting_scan_and_is_final() {
        let pause = ScanPause::new();
        pause.set_paused(true);
        let worker = {
            let pause = pause.clone();
            std::thread::spawn(move || pause.wait())
        };
        std::thread::sleep(Duration::from_millis(50));
        assert!(!worker.is_finished());
        pause.cancel();
        worker.join().unwrap();
        assert!(pause.is_cancelled());
        // Resuming does not undo a cancel.
        pause.set_paused(false);
        assert!(pause.is_cancelled());
        let failed: anyhow::Result<()> = pause.retry_archive(|_| Ok(()));
        assert!(failed.is_err());
    }

    #[test]
    fn cancel_only_handle_never_pauses_but_cancels_archive_reads() {
        let pause = ScanPause::cancel_only();
        pause.set_paused(true);
        assert!(!pause.is_paused());
        assert!(pause.archive_control().check().is_ok());
        pause.cancel();
        assert!(pause.archive_control().check().is_err());
        assert!(!ScanPause::default().is_cancelled());
    }

    #[test]
    fn par_map_stops_after_a_cancel_and_returns_completed_items() {
        let pause = ScanPause::new();
        let items: Vec<usize> = (0..32).collect();
        pause.cancel();
        let results = pause.par_map(&items, |&item| Some(item));
        assert_eq!(results.len(), items.len());
        assert!(results.iter().all(Option::is_none));
    }
}
