use std::path::Path;

use rusqlite::{Connection, params};

use super::convert::{
    bmz_lane, convert_analysis, difficulty_name, key_mode_from_beatoraja, parse_distribution,
    parse_lane_notes, parse_speed_changes,
};
use super::path::{ResolvedPath, SongRoot, is_archive_path, resolve_song_path};
use super::*;
use crate::config::app_config::{PathEntry, ScanConfig};
use crate::storage::library_db::{ChartDistributionSecond, LibraryDatabase};
use crate::storage::migration::migrate_library_db;
use crate::storage::scan::scan_song_roots;
use bmz_core::lane::{KeyMode, Lane};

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

#[derive(Clone)]
struct Song {
    path: String,
    md5: String,
    sha256: String,
    date: i64,
    mode: i64,
}

impl Song {
    fn new(path: &str, seed: u8, date: i64) -> Self {
        Self {
            path: path.to_string(),
            md5: format!("{seed:02x}").repeat(16),
            sha256: format!("{seed:02x}").repeat(32),
            date,
            mode: 7,
        }
    }
}

fn insert_song(conn: &Connection, song: &Song) {
    conn.execute(
        "INSERT INTO song (md5, sha256, title, subtitle, genre, artist, subartist, tag, path,
            folder, stagefile, banner, backbmp, preview, parent, level, difficulty, maxbpm, minbpm,
            length, mode, judge, feature, content, date, favorite, adddate, notes, charthash)
         VALUES (?1, ?2, 'T', 'S', 'G', 'A', 'SA', '', ?3, '0', 'stage.png', 'banner.png',
            'back.png', 'pre.ogg', '0', 12, 3, 180, 90, 61000, ?4, 2, 10, 2, ?5, 0, 1700000000, 1234, '')",
        params![song.md5, song.sha256, song.path, song.mode, song.date],
    )
    .unwrap();
}

fn songdata(dir: &Path, songs: &[Song]) {
    let conn = Connection::open(dir.join(SONGDATA_DB)).unwrap();
    conn.execute_batch(SONG_TABLE).unwrap();
    for song in songs {
        insert_song(&conn, song);
    }
}

fn songinfo(dir: &Path, rows: &[(&str, &str, &str, &str)]) {
    let conn = Connection::open(dir.join(SONGINFO_DB)).unwrap();
    conn.execute_batch(INFORMATION_TABLE).unwrap();
    for (sha256, distribution, speedchange, lanenotes) in rows {
        conn.execute(
            "INSERT INTO information VALUES (?1, 20, 3, 4, 1, 160.0, 3.5, 8.0, 5.25, 150.0, ?2, ?3, ?4)",
            params![sha256, distribution, speedchange, lanenotes],
        )
        .unwrap();
    }
}

fn touch(path: &Path) -> i64 {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "#TITLE x\n").unwrap();
    mtime(path)
}

fn mtime(path: &Path) -> i64 {
    crate::storage::common::chart_mtime_seconds(std::fs::metadata(path).unwrap().modified().ok())
}

fn slash(path: &Path) -> String {
    normalize_library_path(&path.to_string_lossy())
}

fn roots(path: &Path) -> Vec<SongRoot> {
    SongRoot::from_entries(&[PathEntry {
        path: slash(path),
        enabled: true,
        recursive: true,
        disable_ir: false,
    }])
}

fn request(dir: &Path, roots: Vec<SongRoot>) -> ImportRequest {
    ImportRequest {
        beatoraja_dir: dir.to_path_buf(),
        roots,
        mappings: Vec::new(),
        scanned_at: 1_800_000_000,
    }
}

fn temp() -> tempfile::TempDir {
    tempfile::Builder::new().prefix("bmz-beatoraja-import-").tempdir().unwrap()
}

fn root(path: &str) -> SongRoot {
    SongRoot { path: path.to_string(), recursive: true }
}

// ---- パスの変換 -------------------------------------------------------------------------

#[test]
fn relative_paths_are_resolved_under_the_beatoraja_folder_with_slashes() {
    let roots = [root("D:/beatoraja/songs")];
    for raw in [r"songs\pack\a.bms", "songs/pack/a.bms", r".\songs\pack\a.bms"] {
        assert_eq!(
            resolve_song_path("D:/beatoraja", raw, &roots),
            ResolvedPath::Local { path: "D:/beatoraja/songs/pack/a.bms".into(), root_index: 0 },
            "{raw}"
        );
    }
}

#[test]
fn windows_absolute_paths_and_extended_prefixes_are_normalized() {
    let roots = [root("E:/bms")];
    for raw in [r"E:\bms\pack\a.bms", "E:/bms/pack/a.bms", r"\\?\E:\bms\pack\a.bms"] {
        assert_eq!(
            resolve_song_path("D:/beatoraja", raw, &roots),
            ResolvedPath::Local { path: "E:/bms/pack/a.bms".into(), root_index: 0 },
            "{raw}"
        );
    }
}

#[test]
fn unix_absolute_paths_are_kept() {
    assert_eq!(
        resolve_song_path("/home/a/beatoraja", "/mnt/bms/pack/a.bms", &[root("/mnt/bms")]),
        ResolvedPath::Local { path: "/mnt/bms/pack/a.bms".into(), root_index: 0 }
    );
}

