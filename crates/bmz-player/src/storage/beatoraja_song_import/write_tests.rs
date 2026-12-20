//! S2：仮登録の書き込み（Issue #42）のテスト。

use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};

use super::*;
use crate::config::app_config::{PathEntry, ScanConfig};
use crate::storage::common::{chart_mtime_seconds, hash_to_hex};
use crate::storage::library_db::{
    CHART_IMPORT_VERSION, LibraryDatabase, PROVISIONAL_IMPORT_VERSION, REIMPORT_REQUIRED_VERSION,
};
use crate::storage::migration::migrate_library_db;
use crate::storage::scan::scan_song_roots;

const SONG_TABLE: &str = "CREATE TABLE song (
    md5 TEXT NOT NULL, sha256 TEXT NOT NULL, title TEXT, subtitle TEXT, genre TEXT, artist TEXT,
    subartist TEXT, tag TEXT, path TEXT PRIMARY KEY, folder TEXT, stagefile TEXT, banner TEXT,
    backbmp TEXT, preview TEXT, parent TEXT, level INTEGER, difficulty INTEGER, maxbpm INTEGER,
    minbpm INTEGER, length INTEGER, mode INTEGER, judge INTEGER, feature INTEGER, content INTEGER,
    date INTEGER, favorite INTEGER, adddate INTEGER, notes INTEGER, charthash TEXT)";

const INFORMATION_TABLE: &str = "CREATE TABLE information (
    sha256 TEXT PRIMARY KEY, n INTEGER, ln INTEGER, s INTEGER, ls INTEGER, total REAL,
    density REAL, peakdensity REAL, enddensity REAL, mainbpm REAL, distribution TEXT,
    speedchange TEXT, lanenotes TEXT)";

/// beatoraja が付けるタイトル。BMZ の解析ならサンプル譜面の本当のタイトルになる。
const BEATORAJA_TITLE: &str = "beatoraja title";

struct Fixture {
    _temp: tempfile::TempDir,
    songs: PathBuf,
    beatoraja: PathBuf,
    library_db: PathBuf,
}

fn sample_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/songs/sample-playable")
}

fn slash(path: &Path) -> String {
    normalize_library_path(&path.to_string_lossy())
}

