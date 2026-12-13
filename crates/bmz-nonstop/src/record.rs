//! ノンストップミックス専用の記録（`nonstopmix/records/<識別>.jsonl`）。
//!
//! 通常の `score.db`・コース・段位・IR の記録とは別に持つ。セットと内容（`MixPlan::identity_hash`）
//! ごとに1ファイルで、1行が1回のプレイ。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::breakdown::TrackTally;

pub const RECORD_FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixRecord {
    pub format_version: u32,
    /// `MixPlan::identity_hash`（64桁の16進）。
    pub identity: String,
    pub set_id: String,
    pub set_name: String,
    /// プレイした時刻（Unix ms）。
    pub played_at: i64,
    /// セット全体の EX スコアと、最大値（ノーツ数 × 2）。
    pub ex_score: u32,
    pub max_ex_score: u32,
    pub max_combo: u32,
    /// クリアの種類（`ClearType` の名前。例: `Failed`、`Normal`、`Hard`）。
    pub clear: String,
    /// クリアの強さの順位。大きいほど強い。`best` の比較に使う。
    pub clear_rank: u8,
    /// 使ったゲージの名前。
    pub gauge: String,
    /// 終了時のゲージ（%）。
    pub gauge_value: f32,
    /// 配置オプションなど、遊び方の覚え書き。
    #[serde(default)]
    pub options: String,
    pub total: TrackTally,
    pub tracks: Vec<TrackTally>,
}

impl MixRecord {
    pub fn ex_rate(&self) -> f64 {
        if self.max_ex_score == 0 {
            0.0
        } else {
            f64::from(self.ex_score) / f64::from(self.max_ex_score)
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    #[error("record id is not a 64-digit hex identity: {0:?}")]
    InvalidIdentity(String),
    #[error("{op} {path}: {source}")]
    Io {
        op: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

fn file_for(dir: &Path, identity: &str) -> Result<PathBuf, RecordError> {
    let valid = identity.len() == 64 && identity.bytes().all(|b| b.is_ascii_hexdigit());
    if !valid {
        return Err(RecordError::InvalidIdentity(identity.to_string()));
    }
    Ok(dir.join(format!("{}.jsonl", identity.to_ascii_lowercase())))
}

/// 1回のプレイを追記する。既存の行は書き換えない。
pub fn append_record(dir: &Path, record: &MixRecord) -> Result<PathBuf, RecordError> {
    let path = file_for(dir, &record.identity)?;
    let io = |op, source| RecordError::Io { op, path: path.clone(), source };
    fs::create_dir_all(dir).map_err(|e| io("create", e))?;
    let mut line = serde_json::to_string(record).expect("a record always serializes");
    line.push('\n');
    let mut file =
        OpenOptions::new().create(true).append(true).open(&path).map_err(|e| io("open", e))?;
    file.write_all(line.as_bytes()).map_err(|e| io("write", e))?;
    file.sync_all().map_err(|e| io("sync", e))?;
    Ok(path)
}

#[derive(Debug, Default)]
pub struct LoadedRecords {
    pub records: Vec<MixRecord>,
    /// 読めなかった行の数（壊れた行・新しすぎる版）。残りの記録は読む。
    pub skipped: usize,
}

/// 識別に対応する記録を、古い順に読む。ファイルが無ければ空。
pub fn read_records(dir: &Path, identity: &str) -> Result<LoadedRecords, RecordError> {
    let path = file_for(dir, identity)?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(LoadedRecords::default()),
        Err(source) => return Err(RecordError::Io { op: "read", path, source }),
    };
    let mut loaded = LoadedRecords::default();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        match serde_json::from_str::<MixRecord>(line) {
            Ok(record)
                if record.format_version <= RECORD_FORMAT_VERSION
                    && record.identity.eq_ignore_ascii_case(identity) =>
            {
                loaded.records.push(record);
            }
            _ => loaded.skipped += 1,
        }
    }
    Ok(loaded)
}

/// 自己ベスト: EX スコアが高いもの。同じならクリアが強いもの、それも同じなら新しいもの。
pub fn best(records: &[MixRecord]) -> Option<&MixRecord> {
    records.iter().max_by_key(|r| (r.ex_score, r.clear_rank, r.played_at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(ex: u32, clear_rank: u8, at: i64) -> MixRecord {
        MixRecord {
            format_version: RECORD_FORMAT_VERSION,
            identity: "ab".repeat(32),
            set_id: "night".into(),
            set_name: "夜通しミックス".into(),
            played_at: at,
            ex_score: ex,
            max_ex_score: 2000,
            max_combo: 300,
            clear: "Normal".into(),
            clear_rank,
            gauge: "Normal".into(),
            gauge_value: 81.5,
            options: "RANDOM".into(),
            total: TrackTally { notes: 1000, pgreat: ex / 2, ..Default::default() },
            tracks: vec![TrackTally { notes: 500, ..Default::default() }; 2],
        }
    }

    #[test]
    fn records_append_and_read_back_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let records = dir.path().join("nonstopmix").join("records");
        assert!(read_records(&records, &"ab".repeat(32)).unwrap().records.is_empty());

        append_record(&records, &record(1500, 2, 10)).unwrap();
        append_record(&records, &record(1800, 3, 20)).unwrap();
        let loaded = read_records(&records, &"AB".repeat(32)).unwrap();
        assert_eq!(loaded.skipped, 0);
        assert_eq!(loaded.records.len(), 2);
        assert_eq!(loaded.records[0].ex_score, 1500);
        assert_eq!(loaded.records[1].tracks.len(), 2);
        assert!((loaded.records[1].ex_rate() - 0.9).abs() < 1e-9);
    }

    #[test]
    fn broken_lines_are_skipped_and_the_rest_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        append_record(dir.path(), &record(1000, 1, 1)).unwrap();
        let path = dir.path().join(format!("{}.jsonl", "ab".repeat(32)));
        let mut text = fs::read_to_string(&path).unwrap();
        text.push_str("{ not json\n");
        let mut future = record(1999, 9, 3);
        future.format_version = RECORD_FORMAT_VERSION + 1;
        text.push_str(&format!("{}\n", serde_json::to_string(&future).unwrap()));
        let mut other = record(1998, 9, 4);
        other.identity = "cd".repeat(32);
        text.push_str(&format!("{}\n\n", serde_json::to_string(&other).unwrap()));
        fs::write(&path, text).unwrap();

        let loaded = read_records(dir.path(), &"ab".repeat(32)).unwrap();
        assert_eq!(loaded.records.len(), 1);
        assert_eq!(loaded.skipped, 3);
    }

    #[test]
    fn the_best_record_prefers_score_then_clear_then_recency() {
        let records =
            vec![record(1500, 5, 1), record(1800, 1, 2), record(1800, 3, 3), record(1800, 3, 4)];
        let best = best(&records).unwrap();
        assert_eq!((best.ex_score, best.clear_rank, best.played_at), (1800, 3, 4));
        assert!(super::best(&[]).is_none());
    }

    #[test]
    fn identities_cannot_escape_the_records_directory() {
        let dir = tempfile::tempdir().unwrap();
        let mut bad = record(1, 1, 1);
        bad.identity = "../../score".into();
        assert!(matches!(append_record(dir.path(), &bad), Err(RecordError::InvalidIdentity(_))));
        assert!(matches!(read_records(dir.path(), "x"), Err(RecordError::InvalidIdentity(_))));
    }
}
