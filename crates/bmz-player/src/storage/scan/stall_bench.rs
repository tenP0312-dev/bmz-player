//! Window-thread stall probe while a scan runs on its own thread (issue #219).
//!
//! Builds a synthetic library (small generated BMS files only), runs the app's scan on a
//! worker thread, and meanwhile plays the window thread: a 60 Hz loop that measures how
//! late it wakes, how long a Select-style read takes on its own read-only connection, and
//! how long the writes the window thread issues on the main `library.db` connection take
//! (`set_configured_song_roots`, run when a Library scan starts, and
//! `reconcile_configured_song_roots`, run when it finishes).
//!
//! ```text
//! BMZ_STALL_BENCH_FILES=20000 \
//!   cargo test -p bmz-player --release --lib -- --ignored --nocapture scan_stall_probe
//! ```
//!
//! `RAYON_NUM_THREADS` changes the parse pool; `BMZ_STALL_BENCH_FILES` the library size.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::pause::ScanPause;
use super::*;
use crate::config::app_config::{PathEntry, ScanConfig};
use crate::storage::library_db::LibraryDatabase;
use crate::storage::migration::migrate_library_db;

const TICK: Duration = Duration::from_micros(16_667);

fn config() -> ScanConfig {
    ScanConfig {
        follow_symlinks: false,
        use_everything: false,
        auto_rescan_on_startup: false,
        rescan_missing_files: true,
        bulk_index_rebuild: true,
        skip_playing_check: true,
        refresh_provisional_in_background: true,
        threads: 0,
    }
}

fn entry(path: &Path) -> PathEntry {
    PathEntry {
        path: path.to_string_lossy().into_owned(),
        enabled: true,
        recursive: true,
        disable_ir: false,
    }
}

/// A small but not trivial chart: about 600 notes over 16 measures, distinct per index.
fn chart_text(index: usize) -> String {
    let mut text = format!(
        "#TITLE Synthetic {index}\n#ARTIST Bench {}\n#BPM {}\n#PLAYLEVEL {}\n#WAV01 a.wav\n",
        index % 97,
        120 + index % 60,
        1 + index % 12
    );
    for measure in 1..=16 {
        for lane in ["11", "12", "13", "14", "15", "16", "18", "19"] {
            let mut data = String::new();
            for step in 0..16 {
                data.push_str(if (step + measure + index).is_multiple_of(3) { "01" } else { "00" });
            }
            text.push_str(&format!("#{measure:03}{lane}:{data}\n"));
        }
    }
    text
}

/// `files` charts, ten per song folder, written under `root` from `first` on.
fn write_charts(root: &Path, first: usize, files: usize) {
    for index in first..first + files {
        let dir = root.join(format!("song{:05}", index / 10));
        std::fs::create_dir_all(&dir).unwrap();
        let mut file = std::fs::File::create(dir.join(format!("c{index}.bms"))).unwrap();
        file.write_all(chart_text(index).as_bytes()).unwrap();
    }
}

fn process_cpu() -> Duration {
    // utime + stime of the whole process, in clock ticks (100 Hz on Linux).
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    let after_comm = stat.rsplit_once(')').unwrap().1;
    let fields: Vec<&str> = after_comm.split_whitespace().collect();
    let ticks: u64 = fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap();
    Duration::from_millis(ticks * 10)
}

#[derive(Default)]
struct Samples(Vec<f64>);

impl Samples {
    fn push(&mut self, d: Duration) {
        self.0.push(d.as_secs_f64() * 1000.0);
    }
    fn report(&mut self, label: &str) {
        if self.0.is_empty() {
            eprintln!("    {label:<34} (no samples)");
            return;
        }
        self.0.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let at = |q: f64| self.0[((self.0.len() - 1) as f64 * q) as usize];
        eprintln!(
            "    {label:<34} n={:<5} p50={:>8.2}ms p99={:>8.2}ms max={:>9.2}ms",
            self.0.len(),
            at(0.5),
            at(0.99),
            self.0[self.0.len() - 1]
        );
    }
}