fn scan_config() -> ScanConfig {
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

fn entries(songs: &Path) -> Vec<PathEntry> {
    vec![PathEntry { path: slash(songs), enabled: true, recursive: true, disable_ir: false }]
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::Builder::new().prefix("bmz-song-import-write-").tempdir().unwrap();
        let songs = temp.path().join("songs");
        let beatoraja = temp.path().join("beatoraja");
        std::fs::create_dir_all(&songs).unwrap();
        std::fs::create_dir_all(&beatoraja).unwrap();
        std::fs::copy(sample_dir().join("key.wav"), songs.join("key.wav")).unwrap();
        let library_db = temp.path().join("library.db");
        migrate_library_db(&library_db).unwrap();
        Self { _temp: temp, songs, beatoraja, library_db }
    }

    /// サンプル譜面を `songs/<name>` に置く。別名で置いても中身（ハッシュ）は同じ。
    fn chart(&self, name: &str) -> PathBuf {
        let path = self.songs.join(name);
        std::fs::copy(sample_dir().join("sample-playable.bms"), &path).unwrap();
        path
    }

    fn db(&self) -> LibraryDatabase {
        LibraryDatabase::open(&self.library_db).unwrap()
    }

    fn scan(&self, force: bool) -> crate::storage::scan::ScanReport {
        let mut db = self.db();
        scan_song_roots(&mut db, &entries(&self.songs), &scan_config(), 1_800_000_100, force)
            .unwrap()
    }

    /// 譜面ファイルの行だけを持つ `songdata.db`（と、あれば `songinfo.db`）を作り直す。
    fn songdata(&self, charts: &[&Path], with_info: bool) {
        for name in [SONGDATA_DB, SONGINFO_DB] {
            let _ = std::fs::remove_file(self.beatoraja.join(name));
        }
        let conn = Connection::open(self.beatoraja.join(SONGDATA_DB)).unwrap();
        conn.execute_batch(SONG_TABLE).unwrap();
        let mut sha = String::new();
        for chart in charts {
            let identity = bmz_chart::hash::compute_chart_identity(&std::fs::read(chart).unwrap());
            let md5 = hash_to_hex(&identity.file_md5);
            sha = hash_to_hex(&identity.file_sha256);
            let date = chart_mtime_seconds(std::fs::metadata(chart).unwrap().modified().ok());
            conn.execute(
                "INSERT INTO song (md5, sha256, title, subtitle, genre, artist, subartist, tag,
                    path, folder, stagefile, banner, backbmp, preview, parent, level, difficulty,
                    maxbpm, minbpm, length, mode, judge, feature, content, date, favorite,
                    adddate, notes, charthash)
                 VALUES (?1, ?2, ?5, '', 'G', 'A', '', '', ?3, '0', '', '', '', '', '0', 7, 3,
                    120, 120, 7875, 7, 2, 0, 0, ?4, 0, 1700000000, 99, '')",
                params![md5, sha, slash(chart), date, BEATORAJA_TITLE],
            )
            .unwrap();
        }
        if with_info && !sha.is_empty() {
            let info = Connection::open(self.beatoraja.join(SONGINFO_DB)).unwrap();
            info.execute_batch(INFORMATION_TABLE).unwrap();
            info.execute(
                "INSERT INTO information VALUES (?1, 24, 0, 4, 0, 160.0, 3.5, 8.0, 5.25, 120.0,
                    '', '120.0,0.0', '')",
                [&sha],
            )
            .unwrap();
        }
    }

    fn request(&self) -> ImportRequest {
        ImportRequest {
            beatoraja_dir: self.beatoraja.clone(),
            roots: SongRoot::from_entries(&entries(&self.songs)),
            mappings: Vec::new(),
            scanned_at: 1_800_000_000,
        }
    }

    fn import(&self) -> WriteReport {
        write_import(&mut self.db(), &self.request()).unwrap()
    }

    fn conn(&self) -> Connection {
        Connection::open(&self.library_db).unwrap()
    }

    /// `(path の末尾, import_version, title)` の一覧（path 順）。
    fn rows(&self) -> Vec<(String, i64, String)> {
        let conn = self.conn();
        let mut stmt = conn
            .prepare(
                "SELECT f.path, c.import_version, c.title FROM chart_files f
                 JOIN chart_file_links l ON l.chart_file_id = f.id
                 JOIN charts c ON c.id = l.chart_id ORDER BY f.path",
            )
            .unwrap();
        stmt.query_map([], |row| {
            let path: String = row.get(0)?;
            Ok((path.rsplit('/').next().unwrap().to_string(), row.get(1)?, row.get(2)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }
}

#[test]
fn import_writes_provisional_rows_with_the_stat_mtime_and_analysis() {
    let fixture = Fixture::new();
    let chart = fixture.chart("a.bms");
    fixture.songdata(&[&chart], true);
    let report = fixture.import();
    assert_eq!((report.written, report.already_registered), (1, 0), "{report}");

    let conn = fixture.conn();
    let (size, modified_at, status, version, title): (i64, i64, String, i64, String) = conn
        .query_row(
            "SELECT f.file_size, f.modified_at, f.parse_status, c.import_version, c.title
             FROM chart_files f JOIN chart_file_links l ON l.chart_file_id = f.id
             JOIN charts c ON c.id = l.chart_id",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .unwrap();
    let metadata = std::fs::metadata(&chart).unwrap();
    assert_eq!(size as u64, metadata.len());
    assert_eq!(modified_at, chart_mtime_seconds(metadata.modified().ok()));
    assert_eq!((status.as_str(), version, title.as_str()), ("Parsed", -1, BEATORAJA_TITLE));
    assert_eq!(version, PROVISIONAL_IMPORT_VERSION);
    let (analysis_rows, warnings): (i64, i64) = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM chart_analysis), (SELECT COUNT(*) FROM chart_import_warnings)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((analysis_rows, warnings), (1, 0), "no warnings are written for imported rows");
}

#[test]
fn provisional_rows_carry_the_document_flag_instead_of_null() {
    // Issue #141: a NULL flag made the next startup read every imported folder.
    let fixture = Fixture::new();
    let a = fixture.chart("a.bms");
    fixture.songdata(&[&a], true);
    fixture.import();
    let flags: Vec<Option<bool>> = fixture
        .conn()
        .prepare("SELECT has_document FROM charts")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(flags, vec![Some(false)]);
}

#[test]
fn import_without_songinfo_writes_no_analysis_row() {
    let fixture = Fixture::new();
    let chart = fixture.chart("a.bms");
    fixture.songdata(&[&chart], false);
    assert_eq!(fixture.import().written, 1);
    let count: i64 =
        fixture.conn().query_row("SELECT COUNT(*) FROM chart_analysis", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 0);
}

#[test]
fn import_does_not_overwrite_an_existing_registration_of_the_same_path() {
    let fixture = Fixture::new();
    let chart = fixture.chart("a.bms");
    fixture.scan(false);
    let before = fixture.rows();
    assert_eq!(before[0].1, CHART_IMPORT_VERSION);
    fixture.songdata(&[&chart], true);
    let report = fixture.import();
    assert_eq!((report.written, report.already_registered), (0, 1), "{report}");
    assert_eq!(fixture.rows(), before, "the BMZ row must stay as it was");
    // もう一度取り込んでも仮の行は増えない。
    let again = fixture.import();
    assert_eq!((again.written, again.already_registered), (0, 1));
}

#[test]
fn importing_twice_registers_each_path_once() {
    let fixture = Fixture::new();
    let chart = fixture.chart("a.bms");
    fixture.songdata(&[&chart], true);
    assert_eq!(fixture.import().written, 1);
    let second = fixture.import();
    assert_eq!((second.written, second.already_registered), (0, 1));
    assert_eq!(fixture.rows().len(), 1);
}

/// 仮の行が 1 件ある状態にする。`a.bms` は本登録、`b.bms` は仮の行。
fn current_a_provisional_b(fixture: &Fixture) -> PathBuf {
    let a = fixture.chart("a.bms");
    fixture.scan(false);
    let b = fixture.chart("b.bms");
    fixture.songdata(&[&a, &b], true);
    let report = fixture.import();
    assert_eq!((report.written, report.already_registered), (1, 1), "{report}");
    let rows = fixture.rows();
    assert_eq!(rows[0].1, CHART_IMPORT_VERSION);
    assert_eq!((rows[1].0.as_str(), rows[1].1), ("b.bms", -1));
    b
}

fn assert_all_current(fixture: &Fixture) {
    let rows = fixture.rows();
    assert!(rows.iter().all(|row| row.1 == CHART_IMPORT_VERSION), "{rows:?}");
    assert!(rows.iter().all(|row| row.2 != BEATORAJA_TITLE), "{rows:?}");
    let analysis_versions: Vec<i64> = {
        let conn = fixture.conn();
        let mut stmt = conn.prepare("SELECT analysis_version FROM chart_analysis").unwrap();
        stmt.query_map([], |row| row.get(0)).unwrap().map(Result::unwrap).collect()
    };
    assert!(analysis_versions.iter().all(|v| *v == CHART_IMPORT_VERSION), "{analysis_versions:?}");
}

#[test]
fn scan_skips_provisional_rows_whose_file_is_unchanged() {
    let fixture = Fixture::new();
    current_a_provisional_b(&fixture);

    // 普通のスキャンは仮の行を読み直さない（Issue #66）。
    let scan = fixture.scan(false);
    assert_eq!((scan.summary.imported, scan.summary.skipped), (0, 2), "{:?}", scan.summary);
    let rows = fixture.rows();
    assert_eq!((rows[1].0.as_str(), rows[1].1, rows[1].2.as_str()), ("b.bms", -1, BEATORAJA_TITLE));
    // 強制スキャンは今までどおり読み直す。
    let forced = fixture.scan(true);
    assert_eq!(forced.summary.imported, 2, "{:?}", forced.summary);
    assert_all_current(&fixture);
}

#[test]
fn archive_pruning_in_the_same_root_keeps_provisional_rows() {
    use std::io::Write;
    use zip::unstable::write::FileOptionsExt;
    use zip::write::SimpleFileOptions;

    let fixture = Fixture::new();
    current_a_provisional_b(&fixture);
    // 書庫（読めるもの・パスワード付きで譜面を含むもの）が同じ root にあっても、
    // 書庫の片付けは書庫外の仮登録（-1）の行を消さず、読み直さない。
    let packs = fixture.songs.parent().unwrap().join("packs");
    std::fs::create_dir_all(&packs).unwrap();
    let plain = SimpleFileOptions::default();
    let protected = plain.with_deprecated_encryption(b"fixture").unwrap();
    for (archive, options) in [("readable.zip", plain), ("locked.zip", protected)] {
        let mut writer = zip::ZipWriter::new(std::fs::File::create(packs.join(archive)).unwrap());
        writer.start_file("inner.bms", options).unwrap();
        writer
            .write_all(&std::fs::read(sample_dir().join("sample-playable.bms")).unwrap())
            .unwrap();
        writer.finish().unwrap();
    }
    let mut roots = entries(&fixture.songs);
    roots.extend(entries(&packs));
    let scan =
        scan_song_roots(&mut fixture.db(), &roots, &scan_config(), 1_800_000_200, false).unwrap();
    let rows = fixture.rows();
    let version = |name: &str| rows.iter().find(|row| row.0 == name).map(|row| row.1);
    assert_eq!(version("a.bms"), Some(CHART_IMPORT_VERSION), "{:?}", scan.summary);
    assert_eq!(version("b.bms"), Some(PROVISIONAL_IMPORT_VERSION), "{:?}", scan.summary);
    assert!(version("inner.bms").is_some(), "{rows:?} {:?}", scan.summary);
}

#[test]
fn scan_reparses_a_provisional_row_whose_file_changed() {
    let fixture = Fixture::new();
    let b = current_a_provisional_b(&fixture);
    // 大きさが変わったファイルは、仮の行でも今までどおり解析する。
    let mut text = std::fs::read_to_string(&b).unwrap();
    text.push_str("\n*changed\n");
    std::fs::write(&b, text).unwrap();

    let scan = fixture.scan(false);
    assert_eq!((scan.summary.imported, scan.summary.skipped), (1, 1), "{:?}", scan.summary);
    assert_all_current(&fixture);
    let again = fixture.scan(false);
    assert_eq!((again.summary.imported, again.summary.skipped), (0, 2), "{:?}", again.summary);
}

#[test]
fn scan_still_reimports_rows_marked_by_an_encoding_change() {
    let fixture = Fixture::new();
    let a = fixture.chart("a.bms");
    fixture.scan(false);
    let identity = bmz_chart::hash::compute_chart_identity(&std::fs::read(&a).unwrap());
    fixture
        .db()
        .set_chart_encoding(&identity.file_sha256, Some(bmz_chart::import::BmsTextEncoding::Ms949))
        .unwrap();
    // 文字コードを変えた行は仮の行（-1）とは別の印で、スキャンが読み直す。
    assert_eq!(fixture.rows()[0].1, REIMPORT_REQUIRED_VERSION);
    let scan = fixture.scan(false);
    assert_eq!((scan.summary.imported, scan.summary.skipped), (1, 0), "{:?}", scan.summary);
    assert_eq!(fixture.rows()[0].1, CHART_IMPORT_VERSION);
}

#[test]
fn playing_a_provisional_chart_replaces_its_row() {
    let fixture = Fixture::new();
    current_a_provisional_b(&fixture);
    let chart_id = |name: &str| -> i64 {
        fixture
            .conn()
            .query_row(
                "SELECT c.id FROM charts c JOIN chart_file_links l ON l.chart_id = c.id
                 JOIN chart_files f ON f.id = l.chart_file_id WHERE f.path LIKE ?1",
                [format!("%/{name}")],
                |row| row.get(0),
            )
            .unwrap()
    };
    let mut db = fixture.db();
    // 本登録の譜面は置き換えの対象ではない。
    assert!(db.provisional_chart_file_for_chart(chart_id("a.bms")).unwrap().is_none());
    let file = db.provisional_chart_file_for_chart(chart_id("b.bms")).unwrap().unwrap();
    crate::storage::provisional_refresh::refresh_provisional_file(&mut db, &file).unwrap();

    assert_all_current(&fixture);
    assert!(db.provisional_chart_file_for_chart(chart_id("b.bms")).unwrap().is_none());
    assert_eq!(db.count_provisional_charts().unwrap(), 0);
}

#[test]
fn background_refresh_can_be_stopped_and_makes_progress() {
    use crate::storage::provisional_refresh::refresh_provisional_batch;
    use std::time::Duration;

    let fixture = Fixture::new();
    let a = fixture.chart("a.bms");
    let b = fixture.chart("b.bms");
    let c = fixture.chart("c.bms");
    let d = fixture.chart("d.bms");
    fixture.songdata(&[&a, &b, &c, &d], true);
    assert_eq!(fixture.import().written, 4);
    let mut db = fixture.db();
    assert_eq!(db.count_provisional_charts().unwrap(), 4);

    // 止める合図が出ている間は 1 件も置き換えない。
    let mut cursor = 0;
    let stopped =
        refresh_provisional_batch(&mut db, &mut cursor, 16, Duration::ZERO, &|| true).unwrap();
    assert!(stopped.stopped && !stopped.finished, "{stopped:?}");
    assert_eq!((stopped.refreshed, cursor), (0, 0));
    assert_eq!(db.count_provisional_charts().unwrap(), 4);

    // 合図が消えると、1 回に limit 件ずつ進む。
    let first =
        refresh_provisional_batch(&mut db, &mut cursor, 3, Duration::ZERO, &|| false).unwrap();
    assert_eq!((first.refreshed, first.failed, first.finished), (3, 0, false));
    assert_eq!(db.count_provisional_charts().unwrap(), 1);
    // 消えたファイルは失敗として数え、cursor は先へ進む（同じ行を繰り返さない）。
    std::fs::remove_file(&d).unwrap();
    let second =
        refresh_provisional_batch(&mut db, &mut cursor, 3, Duration::ZERO, &|| false).unwrap();
    assert_eq!((second.refreshed, second.failed), (0, 1));
    let last =
        refresh_provisional_batch(&mut db, &mut cursor, 3, Duration::ZERO, &|| false).unwrap();
    assert!(last.finished, "{last:?}");
}

#[test]
fn a_current_row_with_the_same_sha256_wins_over_a_provisional_row() {
    let fixture = Fixture::new();
    let a = fixture.chart("a.bms");
    fixture.scan(false);
    // 同じバイト列の b.bms（同じ sha256）だけを仮登録する。
    let b = fixture.chart("b.bms");
    fixture.songdata(&[&b], true);
    assert_eq!(fixture.import().written, 1);
    let rows = fixture.rows();
    assert_eq!(rows.len(), 2);

    let db = fixture.db();
    let identity = bmz_chart::hash::compute_chart_identity(&std::fs::read(&a).unwrap());
    let sources = db.preferred_chart_metadata(identity.file_sha256).unwrap();
    assert_eq!(sources.len(), 1, "only the best version is returned");
    assert_eq!(sources[0].import_version, CHART_IMPORT_VERSION);
    assert!(sources[0].is_current_import());
    assert_ne!(sources[0].chart.title, BEATORAJA_TITLE);
}

#[test]
fn a_provisional_row_is_preferred_only_when_nothing_better_exists() {
    let fixture = Fixture::new();
    let a = fixture.chart("a.bms");
    fixture.songdata(&[&a], true);
    fixture.import();
    let identity = bmz_chart::hash::compute_chart_identity(&std::fs::read(&a).unwrap());
    let sources = fixture.db().preferred_chart_metadata(identity.file_sha256).unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].import_version, PROVISIONAL_IMPORT_VERSION);
    assert!(!sources[0].is_current_import());
}

#[test]
fn negative_import_version_does_not_break_listing_tables_or_courses() {
    use bmz_core::course::{CourseConstraints, CourseDefinition, CourseEntry, CourseKind};

    let fixture = Fixture::new();
    let a = fixture.chart("a.bms");
    fixture.songdata(&[&a], true);
    let identity = bmz_chart::hash::compute_chart_identity(&std::fs::read(&a).unwrap());
    let (md5, sha) = (hash_to_hex(&identity.file_md5), hash_to_hex(&identity.file_sha256));

    // 取り込みの前に、この譜面を指す難易度表とコースを登録しておく。
    let mut db = fixture.db();
    db.upsert_difficulty_table(&crate::difficulty_table::FetchedDifficultyTable {
        source_url: "https://example.test/table".into(),
        head_url: "https://example.test/header.json".into(),
        name: "T".into(),
        symbol: "★".into(),
        level_order: Vec::new(),
        entries: vec![crate::difficulty_table::FetchedTableEntry {
            level: "1".into(),
            md5: md5.clone(),
            sha256: sha.clone(),
            title: "t".into(),
            ..Default::default()
        }],
        courses: Vec::new(),
        fetched_at: 1,
    })
    .unwrap();
    let course_id = db
        .upsert_course(
            "test",
            &CourseDefinition {
                key: "c".into(),
                title: "course".into(),
                kind: CourseKind::Course,
                entries: vec![CourseEntry {
                    title_hint: "x".into(),
                    md5: Some(md5.clone()),
                    sha256: Some(sha.clone()),
                    chart_id: None,
                }],
                constraints: CourseConstraints::default(),
                trophies: Vec::new(),
                release: true,
            },
            0,
            1,
        )
        .unwrap();
    drop(db);

    assert_eq!(fixture.import().written, 1);

    let db = fixture.db();
    // 一覧・フォルダ・sha256 の検索。
    let listed = db.list_charts(10, 0).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].title, BEATORAJA_TITLE);
    assert_eq!(db.list_charts_by_sha256(identity.file_sha256).unwrap().len(), 1);
    let folder = listed[0].folder_path.clone();
    assert_eq!(db.list_charts_in_folder(&folder).unwrap().len(), 1);
    assert!(db.chart_analysis_by_chart_id(listed[0].chart_id).unwrap().is_some());
    // 難易度表（md5 / sha256 の照合）。
    let in_table = db.list_charts_with_level_in_table("https://example.test/table").unwrap();
    assert_eq!(in_table.len(), 1);
    assert_eq!(in_table[0].1, "1");
    // コース：取り込みで chart_id が結びつく。
    let entries = db.list_course_entries(course_id).unwrap();
    assert_eq!(entries[0].entry.chart_id, Some(listed[0].chart_id));
    // 再生に使う解決（ファイルを読める行を選ぶ）。
    assert!(db.available_chart_id_by_sha256(identity.file_sha256).unwrap().is_some());
}

