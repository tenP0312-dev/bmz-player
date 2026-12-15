//! beatoraja の行を、BMZ の `chart_files` / `charts` / `chart_analysis` に入れる形へ変換する。
//!
//! 対応表は Issue #34「その1」のとおり。beatoraja に無い値は既定値にし、
//! BMZ の数え方と違いうる値は「仮」の値として扱う（置き換えは S2 以降）。

use bmz_core::lane::{KeyMode, Lane};
use bmz_gameplay::gauge::gauge_total_for_chart;

use super::source::{InformationRow, SongRow};
use crate::storage::library_db::{
    ChartAnalysis, ChartDistributionSecond, ChartLaneNotes, ChartSpeedChange,
};

/// `chart_files` に入れる行。`root_index` は `SongRoot` の並びの番号（root_id は S2 で決める）。
#[derive(Debug, Clone, PartialEq)]
pub struct ChartFileRow {
    pub root_index: usize,
    pub path: String,
    pub file_size: u64,
    pub modified_at: i64,
    pub md5: String,
    pub sha256: String,
    pub scanned_at: i64,
    pub first_seen_at: i64,
    pub parse_status: &'static str,
}

/// `charts` に入れる行（BMZ の列名のまま）。
#[derive(Debug, Clone, PartialEq)]
pub struct ChartRow {
    pub sha256: String,
    pub md5: String,
    pub title: String,
    pub subtitle: String,
    pub artist: String,
    pub subartist: String,
    pub genre: String,
    pub difficulty_name: String,
    pub play_level: String,
    pub mode: &'static str,
    pub total_notes: u32,
    pub initial_bpm: f64,
    pub min_bpm: f64,
    pub max_bpm: f64,
    pub length_ms: i64,
    pub ln_type: &'static str,
    pub has_bga: bool,
    pub has_long_notes: bool,
    pub has_mines: bool,
    pub folder_path: String,
    pub stage_file: String,
    pub preview_file: String,
    pub banner_file: String,
    pub backbmp_file: String,
    pub judge_rank: Option<i32>,
    pub gauge_total: f64,
    pub bms_total: f64,
    pub has_undefined_ln: bool,
    pub has_defined_ln: bool,
    pub has_defined_cn: bool,
    pub has_defined_hcn: bool,
    pub has_defined_hln: bool,
    pub undefined_ln_pairs: u32,
    pub defined_ln_pairs: u32,
    pub defined_cn_pairs: u32,
    pub defined_hcn_pairs: u32,
    pub defined_hln_pairs: u32,
    pub has_bms_random: bool,
    pub has_document: bool,
    pub source_url: String,
    pub append_url: String,
    pub headers_json: &'static str,
    pub kaleid_json: &'static str,
}

/// 変換した 1 譜面ファイル分。リンク（`chart_file_links`）は「この file ↔ この chart」の 1 対 1。
#[derive(Debug, Clone, PartialEq)]
pub struct ConvertedChart {
    pub file: ChartFileRow,
    pub chart: ChartRow,
    /// `songinfo.db` に同じ sha256 の行があったときだけ入る。
    pub analysis: Option<ChartAnalysis>,
}

const FEATURE_UNDEFINED_LN: i64 = 1;
const FEATURE_MINE: i64 = 2;
const FEATURE_RANDOM: i64 = 4;
const FEATURE_LN: i64 = 8;
const FEATURE_CN: i64 = 16;
const FEATURE_HCN: i64 = 32;
const CONTENT_DOCUMENT: i64 = 1;
const CONTENT_BGA: i64 = 2;

/// beatoraja の `mode`（jbms-parser `Mode.id`）。BMZ が扱えないものは `None`。
pub fn key_mode_from_beatoraja(id: i64) -> Option<KeyMode> {
    match id {
        5 => Some(KeyMode::K5),
        7 => Some(KeyMode::K7),
        9 => Some(KeyMode::K9),
        10 => Some(KeyMode::K10),
        14 => Some(KeyMode::K14),
        _ => None,
    }
}

/// beatoraja の `difficulty`（1〜5）を BMZ の名前にする。0 や範囲外は空文字。
pub fn difficulty_name(value: i64) -> &'static str {
    match value {
        1 => "BEGINNER",
        2 => "NORMAL",
        3 => "HYPER",
        4 => "ANOTHER",
        5 => "INSANE",
        _ => "",
    }
}

fn ln_type(feature: i64) -> &'static str {
    if feature & FEATURE_CN != 0 {
        "Cn"
    } else if feature & FEATURE_HCN != 0 {
        "Hcn"
    } else if feature & FEATURE_LN != 0 {
        "Ln"
    } else if feature & FEATURE_UNDEFINED_LN != 0 {
        "LongNote"
    } else {
        ""
    }
}

pub fn convert_file(
    row: &SongRow,
    path: String,
    root_index: usize,
    file_size: u64,
    modified_at: i64,
    scanned_at: i64,
) -> ChartFileRow {
    ChartFileRow {
        root_index,
        path,
        file_size,
        modified_at,
        md5: row.md5.to_ascii_lowercase(),
        sha256: row.sha256.to_ascii_lowercase(),
        scanned_at,
        first_seen_at: row.adddate,
        parse_status: "Parsed",
    }
}