#[test]
fn paths_outside_every_bmz_root_are_reported() {
    let roots = [root("D:/beatoraja/songs")];
    for raw in [r"other\a.bms", r"C:\elsewhere\a.bms", r"songs\..\other\a.bms", "../x/a.bms"] {
        assert_eq!(
            resolve_song_path("D:/beatoraja", raw, &roots),
            ResolvedPath::OutsideRoots,
            "{raw}"
        );
    }
    // 名前が root の前半と同じだけのフォルダは root の下ではない。
    assert_eq!(
        resolve_song_path("D:/b", "songs2/a.bms", &[root("D:/b/songs")]),
        ResolvedPath::OutsideRoots
    );
}

#[test]
fn dot_dot_inside_a_root_is_resolved_lexically() {
    assert_eq!(
        resolve_song_path("D:/b", r"songs\x\..\y\a.bms", &[root("D:/b/songs")]),
        ResolvedPath::Local { path: "D:/b/songs/y/a.bms".into(), root_index: 0 }
    );
}

#[test]
fn the_longest_matching_root_wins_and_non_recursive_roots_only_match_direct_children() {
    let roots = [root("/b/songs"), root("/b/songs/pack")];
    assert_eq!(
        resolve_song_path("/b", "songs/pack/a.bms", &roots),
        ResolvedPath::Local { path: "/b/songs/pack/a.bms".into(), root_index: 1 }
    );
    let flat = [SongRoot { path: "/b/songs".into(), recursive: false }];
    assert!(matches!(resolve_song_path("/b", "songs/a.bms", &flat), ResolvedPath::Local { .. }));
    assert_eq!(resolve_song_path("/b", "songs/pack/a.bms", &flat), ResolvedPath::OutsideRoots);
}

#[test]
fn archive_paths_are_recognized_in_both_beatoraja_forms() {
    for raw in [
        "songs/pack.zip!/dir/a.bms",
        r"songs\pack.ZIP!\dir\a.bms",
        "songs/pack.rar!-top/dir/a.bms",
        r"D:\bms\pack.7z!/a.bme",
    ] {
        assert!(is_archive_path(raw), "{raw}");
        assert_eq!(resolve_song_path("D:/b", raw, &[root("D:/b")]), ResolvedPath::Archive);
    }
    // `!` を含むだけの普通のフォルダ名は書庫ではない。
    for raw in ["songs/Hello! World/a.bms", "songs/a!b.bms", "songs/pack.zip/a.bms"] {
        assert!(!is_archive_path(raw), "{raw}");
    }
}

