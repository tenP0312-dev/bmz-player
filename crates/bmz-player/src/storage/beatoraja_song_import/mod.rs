//! beatoraja の曲 DB（`songdata.db` と、あれば `songinfo.db`）を読み、
//! BMZ の `library.db` に入れる形へ変換する。**S1：読み取りと変換だけ。DB には書かない。**
//!
//! 設計は Issue #34、段階は #38。対象は beatoraja 0.8.x と LR2oraja Endless Dream の形。
//! 書庫の中の譜面は取り込まず、普通のスキャンに任せる。

mod compare;
mod convert;
mod path;
mod source;
#[cfg(test)]
mod tests;
mod write;
#[cfg(test)]
mod write_tests;

use std::collections::BTreeMap;
use std::fmt;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

pub use compare::{ColumnComparison, LibraryComparison, compare_with_library};
pub use convert::{ChartFileRow, ChartRow, ConvertedChart};
pub use path::{PathMapping, SongRoot};
pub use source::{InformationRow, SongRow};
pub use write::{WriteReport, write_import, write_import_with_progress};

use crate::paths::normalize_library_path;
use crate::storage::common::{UNKNOWN_CHART_MTIME, chart_mtime_seconds};

pub const SONGDATA_DB: &str = "songdata.db";
pub const SONGINFO_DB: &str = "songinfo.db";

/// 取り込めなかった行の理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SkipReason {
    /// 書庫（`pack.zip!/entry`）の中の譜面。普通のスキャンに任せる。
    Archive,
    /// BMZ の曲 root の下ではない。
    OutsideSongRoots,
    /// ファイルが無い（または普通のファイルではない）。
    MissingFile,
    /// `stat` できなかった（権限など）。
    Unreadable,
    /// ファイルの更新時刻（秒）が `song.date` と違う。普通のスキャンに任せる。
    ModifiedMismatch,
    /// BMZ が扱わない `mode`（keyboard 24K など）。
    UnsupportedMode,
    /// `md5` / `sha256` が 16 進の正しい長さではない。
    InvalidHash,
}