struct Phase {
    name: &'static str,
    force: bool,
}

/// Runs one scan on a worker thread while this thread behaves like the window thread.
fn probe_phase(db_path: &Path, root: &Path, phase: &Phase, roots: &[PathEntry]) {
    let scan_done = Arc::new(AtomicBool::new(false));
    let progress_calls = Arc::new(AtomicU64::new(0));
    let worker_progress = Arc::new(Mutex::new(ScanProgress::default()));
    let cpu_before = process_cpu();
    let wall = Instant::now();
    let worker = {
        let (db_path, roots, done, calls, progress) = (
            db_path.to_owned(),
            roots.to_vec(),
            scan_done.clone(),
            progress_calls.clone(),
            worker_progress.clone(),
        );
        let force = phase.force;
        std::thread::Builder::new()
            .name("song-scan".into())
            .spawn(move || {
                migrate_library_db(&db_path).unwrap();
                let mut db = LibraryDatabase::open(&db_path).unwrap();
                let report = scan_song_roots_with_pause(
                    &mut db,
                    &roots,
                    &config(),
                    1_700_000_000,
                    force,
                    &ScanPause::default(),
                    |p| {
                        calls.fetch_add(1, Ordering::Relaxed);
                        *progress.lock().unwrap() = p;
                    },
                )
                .unwrap();
                done.store(true, Ordering::SeqCst);
                report
            })
            .unwrap()
    };

    // Probes. The window thread here only measures how late it wakes (its own work is
    // egui and the skin, which this test does not have). Select-style reads run on their
    // own thread, as select_list_loader does. The main-connection write that
    // `start_song_scan(Library)` issues on the window thread runs on a third thread, so
    // its wait is measured without delaying the wake loop.
    let (db_p, root_p, roots_p, done_p) =
        (db_path.to_owned(), root.to_owned(), roots.to_vec(), scan_done.clone());
    let reader = std::thread::spawn(move || {
        let (mut list, mut search, mut modes) =
            (Samples::default(), Samples::default(), Samples::default());
        let song_roots = vec![root_p.to_string_lossy().into_owned()];
        while !done_p.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(500));
            let started = Instant::now();
            if let Ok(read) = LibraryDatabase::open_read_only(&db_p) {
                let _ = read.list_charts_in_folder(&root_p.join("song00001").to_string_lossy());
                list.push(started.elapsed());
                let started = Instant::now();
                let _ = read.search_charts_limited("Synthetic 1234", 100);
                search.push(started.elapsed());
                let started = Instant::now();
                let _ = read.chart_modes_in_song_roots(
                    &song_roots,
                    crate::config::profile_config::ProfileConfig::new_default("b", "B", 0)
                        .score_modes(),
                );
                modes.push(started.elapsed());
            }
        }
        (list, search, modes)
    });
    let (db_w, done_w) = (db_path.to_owned(), scan_done.clone());
    let publisher = std::thread::spawn(move || {
        let main_db = LibraryDatabase::open(&db_w).unwrap();
        let mut publish = Samples::default();
        while !done_w.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(250));
            let started = Instant::now();
            let _ = main_db.set_configured_song_roots(&roots_p);
            publish.push(started.elapsed());
        }
        (main_db, publish)
    });
    let mut lateness = Samples::default();
    let mut progress_lock = Samples::default();
    let mut next = Instant::now() + TICK;
    while !scan_done.load(Ordering::SeqCst) {
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        }
        lateness.push(Instant::now().saturating_duration_since(next));
        next += TICK;
        let started = Instant::now();
        let _ = *worker_progress.lock().unwrap();
        progress_lock.push(started.elapsed());
    }
    let (mut read_list, mut read_search, mut read_modes) = reader.join().unwrap();
    let (main_db, mut publish) = publisher.join().unwrap();
    let report = worker.join().unwrap();
    let wall = wall.elapsed();
    let cpu = process_cpu() - cpu_before;

    eprintln!(
        "  [{}] wall {:.2}s, process CPU {:.2}s (x{:.2} cores), imported {}, skipped {}, \
         reused {}, bulk_index {}, progress callbacks {} ({:.0}/s)",
        phase.name,
        wall.as_secs_f64(),
        cpu.as_secs_f64(),
        cpu.as_secs_f64() / wall.as_secs_f64(),
        report.summary.imported,
        report.summary.skipped,
        report.summary.reused,
        report.summary.bulk_index_used,
        progress_calls.load(Ordering::Relaxed),
        progress_calls.load(Ordering::Relaxed) as f64 / wall.as_secs_f64()
    );
    eprintln!(
        "    timing ms: total {} discovery {} fingerprint {} skip_check {} parse {} write {} \
         commit {} batch_wait {} prune {}",
        report.timing.total_ms,
        report.timing.discovery_ms,
        report.timing.fingerprint_ms,
        report.timing.skip_check_ms,
        report.timing.parse_ms,
        report.timing.write_ms,
        report.timing.commit_ms,
        report.timing.batch_wait_ms,
        report.timing.prune_ms
    );
    lateness.report("window wake lateness (16.7ms tick)");
    progress_lock.report("progress mutex lock");
    read_list.report("read: list one folder");
    read_search.report("read: title search (LIKE)");
    read_modes.report("read: chart_modes_in_song_roots");
    publish.report("write: set_configured_song_roots");
    let late = lateness.0.iter().filter(|ms| **ms > 16.7).count();
    eprintln!("    ticks later than one frame: {late} of {}", lateness.0.len());

    // The completion step run on the window thread, timed after the scan.
    let mut main_db = main_db;
    let started = Instant::now();
    let removed = main_db.reconcile_configured_song_roots(roots).unwrap();
    eprintln!(
        "    reconcile_configured_song_roots (after scan, idle DB): {:.2}ms, removed {removed}",
        started.elapsed().as_secs_f64() * 1000.0
    );
}

