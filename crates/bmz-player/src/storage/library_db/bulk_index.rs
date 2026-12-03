//! Search indexes that a bulk import drops and rebuilds afterwards.
//!
//! Inserting tens of thousands of charts spends most of its write time updating the
//! search indexes (random `title` / hash inserts). When a scan imports most of the
//! library, it is cheaper to drop them first and build them once at the end.
//!
//! Only indexes the scan itself never reads are managed here. The ones the scan needs
//! stay: the unique `chart_files.path`, `chart_files.root_id` / `sha256`,
//! `chart_import_warnings.chart_file_id` and `charts.folder_path` (used by the folder
//! document flags). The list below is the single source of truth for both dropping and
//! recreating, and a test checks that it matches the migrated schema.
//!
//! A scan that stops half way leaves the indexes dropped. Every scan starts with
//! [`LibraryDatabase::ensure_search_indexes`], so the next scan restores them even when
//! it does not use the bulk path itself. The database is not repaired on open on
//! purpose: a second connection must not build indexes under a running scan.

use super::*;
use std::time::{Duration, Instant};

/// Fewer new files than this never pay for dropping and rebuilding.
const MIN_BULK_FILES: usize = 1_000;
/// A library with at most this many chart files counts as "nearly empty".
const NEARLY_EMPTY_FILES: u64 = 1_000;

/// `(name, table, definition)`. The definition must equal the migrated schema.
const SEARCH_INDEXES: &[(&str, &str)] = &[
    ("idx_charts_title", "ON charts(title)"),
    ("idx_charts_artist", "ON charts(artist)"),
    ("idx_charts_md5", "ON charts(md5)"),
    ("idx_charts_sha256", "ON charts(sha256)"),
    ("idx_charts_mode_level", "ON charts(mode, play_level)"),
    ("idx_charts_select_folder", "ON charts(rtrim(replace(folder_path, char(92), '/'), '/'))"),
    ("idx_chart_analysis_main_bpm", "ON chart_analysis(main_bpm)"),
    (
        "idx_chart_analysis_summary",
        "ON chart_analysis(\n\
         density, peak_density, end_density, normal_notes, long_notes,\n\
         scratch_notes, long_scratch_notes, main_bpm)",
    ),
    ("idx_chart_files_first_seen_at", "ON chart_files(first_seen_at DESC)"),
];

fn create_sql(name: &str, definition: &str) -> String {
    format!("CREATE INDEX IF NOT EXISTS {name} {definition}")
}

/// Whether a scan that will import `to_import` files should use the bulk path.
/// `existing` is the number of chart files the library already holds.
pub(in crate::storage) fn should_use_bulk_index(existing: u64, to_import: usize) -> bool {
    if to_import < MIN_BULK_FILES {
        return false;
    }
    existing <= NEARLY_EMPTY_FILES || (to_import as u64).saturating_mul(2) >= existing
}

impl LibraryDatabase {
    /// Creates the search indexes that are missing. Returns how many it had to create.
    pub(in crate::storage) fn ensure_search_indexes(&self) -> Result<usize> {
        let mut created = 0;
        for (name, definition) in SEARCH_INDEXES {
            let exists: bool = self.conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = ?1)",
                [name],
                |row| row.get(0),
            )?;
            if !exists {
                self.conn.execute_batch(&create_sql(name, definition))?;
                created += 1;
            }
        }
        Ok(created)
    }

    fn drop_search_indexes(&self) -> Result<()> {
        for (name, _) in SEARCH_INDEXES {
            self.conn.execute_batch(&format!("DROP INDEX IF EXISTS {name}"))?;
        }
        Ok(())
    }

    fn chart_file_count(&self) -> Result<u64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM chart_files", [], |row| row.get(0))?)
    }
}

/// Tracks the bulk-import state of one scan.
pub(in crate::storage) struct BulkIndexScan {
    enabled: bool,
    dropped: bool,
    used: bool,
    rebuild: Duration,
}

impl BulkIndexScan {
    /// Starts a scan. Always restores indexes an earlier interrupted scan left dropped.
    pub(in crate::storage) fn begin(db: &LibraryDatabase, enabled: bool) -> Result<Self> {
        let restored = db.ensure_search_indexes()?;
        if restored > 0 {
            tracing::warn!(restored, "restored search indexes left over from an interrupted scan");
        }
        Ok(Self { enabled, dropped: false, used: false, rebuild: Duration::ZERO })
    }

    /// Called once the number of files a root will import is known. Drops the
    /// indexes the first time the scan turns out to be a bulk import.
    pub(in crate::storage) fn consider(
        &mut self,
        db: &LibraryDatabase,
        to_import: usize,
    ) -> Result<()> {
        if !self.enabled || self.dropped || to_import < MIN_BULK_FILES {
            return Ok(());
        }
        if should_use_bulk_index(db.chart_file_count()?, to_import) {
            // Mark first: a half-done drop must still be rebuilt.
            self.dropped = true;
            self.used = true;
            db.drop_search_indexes()?;
            tracing::info!(to_import, "dropped search indexes for a bulk import");
        }
        Ok(())
    }