#[test]
fn disabled_roots_are_ignored() {
    let entries = [
        PathEntry { path: r"D:\on\".into(), enabled: true, recursive: true, disable_ir: false },
        PathEntry { path: "D:/off".into(), enabled: false, recursive: true, disable_ir: false },
    ];
    assert_eq!(SongRoot::from_entries(&entries), vec![root("D:/on")]);
}

// ---- 変換 -------------------------------------------------------------------------------

#[test]
fn beatoraja_modes_and_difficulties_map_to_bmz_names() {
    assert_eq!(key_mode_from_beatoraja(5), Some(KeyMode::K5));
    assert_eq!(key_mode_from_beatoraja(7), Some(KeyMode::K7));
    assert_eq!(key_mode_from_beatoraja(9), Some(KeyMode::K9));
    assert_eq!(key_mode_from_beatoraja(10), Some(KeyMode::K10));
    assert_eq!(key_mode_from_beatoraja(14), Some(KeyMode::K14));
    assert_eq!(key_mode_from_beatoraja(25), None);
    assert_eq!(key_mode_from_beatoraja(50), None);
    assert_eq!(difficulty_name(1), "BEGINNER");
    assert_eq!(difficulty_name(5), "INSANE");
    assert_eq!(difficulty_name(0), "");
}

#[test]
fn beatoraja_lane_order_maps_to_bmz_lanes() {
    // 7K: キー 0..6 の次がスクラッチ。
    assert_eq!(bmz_lane(KeyMode::K7, 0), Some(Lane::Key1));
    assert_eq!(bmz_lane(KeyMode::K7, 6), Some(Lane::Key7));
    assert_eq!(bmz_lane(KeyMode::K7, 7), Some(Lane::Scratch));
    assert_eq!(bmz_lane(KeyMode::K7, 8), None);
    // 14K: 2P のキーは Key8..Key14、2P スクラッチは Scratch2。
    assert_eq!(bmz_lane(KeyMode::K14, 8), Some(Lane::Key8));
    assert_eq!(bmz_lane(KeyMode::K14, 14), Some(Lane::Key14));
    assert_eq!(bmz_lane(KeyMode::K14, 15), Some(Lane::Scratch2));
    // 10K: 2P の 5 キーは Key8..Key12。
    assert_eq!(bmz_lane(KeyMode::K10, 5), Some(Lane::Scratch));
    assert_eq!(bmz_lane(KeyMode::K10, 6), Some(Lane::Key8));
    assert_eq!(bmz_lane(KeyMode::K10, 10), Some(Lane::Key12));
    assert_eq!(bmz_lane(KeyMode::K10, 11), Some(Lane::Scratch2));
    // 5K / 9K。
    assert_eq!(bmz_lane(KeyMode::K5, 5), Some(Lane::Scratch));
    assert_eq!(bmz_lane(KeyMode::K9, 8), Some(Lane::Key9));
    assert_eq!(bmz_lane(KeyMode::K9, 9), None);
}

#[test]
fn distribution_reads_the_compact_and_the_legacy_forms() {
    // 1 秒目: scratch_taps = 1, key_taps = 36 + 2, mines = 3。
    let compact = parse_distribution("#00000100001203");
    assert_eq!(
        compact,
        vec![ChartDistributionSecond {
            scratch_long_heads: 0,
            scratch_long_bodies: 0,
            scratch_taps: 1,
            key_long_heads: 0,
            key_long_bodies: 0,
            key_taps: 38,
            mines: 3,
        }]
    );
    // 古い形は 5 値（添字 0, 2, 3, 5, 6）で、LN の body を持たない。
    let legacy = parse_distribution("01020304ZZ");
    assert_eq!(legacy.len(), 1);
    assert_eq!(legacy[0].scratch_long_heads, 1);
    assert_eq!(legacy[0].scratch_taps, 2);
    assert_eq!(legacy[0].key_long_heads, 3);
    assert_eq!(legacy[0].key_taps, 4);
    assert_eq!(legacy[0].mines, 35 * 36 + 35);
    assert_eq!(legacy[0].scratch_long_bodies, 0);
    // 長さが合わない・文字が不正なものは空。
    assert!(parse_distribution("#000").is_empty());
    assert!(parse_distribution("#00000100000011020000!!").is_empty());
    assert!(parse_distribution("").is_empty());
}

#[test]
fn speed_changes_and_lane_notes_follow_beatoraja_text_forms() {
    let changes = parse_speed_changes("120.0,0.0,180.5,4500.0");
    assert_eq!(changes.len(), 2);
    assert_eq!((changes[1].speed, changes[1].time_ms), (180.5, 4500));
    assert!(parse_speed_changes("120.0,0.0,180.5").is_empty());
    assert!(parse_speed_changes("a,b").is_empty());

    let lanes =
        parse_lane_notes("1,2,3,4,5,6,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,7,8,9", KeyMode::K7).unwrap();
    assert_eq!(lanes.len(), KeyMode::K7.pattern_len());
    assert_eq!(lanes[Lane::Key1.index()].normal_notes, 1);
    assert_eq!(lanes[Lane::Key2.index()].long_notes, 5);
    assert_eq!(lanes[Lane::Scratch.index()].mines, 9);
    // 3 の倍数でない・数でないものは使えない。
    assert!(parse_lane_notes("1,2", KeyMode::K7).is_none());
    assert!(parse_lane_notes("a,b,c", KeyMode::K7).is_none());
    // モードより多いレーンは使えない。
    assert!(parse_lane_notes("0,0,0,".repeat(9).trim_end_matches(','), KeyMode::K7).is_none());
}

fn info(lanenotes: &str) -> InformationRow {
    InformationRow {
        sha256: String::new(),
        n: 20,
        ln: 3,
        s: 4,
        ls: 1,
        total: 160.0,
        density: 3.5,
        peakdensity: 8.0,
        enddensity: 5.25,
        mainbpm: 150.0,
        distribution: "#".into(),
        speedchange: "150.0,0.0".into(),
        lanenotes: lanenotes.into(),
    }
}

#[test]
fn analysis_counts_follow_the_lane_notes_when_usable_and_n_ln_otherwise() {
    // レーン別がそろっていれば BMZ と同じ数え方（スクラッチ込み）にする。
    let lanes = "3,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,4,1,0";
    let _ = lanes;
    let with_lanes = convert_analysis(
        &info("3,0,0,4,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0"),
        KeyMode::K7,
        100,
    );
    assert_eq!((with_lanes.normal_notes, with_lanes.long_notes), (7, 1));
    assert_eq!((with_lanes.scratch_notes, with_lanes.long_scratch_notes), (0, 0));
    assert_eq!(with_lanes.lane_notes.len(), KeyMode::K7.pattern_len());
    // 使えなければ n + s、ln + ls。
    let fallback = convert_analysis(&info("broken"), KeyMode::K7, 100);
    assert_eq!((fallback.normal_notes, fallback.long_notes), (24, 4));
    assert_eq!((fallback.scratch_notes, fallback.long_scratch_notes), (4, 1));
    assert!(fallback.lane_notes.is_empty());
    assert_eq!(fallback.total_gauge, 160.0);
    assert_eq!(fallback.main_bpm, 150.0);
}

// ---- 全体の流れ（テスト内で小さな DB を作る） --------------------------------------------

#[test]
fn plan_import_converts_files_under_the_bmz_roots_and_counts_every_skip_reason() {
    let temp = temp();
    // 取り込みは beatoraja のフォルダを実パスにするので、曲フォルダも実パスでそろえる（macOS）。
    let base = temp.path().canonicalize().unwrap();
    let beatoraja = base.join("beatoraja");
    let songs = base.join("songs");
    std::fs::create_dir_all(&beatoraja).unwrap();

    let ok_path = songs.join("pack").join("ok.bms");
    let ok_date = touch(&ok_path);
    let stale_path = songs.join("pack").join("stale.bms");
    let stale_date = touch(&stale_path);
    let mine_path = songs.join("pack").join("keyboard.bms");
    let mine_date = touch(&mine_path);
    let bad_path = songs.join("pack").join("badhash.bms");
    let bad_date = touch(&bad_path);
    let outside_path = temp.path().join("elsewhere").join("out.bms");
    let outside_date = touch(&outside_path);

    let rel = |path: &Path| path.strip_prefix(&base).unwrap().to_string_lossy().replace('/', r"\");
    let mut ok = Song::new(&format!(r"..\{}", rel(&ok_path)), 1, ok_date);
    // beatoraja のフォルダが ./beatoraja なので、相対パスは `..\songs\...` の形になる。
    ok.path = "../songs/pack/ok.bms".to_string();
    let mut songs_rows = vec![
        ok,
        Song::new("../songs/pack/stale.bms", 2, stale_date - 5),
        Song::new("../songs/pack/gone.bms", 3, 1),
        Song::new(&slash(&outside_path), 4, outside_date),
        Song::new("../songs/pack.zip!/inside.bms", 5, 1),
        Song { mode: 25, ..Song::new("../songs/pack/keyboard.bms", 6, mine_date) },
        Song { md5: "zz".into(), ..Song::new("../songs/pack/badhash.bms", 7, bad_date) },
    ];
    songs_rows.sort_by(|a, b| a.path.cmp(&b.path));
    songdata(&beatoraja, &songs_rows);
    let ok_sha = Song::new("", 1, 0).sha256;
    songinfo(
        &beatoraja,
        &[(
            ok_sha.as_str(),
            "#0000010000000000000000",
            "120.0,0.0,150.0,2000.0",
            "3,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0",
        )],
    );

    let plan = plan_import(&request(&beatoraja, roots(&songs))).unwrap();

    assert_eq!(plan.report.source_rows, 7);
    assert_eq!(plan.report.importable, 1);
    assert_eq!(plan.report.skipped_total(), 6);
    let skipped = |reason| plan.report.skipped.get(&reason).copied().unwrap_or(0);
    assert_eq!(skipped(SkipReason::ModifiedMismatch), 1);
    assert_eq!(skipped(SkipReason::MissingFile), 1);
    assert_eq!(skipped(SkipReason::OutsideSongRoots), 1);
    assert_eq!(skipped(SkipReason::Archive), 1);
    assert_eq!(skipped(SkipReason::UnsupportedMode), 1);
    assert_eq!(skipped(SkipReason::InvalidHash), 1);
    assert_eq!(plan.report.analysis.with_analysis, 1);
    assert!(plan.report.analysis.available);
    let text = plan.report.to_string();
    assert!(text.contains("importable:         1"), "{text}");
    assert!(text.contains("modified time differs"), "{text}");

    let converted = &plan.charts[0];
    assert_eq!(converted.file.path, slash(&ok_path));
    assert_eq!(converted.file.root_index, 0);
    assert_eq!(converted.file.modified_at, ok_date);
    assert_eq!(converted.file.file_size, std::fs::metadata(&ok_path).unwrap().len());
    assert_eq!(converted.file.first_seen_at, 1_700_000_000);
    assert_eq!(converted.file.scanned_at, 1_800_000_000);
    assert_eq!(converted.chart.folder_path, slash(&songs.join("pack")));
    assert_eq!(converted.chart.title, "T");
    assert_eq!(converted.chart.play_level, "12");
    assert_eq!(converted.chart.difficulty_name, "HYPER");
    assert_eq!(converted.chart.mode, "7K");
    assert_eq!(converted.chart.total_notes, 1234);
    assert_eq!((converted.chart.min_bpm, converted.chart.max_bpm), (90.0, 180.0));
    // 初期 BPM は songinfo.db の速度変化の先頭から取る。
    assert_eq!(converted.chart.initial_bpm, 120.0);
    assert_eq!(converted.chart.length_ms, 61_000);
    assert!(converted.chart.has_bga && converted.chart.has_mines);
    // feature = 10 は LN（8）と地雷（2）。
    assert!(converted.chart.has_long_notes && converted.chart.has_defined_ln);
    assert!(!converted.chart.has_document && !converted.chart.has_bms_random);
    assert_eq!(converted.chart.judge_rank, Some(2));
    assert_eq!(converted.chart.gauge_total, 160.0);
    assert_eq!(converted.chart.kaleid_json, "{}");
    let analysis = converted.analysis.as_ref().unwrap();
    assert_eq!(analysis.speed_changes.len(), 2);
    assert_eq!(analysis.normal_notes, 3);
    let _ = (stale_path, mine_path, bad_path);
}

#[test]
fn charts_without_an_information_row_still_import_without_analysis() {
    let temp = temp();
    let songs = temp.path().join("songs");
    let chart = songs.join("a.bms");
    let date = touch(&chart);
    let beatoraja = temp.path().join("beatoraja");
    std::fs::create_dir_all(&beatoraja).unwrap();
    songdata(&beatoraja, &[Song::new(&slash(&chart), 9, date)]);
    songinfo(&beatoraja, &[]);
    let plan = plan_import(&request(&beatoraja, roots(&songs))).unwrap();
    assert_eq!(plan.report.importable, 1);
    assert!(plan.charts[0].analysis.is_none());
    assert_eq!(plan.report.analysis.without_analysis, 1);
    // 速度変化が無いので初期 BPM は最大 BPM で代用する。
    assert_eq!(plan.charts[0].chart.initial_bpm, 180.0);
}

#[test]
fn songinfo_db_is_optional() {
    let temp = temp();
    let songs = temp.path().join("songs");
    let chart = songs.join("a.bms");
    let date = touch(&chart);
    let beatoraja = temp.path().join("beatoraja");
    std::fs::create_dir_all(&beatoraja).unwrap();
    songdata(&beatoraja, &[Song::new(&slash(&chart), 9, date)]);
    let plan = plan_import(&request(&beatoraja, roots(&songs))).unwrap();
    assert_eq!(plan.report.importable, 1);
    assert!(!plan.report.analysis.available);
    assert!(plan.report.to_string().contains("songinfo.db:        not used"));
}

#[test]
fn old_songdata_without_preview_and_length_is_refused_with_the_missing_columns() {
    let temp = temp();
    let conn = Connection::open(temp.path().join(SONGDATA_DB)).unwrap();
    // beatoraja 0.5〜0.7 の song 表（preview / length / charthash が無い）。
    conn.execute_batch(
        "CREATE TABLE song (md5 TEXT, sha256 TEXT, title TEXT, subtitle TEXT, genre TEXT,
            artist TEXT, subartist TEXT, tag TEXT, path TEXT, folder TEXT, stagefile TEXT,
            banner TEXT, backbmp TEXT, parent TEXT, level INTEGER, difficulty INTEGER,
            maxbpm INTEGER, minbpm INTEGER, mode INTEGER, judge INTEGER, feature INTEGER,
            content INTEGER, date INTEGER, favorite INTEGER, adddate INTEGER, notes INTEGER)",
    )
    .unwrap();
    drop(conn);
    let error = plan_import(&request(temp.path(), vec![root("/songs")])).unwrap_err().to_string();
    assert!(error.contains("preview"), "{error}");
    assert!(error.contains("length"), "{error}");
    assert!(error.contains("古い形"), "{error}");
}

#[test]
fn an_old_information_table_disables_the_analysis_but_not_the_import() {
    let temp = temp();
    let songs = temp.path().join("songs");
    let chart = songs.join("a.bms");
    let date = touch(&chart);
    let beatoraja = temp.path().join("beatoraja");
    std::fs::create_dir_all(&beatoraja).unwrap();
    songdata(&beatoraja, &[Song::new(&slash(&chart), 9, date)]);
    let conn = Connection::open(beatoraja.join(SONGINFO_DB)).unwrap();
    conn.execute_batch(
        "CREATE TABLE information (sha256 TEXT PRIMARY KEY, n INTEGER, ln INTEGER, s INTEGER,
            ls INTEGER, total REAL, density REAL, mainbpm REAL, distribution TEXT, speedchange TEXT)",
    )
    .unwrap();
    drop(conn);
    let plan = plan_import(&request(&beatoraja, roots(&songs))).unwrap();
    assert_eq!(plan.report.importable, 1);
    assert!(!plan.report.analysis.available);
    let reason = plan.report.analysis.unavailable_reason.unwrap();
    assert!(reason.contains("lanenotes"), "{reason}");
}

