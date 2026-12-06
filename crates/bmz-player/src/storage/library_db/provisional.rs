//! beatoraja の曲 DB から取り込んだ「仮登録」の行を書く（Issue #34 / #42）。
//!
//! 仮の印は `charts.import_version = -1`。今の版（`CHART_IMPORT_VERSION`）より小さいので、
//! 普通のスキャンは「版が違う」と見て BMZ の解析で置き換える。同じ sha256 の本登録の行が
//! あれば、版の大きい本登録の行が選ばれる（`ORDER BY import_version DESC`）。
//! 新しい列も migration も足さない。
//!
//! 書く順番は普通の取り込み（`write_prepared_chart_import`）と同じ：
//! `chart_files` → `charts` → `chart_file_links` → `chart_analysis` → コースの紐づけ。

use super::*;
use crate::storage::beatoraja_song_import::ConvertedChart;

/// 仮登録の印。`CHART_IMPORT_VERSION` より小さい値なら、普通のスキャンが置き換える。
/// 負の値にしているのは、同じ sha256 の本登録の行より優先されないようにするため。
pub(in crate::storage) const PROVISIONAL_IMPORT_VERSION: i64 = -1;

/// 「次のスキャンで必ず読み直す」印（文字コードの変更など）。仮登録（-1）とは別の値。
pub(in crate::storage) const REIMPORT_REQUIRED_VERSION: i64 = -2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::storage) enum ProvisionalWrite {
    Written,
    /// 同じパスの登録が既にある。上書きしない（本登録の行を仮で潰さない）。
    PathExists,
}

impl LibraryDatabase {
    /// 1 譜面を仮登録する。呼び出し側がトランザクションを持つ。
    pub(in crate::storage) fn write_provisional_chart(
        conn: &Connection,
        root_id: i64,
        converted: &ConvertedChart,
    ) -> Result<ProvisionalWrite> {
        let file = &converted.file;
        let chart = &converted.chart;
        let path = to_folder_key(&file.path);
        let exists: bool = conn
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM chart_files WHERE path = ?1)")?
            .query_row(params![path], |row| row.get(0))?;
        if exists {
            return Ok(ProvisionalWrite::PathExists);
        }
        let chart_file_id: i64 = conn
            .prepare_cached(
                "INSERT INTO chart_files (
                    root_id, path, file_size, modified_at, md5, sha256,
                    scanned_at, first_seen_at, parse_status
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                RETURNING id",
            )?
            .query_row(
                params![
                    root_id,
                    path,
                    file.file_size as i64,
                    file.modified_at,
                    file.md5,
                    file.sha256,
                    file.scanned_at,
                    file.first_seen_at,
                    file.parse_status,
                ],
                |row| row.get(0),
            )?;
        conn.prepare_cached(
            "INSERT INTO charts (
                sha256, md5, title, subtitle, artist, subartist, genre,
                difficulty_name, play_level, mode, total_notes, initial_bpm,
                min_bpm, max_bpm, length_ms, ln_type, has_bga, has_long_notes,
                has_mines, folder_path, stage_file, preview_file,
                banner_file, backbmp_file, judge_rank, gauge_total, bms_total,
                has_undefined_ln, has_defined_ln, has_defined_cn, has_defined_hcn,
                undefined_ln_pairs, defined_ln_pairs, defined_cn_pairs, defined_hcn_pairs,
                has_bms_random, source_url, append_url, headers_json, import_version,
                has_defined_hln, defined_hln_pairs, kaleid_json, has_document
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27,
                ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35, ?36, ?37, ?38, ?39, ?40, ?41, ?42, ?43, ?44
            )",
        )?
        .execute(params![
            chart.sha256,
            chart.md5,
            chart.title,
            chart.subtitle,
            chart.artist,
            chart.subartist,
            chart.genre,
            chart.difficulty_name,
            chart.play_level,
            chart.mode,
            chart.total_notes,
            chart.initial_bpm,
            chart.min_bpm,
            chart.max_bpm,
            chart.length_ms,
            chart.ln_type,
            chart.has_bga,
            chart.has_long_notes,
            chart.has_mines,
            chart.folder_path,
            chart.stage_file,
            chart.preview_file,
            chart.banner_file,
            chart.backbmp_file,
            chart.judge_rank,
            chart.gauge_total,
            chart.bms_total,
            chart.has_undefined_ln,
            chart.has_defined_ln,
            chart.has_defined_cn,
            chart.has_defined_hcn,
            chart.undefined_ln_pairs,
            chart.defined_ln_pairs,
            chart.defined_cn_pairs,
            chart.defined_hcn_pairs,
            chart.has_bms_random,
            chart.source_url,
            chart.append_url,
            chart.headers_json,
            PROVISIONAL_IMPORT_VERSION,
            chart.has_defined_hln,
            chart.defined_hln_pairs,
            chart.kaleid_json,
            // beatoraja の値（仮）。BMZ の解析に置き換わるとき、フォルダを読んだ値で上書きされる。
            chart.has_document,
        ])?;
        let chart_id = conn.last_insert_rowid();
        conn.prepare_cached(
            "INSERT INTO chart_file_links (chart_id, chart_file_id) VALUES (?1, ?2)",
        )?
        .execute(params![chart_id, chart_file_id])?;
        if let Some(analysis) = &converted.analysis {
            write_provisional_analysis(conn, chart_id, analysis)?;
        }
        super::super::course_db::refresh_course_entries_for_chart(conn, &chart.sha256, &chart.md5)?;
        Ok(ProvisionalWrite::Written)
    }
}