pub fn convert_chart(
    row: &SongRow,
    mode: KeyMode,
    path: &str,
    information: Option<&InformationRow>,
) -> ChartRow {
    let feature = row.feature;
    let notes = row.notes.clamp(0, i64::from(u32::MAX)) as u32;
    let bpm_from_speed = information
        .and_then(|info| parse_speed_changes(&info.speedchange).first().copied())
        .filter(|first| first.time_ms == 0 && first.speed > 0.0)
        .map(|first| first.speed);
    // beatoraja に初期 BPM の列は無い。`songinfo.db` の速度変化の先頭（= 初期 BPM）を使い、
    // 無ければ最大 BPM にする（BPM が 1 つだけの譜面では正しい値になる）。
    let initial_bpm = bpm_from_speed.unwrap_or(row.maxbpm as f64);
    let total = information.map(|info| info.total).filter(|total| *total > 0.0);
    ChartRow {
        sha256: row.sha256.to_ascii_lowercase(),
        md5: row.md5.to_ascii_lowercase(),
        title: row.title.clone(),
        subtitle: row.subtitle.clone(),
        artist: row.artist.clone(),
        subartist: row.subartist.clone(),
        genre: row.genre.clone(),
        difficulty_name: difficulty_name(row.difficulty).to_string(),
        play_level: row.level.to_string(),
        mode: mode.as_str(),
        total_notes: notes,
        initial_bpm,
        min_bpm: row.minbpm as f64,
        max_bpm: row.maxbpm as f64,
        length_ms: row.length,
        ln_type: ln_type(feature),
        has_bga: row.content & CONTENT_BGA != 0,
        has_long_notes: feature & (FEATURE_UNDEFINED_LN | FEATURE_LN | FEATURE_CN | FEATURE_HCN)
            != 0,
        has_mines: feature & FEATURE_MINE != 0,
        folder_path: super::path::parent_folder(path),
        stage_file: row.stagefile.clone(),
        preview_file: row.preview.clone(),
        banner_file: row.banner.clone(),
        backbmp_file: row.backbmp.clone(),
        judge_rank: i32::try_from(row.judge).ok(),
        gauge_total: gauge_total_for_chart(total, notes),
        bms_total: total.unwrap_or(0.0),
        has_undefined_ln: feature & FEATURE_UNDEFINED_LN != 0,
        has_defined_ln: feature & FEATURE_LN != 0,
        has_defined_cn: feature & FEATURE_CN != 0,
        has_defined_hcn: feature & FEATURE_HCN != 0,
        has_defined_hln: false,
        undefined_ln_pairs: 0,
        defined_ln_pairs: 0,
        defined_cn_pairs: 0,
        defined_hcn_pairs: 0,
        defined_hln_pairs: 0,
        has_bms_random: feature & FEATURE_RANDOM != 0,
        has_document: row.content & CONTENT_DOCUMENT != 0,
        source_url: String::new(),
        append_url: String::new(),
        headers_json: "{}",
        kaleid_json: "{}",
    }
}

/// beatoraja のレーン番号（キー → スクラッチの順）から BMZ の `Lane` を返す。
pub fn bmz_lane(mode: KeyMode, index: usize) -> Option<Lane> {
    let key = |number: usize| Lane::ALL.get(number).copied();
    match mode {
        KeyMode::K5 => match index {
            0..=4 => key(index + 1),
            5 => Some(Lane::Scratch),
            _ => None,
        },
        KeyMode::K7 => match index {
            0..=6 => key(index + 1),
            7 => Some(Lane::Scratch),
            _ => None,
        },
        KeyMode::K9 => (index < 9).then(|| key(index + 1)).flatten(),
        KeyMode::K10 => match index {
            0..=4 => key(index + 1),
            5 => Some(Lane::Scratch),
            6..=10 => key(index + 2),
            11 => Some(Lane::Scratch2),
            _ => None,
        },
        KeyMode::K14 => match index {
            0..=6 => key(index + 1),
            7 => Some(Lane::Scratch),
            8..=14 => key(index),
            15 => Some(Lane::Scratch2),
            _ => None,
        },
        // beatoraja の曲 DB の mode は 5 / 7 / 9 / 10 / 14 だけを取り込む（`key_mode_from_beatoraja`）。
        KeyMode::K4 | KeyMode::K6 | KeyMode::K8 | KeyMode::K24 | KeyMode::K48 => None,
    }
}