#[test]
fn a_missing_songdata_db_or_a_foreign_file_is_an_error() {
    let temp = temp();
    assert!(plan_import(&request(temp.path(), vec![root("/songs")])).is_err());
    let conn = Connection::open(temp.path().join(SONGDATA_DB)).unwrap();
    conn.execute_batch("CREATE TABLE other (x INTEGER)").unwrap();
    drop(conn);
    let error = plan_import(&request(temp.path(), vec![root("/songs")])).unwrap_err().to_string();
    assert!(error.contains("song 表がありません"), "{error}");
}

#[test]
fn reading_leaves_the_beatoraja_databases_untouched() {
    let temp = temp();
    let songs = temp.path().join("songs");
    let chart = songs.join("a.bms");
    let date = touch(&chart);
    let beatoraja = temp.path().join("beatoraja");
    std::fs::create_dir_all(&beatoraja).unwrap();
    songdata(&beatoraja, &[Song::new(&slash(&chart), 9, date)]);
    songinfo(&beatoraja, &[]);
    let files = [SONGDATA_DB, SONGINFO_DB];
    let before: Vec<Vec<u8>> =
        files.iter().map(|name| std::fs::read(beatoraja.join(name)).unwrap()).collect();
    let before_names: String = std::fs::read_dir(&beatoraja).unwrap().count().to_string();
    plan_import(&request(&beatoraja, roots(&songs))).unwrap();
    let after: Vec<Vec<u8>> =
        files.iter().map(|name| std::fs::read(beatoraja.join(name)).unwrap()).collect();
    assert_eq!(before, after);
    // WAL / journal などの副産物も作らない。
    let after_names: String = std::fs::read_dir(&beatoraja).unwrap().count().to_string();
    assert_eq!(before_names, after_names);
}