#[test]
fn rows_outside_the_roots_or_with_changed_files_are_not_written() {
    let fixture = Fixture::new();
    let a = fixture.chart("a.bms");
    fixture.songdata(&[&a], true);
    // 取り込んだあとではなく取り込む前にファイルを書き換える（時刻がずれる）。
    let future = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
    std::fs::File::options().write(true).open(&a).unwrap().set_modified(future).unwrap();
    let report = fixture.import();
    assert_eq!(report.written, 0);
    assert_eq!(report.import.skipped.get(&SkipReason::ModifiedMismatch), Some(&1));
    let count: i64 =
        fixture.conn().query_row("SELECT COUNT(*) FROM chart_files", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 0);
}

#[test]
fn many_rows_use_the_bulk_index_path_and_leave_the_indexes_in_place() {
    // MIN_BULK_FILES（1000）以上で、ほぼ空の DB のとき。
    let fixture = Fixture::new();
    let a = fixture.chart("seed.bms");
    fixture.songdata(&[&a], true);
    {
        let conn = Connection::open(fixture.beatoraja.join(SONGDATA_DB)).unwrap();
        let (md5, sha, date): (String, String, i64) = conn
            .query_row("SELECT md5, sha256, date FROM song", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        for index in 0..1_100 {
            let path = fixture.songs.join(format!("n{index}.bms"));
            std::fs::copy(&a, &path).unwrap();
            let date = chart_mtime_seconds(std::fs::metadata(&path).unwrap().modified().ok());
            conn.execute(
                "INSERT INTO song SELECT ?1, ?2, title, subtitle, genre, artist, subartist, tag,
                    ?3, folder, stagefile, banner, backbmp, preview, parent, level, difficulty,
                    maxbpm, minbpm, length, mode, judge, feature, content, ?4, favorite, adddate,
                    notes, charthash FROM song WHERE sha256 = ?2 LIMIT 1",
                params![md5, sha, slash(&path), date],
            )
            .unwrap();
        }
        let _ = date;
    }
    let report = fixture.import();
    assert_eq!(report.written, 1_101, "{report}");
    assert!(report.bulk_index_used);
    let conn = fixture.conn();
    for (name, _) in [("idx_charts_title", ()), ("idx_charts_sha256", ()), ("idx_charts_md5", ())] {
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = ?1)",
                [name],
                |r| r.get(0),
            )
            .unwrap();
        assert!(exists, "{name} must be rebuilt");
    }
}