fn write_provisional_analysis(
    conn: &Connection,
    chart_id: i64,
    analysis: &ChartAnalysis,
) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO chart_analysis (
            chart_id, normal_notes, long_notes, scratch_notes, long_scratch_notes,
            density, peak_density, end_density, total_gauge, main_bpm,
            distribution_json, speed_changes_json, lane_notes_json, analysis_version
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
    )?
    .execute(params![
        chart_id,
        analysis.normal_notes,
        analysis.long_notes,
        analysis.scratch_notes,
        analysis.long_scratch_notes,
        analysis.density,
        analysis.peak_density,
        analysis.end_density,
        analysis.total_gauge,
        analysis.main_bpm,
        pack_analysis_text(encode_distribution_compact(&analysis.distribution))?,
        pack_analysis_text(serde_json::to_string(&analysis.speed_changes)?)?,
        pack_analysis_text(serde_json::to_string(&analysis.lane_notes)?)?,
        PROVISIONAL_IMPORT_VERSION,
    ])?;
    Ok(())
}

/// 仮登録の行のファイル。置き換えの対象を探すのに使う（Issue #66）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvisionalFile {
    pub chart_file_id: i64,
    pub root_id: Option<i64>,
    pub path: PathBuf,
}

const PROVISIONAL_FILES_SQL: &str = "SELECT f.id, f.root_id, f.path
     FROM chart_files f
     JOIN chart_file_links l ON l.chart_file_id = f.id
     JOIN charts c ON c.id = l.chart_id
     WHERE c.import_version = ?1";

fn provisional_file_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProvisionalFile> {
    Ok(ProvisionalFile {
        chart_file_id: row.get(0)?,
        root_id: row.get(1)?,
        path: PathBuf::from(row.get::<_, String>(2)?),
    })
}

impl LibraryDatabase {
    /// 仮の行のファイルを `chart_file_id` の昇順で最大 `limit` 件返す。
    /// `after` より大きい id だけを見るので、失敗した行を飛ばして先へ進める。
    pub fn provisional_chart_files(
        &self,
        after: i64,
        limit: usize,
    ) -> Result<Vec<ProvisionalFile>> {
        let mut stmt = self.conn().prepare_cached(&format!(
            "{PROVISIONAL_FILES_SQL} AND f.id > ?2 ORDER BY f.id LIMIT ?3"
        ))?;
        let rows = stmt.query_map(
            params![PROVISIONAL_IMPORT_VERSION, after, limit as i64],
            provisional_file_from_row,
        )?;
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// 遊ぶ譜面の行が仮なら、そのファイルを返す。本登録なら `None`。
    pub fn provisional_chart_file_for_chart(
        &self,
        chart_id: i64,
    ) -> Result<Option<ProvisionalFile>> {
        self.conn()
            .prepare_cached(&format!("{PROVISIONAL_FILES_SQL} AND c.id = ?2 LIMIT 1"))?
            .query_row(params![PROVISIONAL_IMPORT_VERSION, chart_id], provisional_file_from_row)
            .optional()
            .map_err(Into::into)
    }

    pub fn count_provisional_charts(&self) -> Result<u64> {
        let count: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM charts WHERE import_version = ?1",
            params![PROVISIONAL_IMPORT_VERSION],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as u64)
    }
}