#[test]
fn resolve_beatoraja_dir_accepts_the_database_file_too() {
    let temp = temp();
    songdata(temp.path(), &[]);
    assert_eq!(resolve_beatoraja_dir(temp.path()), temp.path());
    assert_eq!(resolve_beatoraja_dir(&temp.path().join(SONGDATA_DB)), temp.path());
}

#[test]
fn skip_reason_labels_cover_every_reason() {
    for reason in SkipReason::ALL {
        assert!(!reason.label().is_empty());
    }
}

// ---- BMZ のスキャン結果との比べ ----------------------------------------------------------

/// 同梱のサンプル譜面（`data/songs/sample-playable`）を BMZ でスキャンした行と、
/// beatoraja の形で書いた行を変換した値を列ごとに比べる。
///
/// **beatoraja 側の値は、beatoraja のソース（`SongData.java` / `SongInformation.java`）と
/// 譜面の中身から手で求めたもの**で、beatoraja を実際に動かして得た値ではない。
/// 実際の `songdata.db` との比べは、運営者の PC で `songs import-beatoraja --dry-run --compare`
/// を使って行う。
#[test]
fn sample_chart_columns_compared_with_a_bmz_scan() {
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/songs/sample-playable");
    let temp = temp();
    let songs = temp.path().join("songs");
    std::fs::create_dir_all(&songs).unwrap();
    std::fs::copy(sample.join("sample-playable.bms"), songs.join("sample-playable.bms")).unwrap();
    std::fs::copy(sample.join("key.wav"), songs.join("key.wav")).unwrap();
    let chart_path = songs.join("sample-playable.bms");

    // BMZ の普通のスキャン。
    let library_db = temp.path().join("library.db");
    migrate_library_db(&library_db).unwrap();
    {
        let mut db = LibraryDatabase::open(&library_db).unwrap();
        let entries =
            [PathEntry { path: slash(&songs), enabled: true, recursive: true, disable_ir: false }];
        let config = ScanConfig {
            follow_symlinks: false,
            use_everything: false,
            auto_rescan_on_startup: false,
            rescan_missing_files: true,
            bulk_index_rebuild: true,
            skip_playing_check: true,
            refresh_provisional_in_background: true,
            threads: 0,
        };
        scan_song_roots(&mut db, &entries, &config, 1_800_000_000, false).unwrap();
    }

    // beatoraja の形（手計算）。ノーツ 28（キー 24 + スクラッチ 4）、最後のノーツは 7875ms。
    let identity = bmz_chart::hash::compute_chart_identity(&std::fs::read(&chart_path).unwrap());
    let md5 = crate::storage::common::hash_to_hex(&identity.file_md5);
    let sha256 = crate::storage::common::hash_to_hex(&identity.file_sha256);
    let beatoraja = temp.path().join("beatoraja");
    std::fs::create_dir_all(&beatoraja).unwrap();
    {
        let conn = Connection::open(beatoraja.join(SONGDATA_DB)).unwrap();
        conn.execute_batch(SONG_TABLE).unwrap();
        conn.execute(
            "INSERT INTO song (md5, sha256, title, subtitle, genre, artist, subartist, tag, path,
                folder, stagefile, banner, backbmp, preview, parent, level, difficulty, maxbpm,
                minbpm, length, mode, judge, feature, content, date, favorite, adddate, notes, charthash)
             VALUES (?1, ?2, 'BMZ Sample Playable', '', 'BMZ', 'bmz-player', '', '', ?3, '0', '', '',
                '', '', '0', 1, 1, 120, 120, 7875, 7, 2, 0, 0, ?4, 0, 1700000000, 28, '')",
            params![md5, sha256, slash(&chart_path), mtime(&chart_path)],
        )
        .unwrap();
    }
    songinfo(
        &beatoraja,
        &[(
            sha256.as_str(),
            // 秒ごと（スクラッチ tap, キー tap）: (0,4)(0,4)(1,3)(1,3)(0,2)(0,2)(1,3)(1,3)(0,0)
            sample_distribution().as_str(),
            "120.0,0.0,120.0,7875.0",
            "3,0,0,4,0,0,3,0,0,4,0,0,3,0,0,4,0,0,3,0,0,4,0,0",
        )],
    );
    {
        let conn = Connection::open(beatoraja.join(SONGINFO_DB)).unwrap();
        conn.execute(
            "UPDATE information SET n = 24, ln = 0, s = 4, ls = 0, total = 160.0,
                density = 28.0 / 9.0, peakdensity = 4.0, enddensity = 3.2, mainbpm = 120.0
             WHERE sha256 = ?1",
            [&sha256],
        )
        .unwrap();
    }

    let plan = plan_import(&request(&beatoraja, roots(&songs))).unwrap();
    assert_eq!(plan.report.importable, 1, "{}", plan.report);
    let conn = Connection::open_with_flags(&library_db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap();
    let comparison = compare_with_library(&conn, &plan.charts).unwrap();
    assert_eq!(comparison.found_in_library, 1);
    println!("{comparison}");

    let differing: Vec<String> = comparison
        .columns
        .iter()
        .filter(|column| column.mismatched() > 0)
        .map(|column| format!("{}.{}", column.table, column.column))
        .collect();
    // 比べた列が多いこと（取りこぼしで「全部一致」にならない）。
    assert!(comparison.columns.len() >= 55, "{}", comparison.columns.len());
    assert_eq!(differing, EXPECTED_DIFFERENCES, "{comparison}");
}

