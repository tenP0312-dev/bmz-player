//! A bulk scan that drops and rebuilds search indexes imports exactly what a normal one does.

use std::collections::BTreeSet;
use std::io::Write;

use rusqlite::Connection;

use super::*;
use crate::storage::common::configure_connection;
use crate::storage::library_db::LibraryDatabase;
use crate::storage::migration::{LIBRARY_MIGRATIONS, run_migrations};

fn config(bulk_index_rebuild: bool) -> ScanConfig {
    scan_config(bulk_index_rebuild, true)
}

fn scan_config(bulk_index_rebuild: bool, skip_playing_check: bool) -> ScanConfig {
    ScanConfig {
        follow_symlinks: true,
        use_everything: false,
        auto_rescan_on_startup: false,
        rescan_missing_files: true,
        bulk_index_rebuild,
        skip_playing_check,
        refresh_provisional_in_background: true,
        threads: 0,
    }
}

fn db() -> LibraryDatabase {
    let mut conn = Connection::open_in_memory().unwrap();
    configure_connection(&conn).unwrap();
    run_migrations(&mut conn, LIBRARY_MIGRATIONS).unwrap();
    LibraryDatabase::from_connection(conn)
}

fn library(count: usize) -> tempfile::TempDir {
    let root = tempfile::Builder::new().prefix("bmz-bulk-scan-").tempdir().unwrap();
    for i in 0..count {
        let dir = root.path().join(format!("song{:04}", i / 4));
        std::fs::create_dir_all(&dir).unwrap();
        let mut file = std::fs::File::create(dir.join(format!("c{}.bms", i % 4))).unwrap();
        // Every 10th chart trips bms-rs's playing check (zero BPM change, no #TOTAL).
        let odd = if i % 10 == 0 { "#BPM01 0\n#00208:01\n" } else { "#TOTAL 250\n" };
        write!(
            file,
            "#TITLE Song {i}\n#ARTIST A{}\n#BPM {}\n{odd}#WAV01 a.wav\n#00111:0101\n#00211:01010101\n",
            i % 7,
            120 + i % 50
        )
        .unwrap();
    }
    root
}

fn entry(root: &Path) -> PathEntry {
    PathEntry {
        path: root.to_string_lossy().into_owned(),
        enabled: true,
        recursive: true,
        disable_ir: false,
    }
}

fn indexes(db: &LibraryDatabase) -> BTreeSet<String> {
    let mut stmt = db
        .conn()
        .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND sql IS NOT NULL")
        .unwrap();
    stmt.query_map([], |row| row.get::<_, String>(0)).unwrap().map(Result::unwrap).collect()
}

/// Everything a scan wrote, without row ids (parallel parsing orders them freely).
fn dump(db: &LibraryDatabase) -> Vec<String> {
    let mut rows = Vec::new();
    for sql in [
        "SELECT title, artist, md5, sha256, total_notes, initial_bpm, folder_path, kaleid_json,
                has_document FROM charts",
        "SELECT cf.path, cf.parse_status, cf.md5, cf.sha256, ca.normal_notes, ca.long_notes,
                ca.density, ca.main_bpm, ca.distribution_json, ca.lane_notes_json
         FROM chart_files cf JOIN chart_file_links l ON l.chart_file_id = cf.id
         JOIN chart_analysis ca ON ca.chart_id = l.chart_id",
    ] {
        let mut stmt = db.conn().prepare(sql).unwrap();
        let n = stmt.column_count();
        let mut part: Vec<String> = stmt
            .query_map([], |row| {
                Ok((0..n)
                    .map(|i| format!("{:?}", row.get_ref(i).unwrap()))
                    .collect::<Vec<_>>()
                    .join("|"))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        part.sort();
        rows.extend(part);
    }
    rows
}

#[test]
fn bulk_scan_matches_a_normal_scan_and_restores_every_index() {
    let root = library(1_200);
    let roots = [entry(root.path())];

    let mut normal = db();
    let before = indexes(&normal);
    let normal_report = scan_song_roots(&mut normal, &roots, &config(false), 1, false).unwrap();
    assert!(!normal_report.summary.bulk_index_used);

    let mut bulk = db();
    let bulk_report = scan_song_roots(&mut bulk, &roots, &config(true), 1, false).unwrap();
    assert!(bulk_report.summary.bulk_index_used, "1,200 new files into an empty library");
    assert_eq!(bulk_report.summary.imported, 1_200);
    assert_eq!(bulk_report.summary.failed, 0);

    assert_eq!(indexes(&bulk), before, "every index is back after the scan");
    assert_eq!(dump(&bulk), dump(&normal));
    assert!(!dump(&bulk).is_empty());

    // The rebuilt indexes answer lookups: the plan must not be a full scan of charts.
    let plan: String = bulk
        .conn()
        .query_row("EXPLAIN QUERY PLAN SELECT id FROM charts WHERE title = 'Song 5'", [], |row| {
            row.get::<_, String>(3)
        })
        .unwrap();
    assert!(plan.contains("idx_charts_title"), "{plan}");

    // Unchanged files and a small follow-up scan leave indexes alone.
    let again = scan_song_roots(&mut bulk, &roots, &config(true), 2, false).unwrap();
    assert_eq!(again.summary.skipped, 1_200);
    assert!(!again.summary.bulk_index_used);
}

#[test]
fn small_scans_and_mostly_unchanged_libraries_keep_their_indexes() {
    let root = library(40);
    let roots = [entry(root.path())];
    let mut library_db = db();
    let report = scan_song_roots(&mut library_db, &roots, &config(true), 1, false).unwrap();
    assert!(!report.summary.bulk_index_used, "40 files are below the threshold");
    assert_eq!(report.summary.imported, 40);
}

#[test]
fn a_scan_restores_indexes_an_earlier_interrupted_scan_dropped() {
    let root = library(8);
    let roots = [entry(root.path())];
    let mut library_db = db();
    scan_song_roots(&mut library_db, &roots, &config(true), 1, false).unwrap();
    let complete = indexes(&library_db);
    library_db
        .conn()
        .execute_batch("DROP INDEX idx_charts_title; DROP INDEX idx_charts_md5;")
        .unwrap();
    assert_ne!(indexes(&library_db), complete);
    // Nothing to import, and the bulk path is off: the scan still repairs the schema.
    scan_song_roots(&mut library_db, &roots, &config(false), 2, false).unwrap();
    assert_eq!(indexes(&library_db), complete);
}

#[test]
fn skipping_the_playing_check_changes_nothing_that_is_stored() {
    let root = library(120);
    let roots = [entry(root.path())];
    let scan = |skip| {
        let mut library_db = db();
        let report =
            scan_song_roots(&mut library_db, &roots, &scan_config(false, skip), 1, false).unwrap();
        assert_eq!(report.summary.imported, 120);
        assert_eq!(report.summary.failed, 0);
        (dump(&library_db), report.summary.warnings)
    };
    let (checked, checked_warnings) = scan(false);
    let (skipped, skipped_warnings) = scan(true);
    assert_eq!(skipped, checked);
    assert!(!skipped.is_empty());
    // Only the number of reported warnings can differ: the Playing* ones are not collected.
    assert!(skipped_warnings <= checked_warnings);
}
