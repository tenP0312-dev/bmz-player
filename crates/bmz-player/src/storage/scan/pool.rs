//! The thread pool a scan parses and lists directories on (Issue #219).
//!
//! rayon's global pool has one thread per logical core at normal priority, and the skin
//! decoder shares it. A scan that used all of it competed with the window thread, the
//! gameplay thread and the audio callback. A scan runs on its own pool instead, with
//! about half the cores by default and a lowered thread priority.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use rayon::{ThreadPool, ThreadPoolBuilder};

/// Threads the next scan uses; 0 until a scan configures it.
static CONFIGURED: AtomicUsize = AtomicUsize::new(0);
static POOL: Mutex<Option<(usize, Arc<ThreadPool>)>> = Mutex::new(None);

/// The thread count for `configured` (`scan.threads`; 0 = automatic) on a machine with
/// `cores` logical cores: half of them, at least one.
pub(crate) fn thread_count(configured: u32, cores: usize) -> usize {
    if configured > 0 { configured as usize } else { (cores / 2).max(1) }
}

pub(super) fn configure(configured: u32) {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    CONFIGURED.store(thread_count(configured, cores), Ordering::Relaxed);
}

fn pool() -> Option<Arc<ThreadPool>> {
    let threads = CONFIGURED.load(Ordering::Relaxed);
    if threads == 0 {
        return None;
    }
    let mut slot = POOL.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((built, pool)) = slot.as_ref()
        && *built == threads
    {
        return Some(Arc::clone(pool));
    }
    let built = ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|index| format!("song-scan-{index}"))
        .start_handler(|_| lower_current_thread_priority())
        .build();
    match built {
        Ok(pool) => {
            let pool = Arc::new(pool);
            *slot = Some((threads, Arc::clone(&pool)));
            Some(pool)
        }
        Err(error) => {
            tracing::warn!(%error, "failed to build the song scan thread pool; using the global pool");
            None
        }
    }
}

/// Runs `work` so that rayon parallel iterators inside it use the scan pool.
pub(super) fn install<R: Send>(work: impl FnOnce() -> R + Send) -> R {
    match pool() {
        Some(pool) => pool.install(work),
        None => work(),
    }
}

/// Lowers the calling thread below the window, gameplay and audio threads.
#[cfg(target_os = "linux")]
pub(crate) fn lower_current_thread_priority() {
    // Per thread on Linux: `who` is a thread id. Raising the nice value needs no privilege.
    let tid = unsafe { libc::syscall(libc::SYS_gettid) } as libc::id_t;
    let result = unsafe { libc::setpriority(libc::PRIO_PROCESS, tid, 10) };
    if result != 0 {
        tracing::debug!("failed to lower the song scan thread priority");
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn lower_current_thread_priority() {
    // QOS_CLASS_UTILITY: below the user-interactive threads, off the efficiency-core limit.
    const QOS_CLASS_UTILITY: u32 = 0x11;
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
    }
    let result = unsafe { pthread_set_qos_class_self_np(QOS_CLASS_UTILITY, 0) };
    if result != 0 {
        tracing::debug!("failed to lower the song scan thread priority");
    }
}

#[cfg(windows)]
pub(crate) fn lower_current_thread_priority() {
    crate::generated_preview::lower_current_thread_priority();
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub(crate) fn lower_current_thread_priority() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_count_is_half_the_cores_and_never_zero() {
        assert_eq!(thread_count(0, 16), 8);
        assert_eq!(thread_count(0, 4), 2);
        assert_eq!(thread_count(0, 2), 1);
        assert_eq!(thread_count(0, 1), 1);
        assert_eq!(thread_count(3, 16), 3);
    }

    #[test]
    fn installed_work_runs_on_a_low_priority_pool_of_the_configured_size() {
        CONFIGURED.store(2, Ordering::Relaxed);
        let (threads, names) = install(|| {
            use rayon::prelude::*;
            let names: Vec<String> = (0..64)
                .into_par_iter()
                .map(|_| std::thread::current().name().unwrap_or("").to_owned())
                .collect();
            (rayon::current_num_threads(), names)
        });
        assert_eq!(threads, 2);
        assert!(names.iter().all(|name| name.starts_with("song-scan-")));
        #[cfg(target_os = "linux")]
        {
            let priority = install(|| {
                let tid = unsafe { libc::syscall(libc::SYS_gettid) } as libc::id_t;
                unsafe { libc::getpriority(libc::PRIO_PROCESS, tid) }
            });
            assert!(priority >= 10, "pool threads are not lowered: nice {priority}");
        }
    }
}