/// サンプル譜面で beatoraja の値（手計算）と BMZ のスキャン結果が合わない列。
///
/// - `chart_files.first_seen_at`：beatoraja は更新バッチの時刻、BMZ は初めて見た時刻（意図した差）。
/// - `charts.kaleid_json`：変換は既定値 `{}`、BMZ のスキャンは中身のある JSON を作る。
/// - `charts.length_ms` / `chart_analysis.{density, distribution_json, speed_changes_json}`：
///   時間を使う値。BMZ のスキャン結果は beatoraja の手計算値より後ろへずれている
///   （サンプルで `length_ms` は 7875 → 9750、distribution は 2 秒後ろ）。BMZ は取り込み時に
///   先頭ノーツの余白（`bmz-chart/src/start_margin.rs`）を足すためと思われるが、原因は S1 では
///   確かめていない。置き換えの前は beatoraja の値がそのまま出る（#34 の決定 2）。
const EXPECTED_DIFFERENCES: &[&str] = &[
    "chart_analysis.density",
    "chart_analysis.distribution_json",
    "chart_analysis.speed_changes_json",
    "chart_files.first_seen_at",
    "charts.kaleid_json",
    "charts.length_ms",
];

/// 手計算した 1 秒ごとの (スクラッチ tap, キー tap) から、beatoraja の `distribution` を作る。
fn sample_distribution() -> String {
    let seconds = [(0, 4), (0, 4), (1, 3), (1, 3), (0, 2), (0, 2), (1, 3), (1, 3), (0, 0)];
    let digit = |value: u32| char::from_digit(value, 36).unwrap();
    let mut out = String::from("#");
    for (scratch, key) in seconds {
        // scratch_long_heads, scratch_long_bodies, scratch_taps, key_long_heads, key_long_bodies, key_taps, mines
        for value in [0, 0, scratch, 0, 0, key, 0] {
            out.push('0');
            out.push(digit(value));
        }
    }
    out
}