#[test]
#[ignore = "benchmark: builds a synthetic library and takes minutes"]
fn scan_stall_probe() {
    let files: usize =
        std::env::var("BMZ_STALL_BENCH_FILES").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000);
    let dir: PathBuf = std::env::temp_dir().join(format!("bmz-stall-bench-{}", std::process::id()));
    let root = dir.join("songs");
    std::fs::create_dir_all(&root).unwrap();
    let db_path = dir.join("library.db");
    let t = Instant::now();
    write_charts(&root, 0, files);
    eprintln!(
        "synthetic library: {files} charts in {:.1}s, rayon threads {}",
        t.elapsed().as_secs_f64(),
        rayon::current_num_threads()
    );
    let roots = vec![entry(&root)];

    // Baseline: the same loop with no scan running (a short idle DB).
    migrate_library_db(&db_path).unwrap();
    {
        let idle_start = Instant::now();
        let mut lateness = Samples::default();
        let mut next = Instant::now() + TICK;
        while idle_start.elapsed() < Duration::from_secs(3) {
            let now = Instant::now();
            if next > now {
                std::thread::sleep(next - now);
            }
            lateness.push(Instant::now().saturating_duration_since(next));
            next += TICK;
        }
        eprintln!("  [idle baseline, no scan]");
        lateness.report("window wake lateness (16.7ms tick)");
    }

    probe_phase(
        &db_path,
        &root,
        &Phase { name: "1 first import (empty DB, bulk path)", force: false },
        &roots,
    );
    probe_phase(
        &db_path,
        &root,
        &Phase { name: "2 rescan, nothing changed", force: false },
        &roots,
    );
    // 600 new files: below the bulk threshold, so every index stays and is updated.
    write_charts(&root, files, 600);
    probe_phase(
        &db_path,
        &root,
        &Phase { name: "3 +600 new files, indexes kept", force: false },
        &roots,
    );
    probe_phase(
        &db_path,
        &root,
        &Phase { name: "4 forced rescan of everything", force: true },
        &roots,
    );
    let _ = std::fs::remove_dir_all(&dir);
}