/// `distribution`：先頭 `#` なら 1 秒 7 値、無ければ古い形（5 値：bodies なし）。
pub fn parse_distribution(value: &str) -> Vec<ChartDistributionSecond> {
    fn digit(byte: u8) -> Option<u16> {
        match byte {
            b'0'..=b'9' => Some(u16::from(byte - b'0')),
            b'a'..=b'z' => Some(u16::from(byte - b'a') + 10),
            b'A'..=b'Z' => Some(u16::from(byte - b'A') + 10),
            _ => None,
        }
    }
    let (compact, body) = match value.strip_prefix('#') {
        Some(rest) => (true, rest),
        None => (false, value),
    };
    let per_second = if compact { 7 } else { 5 };
    if body.is_empty() || !body.is_ascii() || !body.len().is_multiple_of(per_second * 2) {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(body.len() / (per_second * 2));
    for chunk in body.as_bytes().chunks(per_second * 2) {
        let mut values = [0u16; 7];
        for slot in 0..per_second {
            let Some(high) = digit(chunk[slot * 2]) else { return Vec::new() };
            let Some(low) = digit(chunk[slot * 2 + 1]) else { return Vec::new() };
            // 古い形の 5 値は beatoraja の添字 0, 2, 3, 5, 6 に入る。
            let index = if compact { slot } else { [0, 2, 3, 5, 6][slot] };
            values[index] = high * 36 + low;
        }
        out.push(ChartDistributionSecond {
            scratch_long_heads: values[0],
            scratch_long_bodies: values[1],
            scratch_taps: values[2],
            key_long_heads: values[3],
            key_long_bodies: values[4],
            key_taps: values[5],
            mines: values[6],
        });
    }
    out
}

/// `speedchange`：`速度,時刻(ms),速度,時刻(ms)…`。壊れていれば空（beatoraja と同じ）。
pub fn parse_speed_changes(value: &str) -> Vec<ChartSpeedChange> {
    let numbers: Option<Vec<f64>> =
        value.split(',').map(|part| part.trim().parse::<f64>().ok()).collect();
    match numbers {
        Some(numbers) if !numbers.is_empty() && numbers.len() % 2 == 0 => numbers
            .chunks(2)
            .map(|pair| ChartSpeedChange { speed: pair[0], time_ms: pair[1] as i64 })
            .collect(),
        _ => Vec::new(),
    }
}

/// `lanenotes`：レーンごとに `通常,LN,地雷`。BMZ のレーン番号（モードのレーン数ぶん）に直す。
/// 形が合わなければ `None`。
pub fn parse_lane_notes(value: &str, mode: KeyMode) -> Option<Vec<ChartLaneNotes>> {
    let numbers: Option<Vec<u32>> =
        value.split(',').map(|part| part.trim().parse::<u32>().ok()).collect();
    let numbers = numbers?;
    if numbers.is_empty() || numbers.len() % 3 != 0 {
        return None;
    }
    // BMZ のスキャン（`ChartAnalysis::from_chart_with_total`）と同じく、モードのレーン数だけ持つ。
    let mut lanes: Vec<ChartLaneNotes> = Lane::ALL[..mode.pattern_len()]
        .iter()
        .map(|lane| ChartLaneNotes { lane_index: lane.index() as u8, ..Default::default() })
        .collect();
    for (index, triple) in numbers.chunks(3).enumerate() {
        let lane = bmz_lane(mode, index)?;
        let slot = &mut lanes[lane.index()];
        slot.normal_notes = triple[0];
        slot.long_notes = triple[1];
        slot.mines = triple[2];
    }
    Some(lanes)
}

fn clamp_u32(value: i64) -> u32 {
    value.clamp(0, i64::from(u32::MAX)) as u32
}

/// `information` の行を BMZ の `ChartAnalysis` にする。
/// ノーツ数は、`lanenotes` があれば BMZ と同じ数え方（全レーンの合計）にそろえる。
pub fn convert_analysis(info: &InformationRow, mode: KeyMode, total_notes: u32) -> ChartAnalysis {
    let lane_notes = parse_lane_notes(&info.lanenotes, mode);
    let (normal, long, scratch, long_scratch) = match &lane_notes {
        Some(lanes) => {
            let is_scratch = |lane: &&ChartLaneNotes| {
                lane.lane_index == Lane::Scratch.index() as u8
                    || lane.lane_index == Lane::Scratch2.index() as u8
            };
            (
                lanes.iter().map(|lane| lane.normal_notes).sum(),
                lanes.iter().map(|lane| lane.long_notes).sum(),
                lanes.iter().filter(is_scratch).map(|lane| lane.normal_notes).sum(),
                lanes.iter().filter(is_scratch).map(|lane| lane.long_notes).sum(),
            )
        }
        // beatoraja の n / ln はスクラッチを含まない。BMZ の normal_notes はスクラッチ込み。
        None => (
            clamp_u32(info.n + info.s),
            clamp_u32(info.ln + info.ls),
            clamp_u32(info.s),
            clamp_u32(info.ls),
        ),
    };
    let total = (info.total > 0.0).then_some(info.total);
    ChartAnalysis {
        normal_notes: normal,
        long_notes: long,
        scratch_notes: scratch,
        long_scratch_notes: long_scratch,
        density: info.density,
        peak_density: info.peakdensity,
        end_density: info.enddensity,
        total_gauge: gauge_total_for_chart(total, total_notes),
        main_bpm: info.mainbpm,
        distribution: parse_distribution(&info.distribution),
        speed_changes: parse_speed_changes(&info.speedchange),
        lane_notes: lane_notes.unwrap_or_default(),
    }
}