// ---- 実機の確認で足したこと（Arena oraja の列・OS をまたぐ置き換え・時刻のずれ） ----------

#[test]
fn unknown_extra_columns_such_as_parsercompatibility_are_ignored() {
    let temp = temp();
    let songs = temp.path().join("songs");
    let chart = songs.join("a.bms");
    let date = touch(&chart);
    let beatoraja = temp.path().join("beatoraja");
    std::fs::create_dir_all(&beatoraja).unwrap();
    songdata(&beatoraja, &[Song::new(&slash(&chart), 9, date)]);
    let conn = Connection::open(beatoraja.join(SONGDATA_DB)).unwrap();
    conn.execute_batch("ALTER TABLE song ADD COLUMN parsercompatibility INTEGER DEFAULT 0")
        .unwrap();
    drop(conn);
    let plan = plan_import(&request(&beatoraja, roots(&songs))).unwrap();
    assert_eq!(plan.report.importable, 1);
}

#[test]
fn path_mappings_rewrite_a_mac_volume_into_a_windows_drive() {
    let mapping = PathMapping::parse("/Volumes/BMS/songs=E:\\bms").unwrap();
    assert_eq!((mapping.from.as_str(), mapping.to.as_str()), ("/Volumes/BMS/songs", "E:/bms"));
    let roots = [root("E:/bms")];
    let (resolved, mapped) = path::resolve_song_path_with(
        "/Users/me/beatoraja",
        "/Volumes/BMS/songs/pack/a.bms",
        &roots,
        std::slice::from_ref(&mapping),
    );
    assert!(mapped);
    assert_eq!(resolved, ResolvedPath::Local { path: "E:/bms/pack/a.bms".into(), root_index: 0 });
    // 名前が前半だけ同じフォルダは置き換えない。
    let (resolved, mapped) = path::resolve_song_path_with(
        "/Users/me/beatoraja",
        "/Volumes/BMS/songs2/a.bms",
        &roots,
        &[mapping],
    );
    assert!(!mapped);
    assert_eq!(resolved, ResolvedPath::OutsideRoots);
    assert!(PathMapping::parse("no-equals").is_err());
    assert!(PathMapping::parse("=E:/x").is_err());
}

#[test]
fn mapped_paths_are_counted_and_stat_in_the_bmz_location() {
    let temp = temp();
    let songs = temp.path().join("songs");
    let chart = songs.join("pack").join("a.bms");
    let date = touch(&chart);
    let beatoraja = temp.path().join("beatoraja");
    std::fs::create_dir_all(&beatoraja).unwrap();
    songdata(&beatoraja, &[Song::new("/Volumes/BMS/songs/pack/a.bms", 9, date)]);
    let mut request = request(&beatoraja, roots(&songs));
    let plan = plan_import(&request).unwrap();
    assert_eq!(plan.report.importable, 0);
    assert_eq!(plan.report.skipped[&SkipReason::OutsideSongRoots], 1);
    request.mappings =
        vec![PathMapping::parse(&format!("/Volumes/BMS/songs={}", slash(&songs))).unwrap()];
    let plan = plan_import(&request).unwrap();
    assert_eq!((plan.report.mapped_rows, plan.report.inside_roots), (1, 1));
    assert_eq!(plan.report.importable, 1);
    assert_eq!(plan.charts[0].file.path, slash(&chart));
}

