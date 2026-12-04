//! 仮登録の書き込み（S2）。読み取りと変換は `plan_import_with`、書き込みは
//! `LibraryDatabase::write_provisional_chart`。
//!
//! 1 トランザクションに書く件数は普通のスキャンと同じ考え方でまとめる。件数が多く、
//! DB がほぼ空（または取り込みが大半）のときは、#40 の `BulkIndexScan` で検索用の
//! インデックスを外し、最後に作り直す。

use std::path::Path;

use anyhow::Result;
use rusqlite::TransactionBehavior;

use super::{ConvertedChart, ImportReport, ImportRequest, SongRoot, plan_import_with_progress};
use crate::storage::library_db::{BulkIndexScan, LibraryDatabase, ProvisionalWrite};

/// 1 トランザクションに書く最大件数。
const WRITE_BATCH: usize = 500;

#[derive(Debug, Clone, Default)]
pub struct WriteReport {
    pub import: ImportReport,
    /// 仮登録として書いた譜面の数。
    pub written: u64,
    /// 同じパスの登録が既にあり、上書きしなかった数。
    pub already_registered: u64,
    /// 検索用のインデックスを外して、最後に作り直したか。
    pub bulk_index_used: bool,
}

impl std::fmt::Display for WriteReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.import)?;
        writeln!(f, "written (provisional): {}", self.written)?;
        if self.already_registered > 0 {
            writeln!(
                f,
                "kept as is:         {} (the path was already registered; not overwritten)",
                self.already_registered
            )?;
        }
        if self.written > 0 {
            writeln!(
                f,
                "NOTE: the rows are provisional (import_version = -1). Run `songs load` to \
                 replace them with BMZ's own analysis; until then the values are beatoraja's."
            )?;
        }
        Ok(())
    }
}

/// 取り込める行を `library.db` へ仮登録として書く。
pub fn write_import(db: &mut LibraryDatabase, request: &ImportRequest) -> Result<WriteReport> {
    write_import_with_progress(db, request, |_, _| true)
}

/// [`write_import`] に進み具合を足したもの。`progress(読んだ行数, 全行数)` が `false` を返すと
/// [`super::ImportCancelled`] で止める（書き終えた分は残る。インデックスは作り直す）。
pub fn write_import_with_progress(
    db: &mut LibraryDatabase,
    request: &ImportRequest,
    progress: impl FnMut(u64, u64) -> bool,
) -> Result<WriteReport> {
    // 全件を数え直さず、`songdata.db` の行数を「取り込む件数の上限」として使う。
    let estimate = super::source_row_count(request)?;
    let mut bulk = BulkIndexScan::begin(db, true)?;
    let mut state = WriteState::new(&request.roots);
    let result = write_all(db, request, &mut bulk, estimate, &mut state, progress);
    // 失敗してもインデックスは作り直す。
    let rebuilt = bulk.finish(db);
    let import = result?;
    rebuilt?;
    Ok(WriteReport {
        import,
        written: state.written,
        already_registered: state.already_registered,
        bulk_index_used: bulk.used(),
    })
}

struct WriteState {
    root_ids: Vec<Option<i64>>,
    pending: Vec<ConvertedChart>,
    written: u64,
    already_registered: u64,
}

impl WriteState {
    fn new(roots: &[SongRoot]) -> Self {
        Self {
            root_ids: vec![None; roots.len()],
            pending: Vec::with_capacity(WRITE_BATCH),
            written: 0,
            already_registered: 0,
        }
    }

    fn flush(&mut self, db: &mut LibraryDatabase, roots: &[SongRoot]) -> Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        // root は、その root に書く行が初めて出たときに登録する（普通のスキャンと同じ upsert）。
        for chart in &self.pending {
            let index = chart.file.root_index;
            if self.root_ids[index].is_none() {
                let root = &roots[index];
                self.root_ids[index] =
                    Some(db.upsert_root(Path::new(&root.path), true, root.recursive)?);
            }
        }
        let tx = db.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (mut written, mut existing) = (0, 0);
        for chart in &self.pending {
            let root_id = self.root_ids[chart.file.root_index].expect("root registered above");
            match LibraryDatabase::write_provisional_chart(&tx, root_id, chart)? {
                ProvisionalWrite::Written => written += 1,
                ProvisionalWrite::PathExists => existing += 1,
            }
        }
        tx.commit()?;
        self.written += written;
        self.already_registered += existing;
        self.pending.clear();
        Ok(())
    }
}

fn write_all(
    db: &mut LibraryDatabase,
    request: &ImportRequest,
    bulk: &mut BulkIndexScan,
    estimate: u64,
    state: &mut WriteState,
    progress: impl FnMut(u64, u64) -> bool,
) -> Result<ImportReport> {
    bulk.consider(db, usize::try_from(estimate).unwrap_or(usize::MAX))?;
    let report = plan_import_with_progress(
        request,
        |chart| {
            state.pending.push(chart);
            if state.pending.len() >= WRITE_BATCH {
                state.flush(db, &request.roots)?;
            }
            Ok(())
        },
        progress,
    );
    // 止めたときも、読み終えた分までの未書き込みの行は書いておく。
    let report = match report {
        Ok(report) => report,
        Err(error) => {
            if error.downcast_ref::<super::ImportCancelled>().is_some() {
                state.flush(db, &request.roots)?;
            }
            return Err(error);
        }
    };
    state.flush(db, &request.roots)?;
    Ok(report)
}
