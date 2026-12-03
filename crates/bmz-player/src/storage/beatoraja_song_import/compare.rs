//! 変換した行と、BMZ が同じ譜面を自分でスキャンして `library.db` に入れた行を、列ごとに比べる。
//!
//! BMZ の `library.db` は読み取り専用で開いた接続を受け取るだけで、書かない。

use std::collections::{BTreeMap, HashMap};
use std::io::Read;

use anyhow::Result;
use flate2::read::DeflateDecoder;
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension};

use super::convert::{ChartFileRow, ChartRow, ConvertedChart, parse_distribution};
use crate::storage::library_db::{
    ChartAnalysis, ChartDistributionSecond, ChartLaneNotes, ChartSpeedChange,
};

/// 1 つの列の比べ結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnComparison {
    pub table: &'static str,
    pub column: &'static str,
    pub compared: u64,
    pub matched: u64,
    /// 合わなかった例（最大 3 つ。`beatoraja の変換値 -> BMZ の値`）。
    pub examples: Vec<String>,
}

impl ColumnComparison {
    pub fn mismatched(&self) -> u64 {
        self.compared - self.matched
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LibraryComparison {
    /// 変換した譜面のうち、BMZ の `library.db` に同じパスの行があったもの。
    pub found_in_library: u64,
    /// 同じパスの行が無かったもの（まだ BMZ でスキャンしていない）。
    pub not_in_library: u64,
    pub columns: Vec<ColumnComparison>,
}

type Pairs = Vec<(&'static str, Value)>;

fn int(value: impl Into<i64>) -> Value {
    Value::Integer(value.into())
}

fn text(value: &str) -> Value {
    Value::Text(value.to_string())
}

fn file_values(file: &ChartFileRow) -> Pairs {
    vec![
        ("file_size", Value::Integer(file.file_size as i64)),
        ("modified_at", int(file.modified_at)),
        ("md5", text(&file.md5)),
        ("sha256", text(&file.sha256)),
        ("first_seen_at", int(file.first_seen_at)),
        ("parse_status", text(file.parse_status)),
    ]
}

fn chart_values(chart: &ChartRow) -> Pairs {
    let flag = |value: bool| int(i64::from(value));
    vec![
        ("sha256", text(&chart.sha256)),
        ("md5", text(&chart.md5)),
        ("title", text(&chart.title)),
        ("subtitle", text(&chart.subtitle)),
        ("artist", text(&chart.artist)),
        ("subartist", text(&chart.subartist)),
        ("genre", text(&chart.genre)),
        ("difficulty_name", text(&chart.difficulty_name)),
        ("play_level", text(&chart.play_level)),
        ("mode", text(chart.mode)),
        ("total_notes", int(chart.total_notes)),
        ("initial_bpm", Value::Real(chart.initial_bpm)),
        ("min_bpm", Value::Real(chart.min_bpm)),
        ("max_bpm", Value::Real(chart.max_bpm)),
        ("length_ms", int(chart.length_ms)),
        ("ln_type", text(chart.ln_type)),
        ("has_bga", flag(chart.has_bga)),
        ("has_long_notes", flag(chart.has_long_notes)),
        ("has_mines", flag(chart.has_mines)),
        ("folder_path", text(&chart.folder_path)),
        ("stage_file", text(&chart.stage_file)),
        ("preview_file", text(&chart.preview_file)),
        ("banner_file", text(&chart.banner_file)),
        ("backbmp_file", text(&chart.backbmp_file)),
        ("judge_rank", chart.judge_rank.map_or(Value::Null, int)),
        ("gauge_total", Value::Real(chart.gauge_total)),
        ("bms_total", Value::Real(chart.bms_total)),
        ("has_undefined_ln", flag(chart.has_undefined_ln)),
        ("has_defined_ln", flag(chart.has_defined_ln)),
        ("has_defined_cn", flag(chart.has_defined_cn)),
        ("has_defined_hcn", flag(chart.has_defined_hcn)),
        ("has_defined_hln", flag(chart.has_defined_hln)),
        ("undefined_ln_pairs", int(chart.undefined_ln_pairs)),
        ("defined_ln_pairs", int(chart.defined_ln_pairs)),
        ("defined_cn_pairs", int(chart.defined_cn_pairs)),
        ("defined_hcn_pairs", int(chart.defined_hcn_pairs)),
        ("defined_hln_pairs", int(chart.defined_hln_pairs)),
        ("has_bms_random", flag(chart.has_bms_random)),
        ("has_document", flag(chart.has_document)),
        ("source_url", text(&chart.source_url)),
        ("append_url", text(&chart.append_url)),
        ("headers_json", text(chart.headers_json)),
        ("kaleid_json", text(chart.kaleid_json)),
    ]
}

fn analysis_values(analysis: &ChartAnalysis) -> Pairs {
    vec![
        ("normal_notes", int(analysis.normal_notes)),
        ("long_notes", int(analysis.long_notes)),
        ("scratch_notes", int(analysis.scratch_notes)),
        ("long_scratch_notes", int(analysis.long_scratch_notes)),
        ("density", Value::Real(analysis.density)),
        ("peak_density", Value::Real(analysis.peak_density)),
        ("end_density", Value::Real(analysis.end_density)),
        ("total_gauge", Value::Real(analysis.total_gauge)),
        ("main_bpm", Value::Real(analysis.main_bpm)),
    ]
}

fn same(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Real(a), Value::Real(b)) => (a - b).abs() < 1e-6,
        (Value::Integer(a), Value::Real(b)) | (Value::Real(b), Value::Integer(a)) => {
            (*a as f64 - b).abs() < 1e-6
        }
        _ => left == right,
    }
}

fn show(value: &Value) -> String {
    match value {
        Value::Null => "NULL".into(),
        Value::Integer(value) => value.to_string(),
        Value::Real(value) => value.to_string(),
        Value::Text(value) => format!("{value:?}"),
        Value::Blob(value) => format!("<{} bytes>", value.len()),
    }
}

fn row_values(conn: &Connection, sql: &str, id: i64) -> Result<Option<HashMap<String, Value>>> {
    let mut statement = conn.prepare(sql)?;
    let names: Vec<String> = statement.column_names().map(|name| name.to_string()).collect();
    Ok(statement
        .query_row([id], |row| {
            let mut map = HashMap::new();
            for (index, name) in names.iter().enumerate() {
                map.insert(name.clone(), row.get::<_, Value>(index)?);
            }
            Ok(map)
        })
        .optional()?)
}

/// BMZ の保存形式（TEXT か、先頭 1 バイト + deflate の BLOB）から文字を取り出す。
fn analysis_text(value: &Value) -> Option<String> {
    match value {
        Value::Text(text) => Some(text.clone()),
        Value::Blob(bytes) => {
            let (&1, compressed) = bytes.split_first()? else { return None };
            let mut out = String::new();
            DeflateDecoder::new(compressed).read_to_string(&mut out).ok()?;
            Some(out)
        }
        _ => None,
    }
}

fn trimmed(mut distribution: Vec<ChartDistributionSecond>) -> Vec<ChartDistributionSecond> {
    while distribution.last().is_some_and(|second| *second == ChartDistributionSecond::default()) {
        distribution.pop();
    }
    distribution
}

#[derive(Default)]
struct Tally {
    columns: BTreeMap<(&'static str, &'static str), ColumnComparison>,
}

impl Tally {
    fn record(
        &mut self,
        table: &'static str,
        column: &'static str,
        ok: bool,
        detail: impl FnOnce() -> String,
    ) {
        let entry = self.columns.entry((table, column)).or_insert_with(|| ColumnComparison {
            table,
            column,
            compared: 0,
            matched: 0,
            examples: Vec::new(),
        });
        entry.compared += 1;
        if ok {
            entry.matched += 1;
        } else if entry.examples.len() < 3 {
            entry.examples.push(detail());
        }
    }