#[test]
fn a_disconnected_drive_is_reported_as_nothing_found_under_the_roots() {
    let temp = temp();
    let beatoraja = temp.path().join("beatoraja");
    std::fs::create_dir_all(&beatoraja).unwrap();
    let songs = temp.path().join("not-mounted");
    let rows: Vec<Song> =
        (1..=3).map(|n| Song::new(&format!("{}/{n}.bms", slash(&songs)), n, 1)).collect();
    songdata(&beatoraja, &rows);
    let plan = plan_import(&request(&beatoraja, roots(&songs))).unwrap();
    assert_eq!(plan.report.inside_roots, 3);
    assert!(plan.report.nothing_found_under_roots());
    assert!(plan.report.to_string().contains("drive is connected"), "{}", plan.report);
}

#[test]
fn modified_times_within_two_seconds_match_and_whole_hour_offsets_are_reported() {
    let temp = temp();
    let songs = temp.path().join("songs");
    let beatoraja = temp.path().join("beatoraja");
    std::fs::create_dir_all(&beatoraja).unwrap();
    let mut rows = Vec::new();
    for (index, delta) in [0, 2, -2, 3, 9 * 3600, 9 * 3600 + 1, -3600, 1000].into_iter().enumerate()
    {
        let chart = songs.join(format!("{index}.bms"));
        let date = touch(&chart) + delta;
        rows.push(Song::new(&slash(&chart), index as u8 + 1, date));
    }
    songdata(&beatoraja, &rows);
    let plan = plan_import(&request(&beatoraja, roots(&songs))).unwrap();
    // 差 0, +2, -2 は同じとみなす。modified_at は beatoraja の date でなく stat した値。
    assert_eq!(plan.report.importable, 3);
    for chart in &plan.charts {
        assert_eq!(chart.file.modified_at, mtime(Path::new(&chart.file.path)));
    }
    assert_eq!(plan.report.skipped[&SkipReason::ModifiedMismatch], 5);
    // date が 9 時間「先」なら stat との差は -9 時間。±2 秒までの端数は許す。
    assert_eq!(plan.report.time_offsets_hours.get(&-9), Some(&2));
    assert_eq!(plan.report.time_offsets_hours.get(&1), Some(&1));
    assert_eq!(plan.report.time_offsets_hours.len(), 2);
    assert!(plan.report.to_string().contains("-9 hour"), "{}", plan.report);
}

#[test]
fn streaming_visits_each_importable_row_without_collecting() {
    let temp = temp();
    let songs = temp.path().join("songs");
    let beatoraja = temp.path().join("beatoraja");
    std::fs::create_dir_all(&beatoraja).unwrap();
    let rows: Vec<Song> = (1..=5)
        .map(|n| {
            let chart = songs.join(format!("{n}.bms"));
            Song::new(&slash(&chart), n, touch(&chart))
        })
        .collect();
    songdata(&beatoraja, &rows);
    let mut seen = 0;
    let report = plan_import_with(&request(&beatoraja, roots(&songs)), |_| {
        seen += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!((seen, report.importable), (5, 5));
}

#[test]
fn beatoraja_dash_archive_form_and_bmz_virtual_paths_are_archives_but_plain_bang_is_not() {
    assert!(is_archive_path("/Volumes/X/pack.zip!-top/a.bms"));
    assert!(is_archive_path("E:/bms/pack.7z!/dir/a.bms"));
    assert!(!is_archive_path("/Volumes/X/Hello! World/a.bms"));
    assert!(!is_archive_path("/Volumes/X/pack.zip!x/a.bms"));
}

#[test]
fn bundled_sample_root_does_not_count_as_a_registered_song_folder() {
    let mut config = crate::config::app_config::AppConfig::default();
    assert!(!SongRoot::any_user_registered(&config), "no roots registered");
    config.songs.roots = vec![PathEntry {
        path: "D:/off".into(),
        enabled: false,
        recursive: true,
        disable_ir: false,
    }];
    assert!(!SongRoot::any_user_registered(&config), "all disabled");
    config.songs.roots.push(PathEntry {
        path: "D:/on".into(),
        enabled: true,
        recursive: true,
        disable_ir: false,
    });
    assert!(SongRoot::any_user_registered(&config));
}

#[test]
fn cli_stops_before_reading_when_no_song_folder_is_registered() {
    let dir = temp();
    let paths = crate::paths::AppPaths::from_dirs(
        dir.path().join("res"),
        dir.path().join("data"),
        dir.path().join("cache"),
        dir.path().join("logs"),
    );
    for dry_run in [true, false] {
        let error = run_command(&paths, "missing-beatoraja", dry_run, &[], false).unwrap_err();
        assert!(error.to_string().contains("no enabled song roots"), "{error}");
    }
    assert!(!paths.library_db.exists(), "nothing is written");
}