impl SkipReason {
    pub const ALL: [Self; 7] = [
        Self::Archive,
        Self::OutsideSongRoots,
        Self::MissingFile,
        Self::Unreadable,
        Self::ModifiedMismatch,
        Self::UnsupportedMode,
        Self::InvalidHash,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Archive => "archive entry (left to the normal scan)",
            Self::OutsideSongRoots => "outside the BMZ song roots",
            Self::MissingFile => "file not found",
            Self::Unreadable => "file could not be read",
            Self::ModifiedMismatch => "modified time differs from songdata.db",
            Self::UnsupportedMode => "unsupported key mode",
            Self::InvalidHash => "invalid md5/sha256",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnalysisReport {
    /// `songinfo.db` を使えたか。
    pub available: bool,
    /// 使えなかった理由（`songinfo.db` が無い・古い形）。
    pub unavailable_reason: Option<String>,
    /// 取り込める譜面のうち、`information` の行があったもの。
    pub with_analysis: u64,
    /// 取り込める譜面のうち、`information` の行が無かったもの。
    pub without_analysis: u64,
    /// `lanenotes` の形が合わず、ノーツ数をレーン別でなく `n` / `ln` から作ったもの。
    pub lane_notes_unusable: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub source_rows: u64,
    pub importable: u64,
    pub skipped: BTreeMap<SkipReason, u64>,
    pub analysis: AnalysisReport,
    /// パスの置き換え（`--map`）をした行の数。
    pub mapped_rows: u64,
    /// 置き換えのあと、BMZ の曲 root の下に入った行の数（書庫を除く）。
    pub inside_roots: u64,
    /// 更新時刻のずれが「ちょうど N 時間」（±2 秒）の行。キーは時間（符号つき）、値は行数。
    pub time_offsets_hours: BTreeMap<i64, u64>,
}

impl ImportReport {
    pub fn skipped_total(&self) -> u64 {
        self.skipped.values().sum()
    }

    /// 曲 root の下に入った行があるのに、1 つもファイルが見つからなかった（ドライブが未接続の疑い）。
    pub fn nothing_found_under_roots(&self) -> bool {
        self.inside_roots > 0
            && self.skipped.get(&SkipReason::MissingFile).copied().unwrap_or(0) == self.inside_roots
    }

    fn skip(&mut self, reason: SkipReason) {
        *self.skipped.entry(reason).or_default() += 1;
    }
}

impl fmt::Display for ImportReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "songdata.db rows:   {}", self.source_rows)?;
        if self.mapped_rows > 0 {
            writeln!(f, "path mapping:       {} row(s) rewritten", self.mapped_rows)?;
        }
        writeln!(f, "under BMZ roots:    {}", self.inside_roots)?;
        writeln!(f, "importable:         {}", self.importable)?;
        writeln!(f, "skipped:            {}", self.skipped_total())?;
        for reason in SkipReason::ALL {
            if let Some(count) = self.skipped.get(&reason) {
                writeln!(f, "  {:<7} {}", count, reason.label())?;
            }
        }
        if self.nothing_found_under_roots() {
            writeln!(
                f,
                "WARNING: none of the {} file(s) under the BMZ song roots were found. \
                 Check that the drive is connected, or that --map points at the right folder.",
                self.inside_roots
            )?;
        }
        for (hours, count) in &self.time_offsets_hours {
            writeln!(
                f,
                "NOTE: {count} row(s) have a modified time exactly {hours:+} hour(s) off \
                 (time zone or drive format?). They were skipped; nothing was changed."
            )?;
        }
        if self.analysis.available {
            writeln!(
                f,
                "songinfo.db:        {} with analysis, {} without",
                self.analysis.with_analysis, self.analysis.without_analysis
            )?;
            if self.analysis.lane_notes_unusable > 0 {
                writeln!(
                    f,
                    "  {} chart(s) had unusable lanenotes (note counts taken from n/ln/s/ls)",
                    self.analysis.lane_notes_unusable
                )?;
            }
        } else if let Some(reason) = &self.analysis.unavailable_reason {
            writeln!(f, "songinfo.db:        not used ({reason})")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct ImportRequest {
    /// beatoraja を動かしているフォルダ。`song.path` の相対パスの基準。
    pub beatoraja_dir: PathBuf,
    /// BMZ の曲 root。取り込めるのはこの下のファイルだけ。
    pub roots: Vec<SongRoot>,
    /// beatoraja のパスの前半を BMZ 側の場所へ置き換える指定（OS をまたぐ場合もここ）。
    pub mappings: Vec<PathMapping>,
    /// `chart_files.scanned_at` に入れる時刻（秒）。
    pub scanned_at: i64,
}

#[derive(Debug, Clone, Default)]
pub struct ImportPlan {
    pub charts: Vec<ConvertedChart>,
    pub report: ImportReport,
}

/// 外付けドライブの形式（FAT32 は 2 秒単位）の差として同じとみなす秒数。
pub const MTIME_TOLERANCE_SECS: i64 = 2;

/// `<フォルダ>/songdata.db` を返す。ファイル（`songdata.db`）を直接渡されたら、その親をフォルダとする。
pub fn resolve_beatoraja_dir(input: &Path) -> PathBuf {
    if input.is_file() {
        input.parent().map(Path::to_path_buf).unwrap_or_default()
    } else {
        input.to_path_buf()
    }
}

fn valid_hex(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// `songdata.db`（と `songinfo.db`）を読み、取り込める行を変換して返す。DB には書かない。
/// 全件をメモリに持つので、大きな DB では [`plan_import_with`] を使う。
pub fn plan_import(request: &ImportRequest) -> Result<ImportPlan> {
    let mut charts = Vec::new();
    let report = plan_import_with(request, |chart| {
        charts.push(chart);
        Ok(())
    })?;
    Ok(ImportPlan { charts, report })
}

/// `songdata.db` の行数（取り込む件数の上限）。
pub fn source_row_count(request: &ImportRequest) -> Result<u64> {
    let songdata_path = request.beatoraja_dir.join(SONGDATA_DB);
    anyhow::ensure!(
        songdata_path.is_file(),
        "{} がありません（beatoraja のフォルダを指定してください）",
        songdata_path.display()
    );
    source::SongData::open(&songdata_path)?.row_count()
}

/// 利用者が途中で止めたとき、読み取り・書き込みが返すエラー（`downcast_ref` で見分ける）。
#[derive(Debug)]
pub struct ImportCancelled;

impl fmt::Display for ImportCancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("import cancelled")
    }
}

impl std::error::Error for ImportCancelled {}

/// 1 行ずつ読んで変換し、取り込める行を `visit` に渡す（全件をメモリに持たない）。
pub fn plan_import_with(
    request: &ImportRequest,
    visit: impl FnMut(ConvertedChart) -> Result<()>,
) -> Result<ImportReport> {
    plan_import_with_progress(request, visit, |_, _| true)
}

/// [`plan_import_with`] に進み具合を足したもの。`progress(読んだ行数, 全行数)` を 1 行ごとに呼び、
/// `false` を返すと [`ImportCancelled`] で止める。
pub fn plan_import_with_progress(
    request: &ImportRequest,
    mut visit: impl FnMut(ConvertedChart) -> Result<()>,
    mut progress: impl FnMut(u64, u64) -> bool,
) -> Result<ImportReport> {
    let songdata_path = request.beatoraja_dir.join(SONGDATA_DB);
    anyhow::ensure!(
        songdata_path.is_file(),
        "{} がありません（beatoraja のフォルダを指定してください）",
        songdata_path.display()
    );
    let songdata = source::SongData::open(&songdata_path)?;
    let songinfo_path = request.beatoraja_dir.join(SONGINFO_DB);
    let songinfo = if songinfo_path.is_file() {
        source::SongInformation::open(&songinfo_path)
    } else {
        source::SongInformation::missing(format!("{} がありません", songinfo_path.display()))
    };

    // 相対パスの基準。実在すれば正規の場所に直す（シンボリックリンクなどで曲 root と食い違わないように）。
    let base =
        request.beatoraja_dir.canonicalize().unwrap_or_else(|_| request.beatoraja_dir.clone());
    let base = normalize_library_path(&base.to_string_lossy());

    let mut report = ImportReport::default();
    report.analysis.available = songinfo.is_available();
    report.analysis.unavailable_reason = songinfo.unavailable_reason.clone();
    report.source_rows = songdata.row_count()?;
    let total = report.source_rows;
    let mut done = 0_u64;
    songdata.for_each_song(|row| {
        match convert_row(request, &base, &songinfo, &row, &mut report)? {
            Ok((converted, lane_notes_unusable)) => {
                if converted.analysis.is_some() {
                    report.analysis.with_analysis += 1;
                } else {
                    report.analysis.without_analysis += 1;
                }
                if lane_notes_unusable {
                    report.analysis.lane_notes_unusable += 1;
                }
                report.importable += 1;
                visit(converted)?;
            }
            Err(reason) => report.skip(reason),
        }
        done += 1;
        if !progress(done, total) {
            return Err(ImportCancelled.into());
        }
        Ok(())
    })?;
    Ok(report)
}

#[allow(clippy::type_complexity)]
fn convert_row(
    request: &ImportRequest,
    base: &str,
    songinfo: &source::SongInformation,
    row: &SongRow,
    report: &mut ImportReport,
) -> Result<std::result::Result<(ConvertedChart, bool), SkipReason>> {
    let (resolved, mapped) =
        path::resolve_song_path_with(base, &row.path, &request.roots, &request.mappings);
    if mapped {
        report.mapped_rows += 1;
    }
    let (path, root_index) = match resolved {
        path::ResolvedPath::Archive => return Ok(Err(SkipReason::Archive)),
        path::ResolvedPath::OutsideRoots => return Ok(Err(SkipReason::OutsideSongRoots)),
        path::ResolvedPath::Local { path, root_index } => (path, root_index),
    };
    report.inside_roots += 1;
    if !valid_hex(&row.md5, 32) || !valid_hex(&row.sha256, 64) {
        return Ok(Err(SkipReason::InvalidHash));
    }
    let Some(mode) = convert::key_mode_from_beatoraja(row.mode) else {
        return Ok(Err(SkipReason::UnsupportedMode));
    };
    let metadata = match std::fs::metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok(Err(SkipReason::MissingFile));
        }
        Err(_) => return Ok(Err(SkipReason::Unreadable)),
    };
    if !metadata.is_file() {
        return Ok(Err(SkipReason::MissingFile));
    }
    let modified_at = chart_mtime_seconds(metadata.modified().ok());
    if modified_at == UNKNOWN_CHART_MTIME {
        return Ok(Err(SkipReason::Unreadable));
    }
    let difference = modified_at.saturating_sub(row.date);
    if difference.abs() > MTIME_TOLERANCE_SECS {
        // ちょうど N 時間のずれは、時差や外付けドライブの形式のせいかもしれない。見つけて数えるだけ。
        let hours = (difference as f64 / 3600.0).round() as i64;
        if hours != 0
            && hours.abs() <= 24
            && (difference - hours * 3600).abs() <= MTIME_TOLERANCE_SECS
        {
            *report.time_offsets_hours.entry(hours).or_default() += 1;
        }
        return Ok(Err(SkipReason::ModifiedMismatch));
    }
    let information = songinfo
        .find(&row.sha256.to_ascii_lowercase())
        .with_context(|| format!("failed to read songinfo.db for {}", row.sha256))?;
    // `modified_at` は beatoraja の `date` ではなく、この PC で stat した値。
    // 次のスキャンの差分判定（大きさと更新時刻）と必ず合う。
    let file = convert::convert_file(
        row,
        path.clone(),
        root_index,
        metadata.len(),
        modified_at,
        request.scanned_at,
    );
    let chart = convert::convert_chart(row, mode, &path, information.as_ref());
    let analysis =
        information.as_ref().map(|info| convert::convert_analysis(info, mode, chart.total_notes));
    let lane_notes_unusable = information
        .as_ref()
        .is_some_and(|info| convert::parse_lane_notes(&info.lanenotes, mode).is_none());
    Ok(Ok((ConvertedChart { file, chart, analysis }, lane_notes_unusable)))
}