    fn compare_pairs(&mut self, table: &'static str, ours: Pairs, bmz: &HashMap<String, Value>) {
        for (column, value) in ours {
            let theirs = bmz.get(column).unwrap_or(&Value::Null);
            self.record(table, column, same(&value, theirs), || {
                format!("{} -> {}", show(&value), show(theirs))
            });
        }
    }
}

/// 変換した行を 1 つずつ比べる（全件をメモリに持たない）。
#[derive(Default)]
pub struct LibraryComparer {
    tally: Tally,
    result: LibraryComparison,
}

impl LibraryComparer {
    pub fn add(&mut self, conn: &Connection, converted: &ConvertedChart) -> Result<()> {
        let tally = &mut self.tally;
        let result = &mut self.result;
        let linked: Option<(i64, i64)> = conn
            .query_row(
                "SELECT cf.id, l.chart_id FROM chart_files cf
                 JOIN chart_file_links l ON l.chart_file_id = cf.id WHERE cf.path = ?1",
                [&converted.file.path],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((file_id, chart_id)) = linked else {
            result.not_in_library += 1;
            return Ok(());
        };
        result.found_in_library += 1;
        if let Some(bmz) = row_values(conn, "SELECT * FROM chart_files WHERE id = ?1", file_id)? {
            tally.compare_pairs("chart_files", file_values(&converted.file), &bmz);
        }
        if let Some(bmz) = row_values(conn, "SELECT * FROM charts WHERE id = ?1", chart_id)? {
            tally.compare_pairs("charts", chart_values(&converted.chart), &bmz);
        }
        let Some(analysis) = &converted.analysis else { return Ok(()) };
        let Some(bmz) =
            row_values(conn, "SELECT * FROM chart_analysis WHERE chart_id = ?1", chart_id)?
        else {
            return Ok(());
        };
        tally.compare_pairs("chart_analysis", analysis_values(analysis), &bmz);
        compare_json_columns(tally, analysis, &bmz);
        Ok(())
    }

    pub fn finish(mut self) -> LibraryComparison {
        self.result.columns = self.tally.columns.into_values().collect();
        self.result
    }
}

/// 変換した行を、`library.db`（BMZ の普通のスキャンの結果）の同じパスの行と比べる。
pub fn compare_with_library(
    conn: &Connection,
    charts: &[ConvertedChart],
) -> Result<LibraryComparison> {
    let mut comparer = LibraryComparer::default();
    for converted in charts {
        comparer.add(conn, converted)?;
    }
    Ok(comparer.finish())
}

fn compare_json_columns(tally: &mut Tally, analysis: &ChartAnalysis, bmz: &HashMap<String, Value>) {
    let column = |name: &str| bmz.get(name).and_then(analysis_text).unwrap_or_default();

    let theirs = trimmed(parse_distribution(&column("distribution_json")));
    let ours = trimmed(analysis.distribution.clone());
    tally.record("chart_analysis", "distribution_json", ours == theirs, || {
        format!("{} second(s) -> {} second(s); BMZ: {:?}", ours.len(), theirs.len(), theirs)
    });

    let theirs: Vec<ChartSpeedChange> =
        serde_json::from_str(&column("speed_changes_json")).unwrap_or_default();
    tally.record("chart_analysis", "speed_changes_json", analysis.speed_changes == theirs, || {
        format!("{:?} -> {:?}", analysis.speed_changes, theirs)
    });

    let theirs: Vec<ChartLaneNotes> =
        serde_json::from_str(&column("lane_notes_json")).unwrap_or_default();
    tally.record("chart_analysis", "lane_notes_json", analysis.lane_notes == theirs, || {
        format!("{} lane(s) -> {} lane(s)", analysis.lane_notes.len(), theirs.len())
    });
}

impl std::fmt::Display for LibraryComparison {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(
            f,
            "compared with library.db: {} chart(s) found, {} not in library.db yet",
            self.found_in_library, self.not_in_library
        )?;
        let mut table = "";
        for column in &self.columns {
            if column.table != table {
                table = column.table;
                writeln!(f, "[{table}]")?;
            }
            let state = if column.mismatched() == 0 { "same" } else { "DIFFERENT" };
            writeln!(
                f,
                "  {:<22} {:>9}  {}/{} match",
                column.column, state, column.matched, column.compared
            )?;
            for example in &column.examples {
                writeln!(f, "      e.g. {example}")?;
            }
        }
        Ok(())
    }
}