#[test]
fn progress_counts_every_row_against_the_total() {
    let fixture = Fixture::new();
    let a = fixture.chart("a.bms");
    let b = fixture.chart("b.bms");
    fixture.songdata(&[&a, &b], false);
    let mut seen = Vec::new();
    let report =
        write_import_with_progress(&mut fixture.db(), &fixture.request(), |done, total| {
            seen.push((done, total));
            true
        })
        .unwrap();
    assert_eq!(report.written, 2);
    assert_eq!(seen, vec![(1, 2), (2, 2)]);
}

#[test]
fn dry_run_progress_can_be_cancelled_and_writes_nothing() {
    let fixture = Fixture::new();
    let a = fixture.chart("a.bms");
    let b = fixture.chart("b.bms");
    fixture.songdata(&[&a, &b], false);
    let error = plan_import_with_progress(&fixture.request(), |_| Ok(()), |done, _| done < 1)
        .expect_err("cancelled");
    assert!(error.downcast_ref::<ImportCancelled>().is_some(), "{error:#}");
    let count: i64 =
        fixture.conn().query_row("SELECT COUNT(*) FROM charts", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 0);
}

#[test]
fn cancelled_import_keeps_the_rows_read_so_far_and_rebuilds_the_indexes() {
    let fixture = Fixture::new();
    let a = fixture.chart("a.bms");
    let b = fixture.chart("b.bms");
    fixture.songdata(&[&a, &b], false);
    // 1 行目まで読んだところで止める。
    let error =
        write_import_with_progress(&mut fixture.db(), &fixture.request(), |done, _| done < 1)
            .expect_err("cancelled");
    assert!(error.downcast_ref::<ImportCancelled>().is_some(), "{error:#}");
    let rows = fixture.rows();
    assert_eq!(rows.len(), 1, "the row read before the stop is kept: {rows:?}");
    assert_eq!(rows[0].1, -1, "kept rows are provisional");
    // もう一度取り込むと、残りだけが書かれる。
    let report = fixture.import();
    assert_eq!(report.written, 1);
    assert_eq!(report.already_registered, 1);
}