/// `songs import-beatoraja <DIR> [--dry-run] [--map FROM=TO]... [--compare]`。
/// `--dry-run` なしは `library.db` へ仮登録として書く（S2）。`--compare` は `--dry-run` のときだけ。
pub fn run_command(
    app_paths: &crate::paths::AppPaths,
    input: &str,
    dry_run: bool,
    mappings: &[String],
    compare: bool,
) -> Result<()> {
    use crate::config::load::load_app_config;

    anyhow::ensure!(
        dry_run || !compare,
        "--compare reads library.db and works only with --dry-run"
    );
    let mappings =
        mappings.iter().map(|spec| PathMapping::parse(spec)).collect::<Result<Vec<_>>>()?;
    let app_config = if app_paths.config_toml.exists() {
        load_app_config(&app_paths.config_toml)?
    } else {
        Default::default()
    };
    anyhow::ensure!(
        SongRoot::any_user_registered(&app_config),
        "no enabled song roots; add them with `songs add <PATH>` first"
    );
    let entries = crate::songs_cmd::configured_library_roots(&app_config, app_paths);
    let roots = SongRoot::from_entries(&entries);
    let scanned_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64);
    let request = ImportRequest {
        beatoraja_dir: resolve_beatoraja_dir(Path::new(input)),
        roots,
        mappings,
        scanned_at,
    };
    if !dry_run {
        app_paths.ensure_dirs()?;
        crate::storage::migration::migrate_library_db(&app_paths.library_db)?;
        let mut db = crate::storage::library_db::LibraryDatabase::open(&app_paths.library_db)?;
        println!(
            "Importing {} into library.db as provisional rows",
            request.beatoraja_dir.display()
        );
        print!("{}", write_import(&mut db, &request)?);
        return Ok(());
    }
    println!("Reading {} (read-only; nothing is written)", request.beatoraja_dir.display());
    let report = if compare {
        anyhow::ensure!(
            app_paths.library_db.is_file(),
            "library.db not found; run `songs load` first to compare"
        );
        let conn = rusqlite::Connection::open_with_flags(
            &app_paths.library_db,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .with_context(|| format!("failed to open {}", app_paths.library_db.display()))?;
        let mut comparer = compare::LibraryComparer::default();
        let report = plan_import_with(&request, |chart| comparer.add(&conn, &chart))?;
        print!("{report}");
        print!("{}", comparer.finish());
        return Ok(());
    } else {
        plan_import_with(&request, |_| Ok(()))?
    };
    print!("{report}");
    Ok(())
}