    /// Rebuilds the indexes if they were dropped. Safe to call more than once.
    pub(in crate::storage) fn finish(&mut self, db: &LibraryDatabase) -> Result<()> {
        if !self.dropped {
            return Ok(());
        }
        let started = Instant::now();
        let created = db.ensure_search_indexes()?;
        self.dropped = false;
        self.rebuild += started.elapsed();
        tracing::info!(created, rebuild_ms = self.rebuild.as_millis(), "rebuilt search indexes");
        Ok(())
    }

    /// Whether this scan dropped the indexes at some point.
    pub(in crate::storage) fn used(&self) -> bool {
        self.used
    }

    pub(in crate::storage) fn rebuild_ms(&self) -> u128 {
        self.rebuild.as_millis()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::migration::{LIBRARY_MIGRATIONS, run_migrations};
    use std::collections::BTreeMap;

    fn migrated_db() -> LibraryDatabase {
        let mut conn = Connection::open_in_memory().unwrap();
        configure_connection(&conn).unwrap();
        run_migrations(&mut conn, LIBRARY_MIGRATIONS).unwrap();
        LibraryDatabase { conn }
    }

    fn normalize(sql: &str) -> String {
        sql.split_whitespace().collect::<Vec<_>>().join(" ").replace("( ", "(")
    }

    fn index_sql(db: &LibraryDatabase) -> BTreeMap<String, String> {
        let mut stmt = db
            .conn
            .prepare("SELECT name, sql FROM sqlite_master WHERE type = 'index' AND sql IS NOT NULL")
            .unwrap();
        stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    #[test]
    fn rule_requires_enough_files_and_an_empty_or_mostly_new_library() {
        assert!(!should_use_bulk_index(0, 999));
        assert!(should_use_bulk_index(0, 1_000));
        // Nearly empty: any bulk size.
        assert!(should_use_bulk_index(1_000, 1_000));
        // Half or more of the library is new.
        assert!(should_use_bulk_index(10_000, 5_000));
        assert!(!should_use_bulk_index(10_000, 4_999));
        assert!(!should_use_bulk_index(100_000, 1_000));
    }

    #[test]
    fn managed_definitions_match_the_migrated_schema() {
        let db = migrated_db();
        let schema = index_sql(&db);
        for (name, definition) in SEARCH_INDEXES {
            let stored = schema.get(*name).unwrap_or_else(|| panic!("{name} is not migrated"));
            assert_eq!(
                normalize(stored),
                normalize(&format!("CREATE INDEX {name} {definition}")),
                "{name}"
            );
        }
        // Dropping and recreating gives back the identical schema.
        db.drop_search_indexes().unwrap();
        let dropped = index_sql(&db);
        assert!(SEARCH_INDEXES.iter().all(|(name, _)| !dropped.contains_key(*name)));
        assert_eq!(db.ensure_search_indexes().unwrap(), SEARCH_INDEXES.len());
        assert_eq!(
            index_sql(&db).iter().map(|(k, v)| (k.clone(), normalize(v))).collect::<Vec<_>>(),
            schema.iter().map(|(k, v)| (k.clone(), normalize(v))).collect::<Vec<_>>()
        );
        assert_eq!(db.ensure_search_indexes().unwrap(), 0);
    }

    #[test]
    fn scan_needed_indexes_are_never_managed() {
        for needed in [
            "idx_charts_folder_path",
            "idx_chart_files_root_id",
            "idx_chart_files_sha256",
            "idx_chart_import_warnings_chart_file_id",
        ] {
            assert!(SEARCH_INDEXES.iter().all(|(name, _)| *name != needed), "{needed}");
        }
        let db = migrated_db();
        db.drop_search_indexes().unwrap();
        let schema = index_sql(&db);
        for needed in [
            "idx_charts_folder_path",
            "idx_chart_files_root_id",
            "idx_chart_files_sha256",
            "idx_chart_import_warnings_chart_file_id",
        ] {
            assert!(schema.contains_key(needed), "{needed} was dropped");
        }
    }

    #[test]
    fn an_interrupted_bulk_scan_is_repaired_by_the_next_scan() {
        let db = migrated_db();
        let mut scan = BulkIndexScan::begin(&db, true).unwrap();
        scan.consider(&db, 5_000).unwrap();
        assert!(scan.dropped);
        assert!(!index_sql(&db).contains_key("idx_charts_title"));
        // The scan dies here: neither `finish` nor Drop runs. The next scan, even one
        // that does not use the bulk path, restores everything.
        let _ = scan;
        let next = BulkIndexScan::begin(&db, false).unwrap();
        assert!(!next.dropped);
        let schema = index_sql(&db);
        assert!(SEARCH_INDEXES.iter().all(|(name, _)| schema.contains_key(*name)));
    }

    #[test]
    fn finish_rebuilds_once_and_disabled_scans_keep_indexes() {
        let db = migrated_db();
        let mut off = BulkIndexScan::begin(&db, false).unwrap();
        off.consider(&db, 50_000).unwrap();
        assert!(!off.dropped);

        let mut on = BulkIndexScan::begin(&db, true).unwrap();
        on.consider(&db, 999).unwrap();
        assert!(!on.dropped, "too few files");
        on.consider(&db, 5_000).unwrap();
        assert!(on.dropped);
        on.finish(&db).unwrap();
        on.finish(&db).unwrap();
        let schema = index_sql(&db);
        assert!(SEARCH_INDEXES.iter().all(|(name, _)| schema.contains_key(*name)));
    }
}
