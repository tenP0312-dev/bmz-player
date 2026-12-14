//! 編集中のセットの曲を読んで、概観と確認の一覧を作る背景のワーカー。
//!
//! 画面の操作のたびに譜面を読み直さないよう、読んだ譜面は曲（`sha256` と固定した `#RANDOM`）
//! ごとに持つ。要求は世代つきで、新しい要求が来たら古い要求は捨てる。結果にも世代が付き、
//! 画面は古い世代の結果を使わない。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use bmz_chart::import::BmsRandomSource;
use bmz_chart::model::PlayableChart;
use bmz_nonstop::{ChartOverview, MixPlan, Review, TrackSource};

use crate::storage::common::hex_to_hash;
use crate::storage::library_db::LibraryDatabase;

/// 概観の区切り幅（ms）。
pub const OVERVIEW_BIN_MS: i64 = 250;
/// 持っておく譜面の数（セットの曲数の上限と同じ）。
const CACHE_LIMIT: usize = bmz_nonstop::plan::MAX_TRACKS;

/// 曲ごとの解析の結果。
#[derive(Debug, Clone)]
pub enum TrackAnalysis {
    /// ライブラリに無い。
    Missing,
    /// 読めなかった（理由は開発者向けの英語）。
    Failed(String),
    Ready(Arc<ChartOverview>),
}

impl TrackAnalysis {
    pub fn overview(&self) -> Option<&Arc<ChartOverview>> {
        match self {
            Self::Ready(overview) => Some(overview),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AnalysisResult {
    pub generation: u64,
    pub tracks: Vec<TrackAnalysis>,
    pub review: Review,
}

pub struct AnalysisRequest {
    pub generation: u64,
    pub plan: MixPlan,
}

/// 解析ワーカー。ライブラリは自分で開く（接続を共有しない）。
pub struct AnalysisWorker {
    requests: Option<Sender<AnalysisRequest>>,
    results: Receiver<AnalysisResult>,
    thread: Option<JoinHandle<()>>,
}

impl AnalysisWorker {
    /// `on_result` は結果が1件できるたびに呼ぶ（画面を起こすため）。
    pub fn spawn(library_db_path: PathBuf, on_result: impl Fn() + Send + 'static) -> Self {
        let (request_tx, request_rx) = channel::<AnalysisRequest>();
        let (result_tx, result_rx) = channel::<AnalysisResult>();
        let thread = std::thread::Builder::new()
            .name("nonstop-editor-analysis".into())
            .spawn(move || {
                let mut loader = ChartLoader::new(library_db_path);
                while let Ok(mut request) = request_rx.recv() {
                    // 溜まった要求は、最新のものだけを処理する
                    while let Ok(newer) = request_rx.try_recv() {
                        request = newer;
                    }
                    let result = analyze(&mut loader, &request);
                    if result_tx.send(result).is_err() {
                        break;
                    }
                    on_result();
                }
            })
            .ok();
        Self { requests: Some(request_tx), results: result_rx, thread }
    }

    pub fn submit(&self, request: AnalysisRequest) {
        if let Some(tx) = &self.requests {
            let _ = tx.send(request);
        }
    }

    /// 溜まった結果のうち最新の1件。
    pub fn poll(&self) -> Option<AnalysisResult> {
        let mut latest = None;
        while let Ok(result) = self.results.try_recv() {
            latest = Some(result);
        }
        latest
    }
}

impl Drop for AnalysisWorker {
    fn drop(&mut self) {
        // 送信側を閉じるとワーカーの受信が終わる
        self.requests = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

type ChartKey = (String, Option<Vec<i32>>);

/// 曲の譜面を読んで持っておく。
pub struct ChartLoader {
    library_db_path: PathBuf,
    library_db: Option<LibraryDatabase>,
    cache: HashMap<ChartKey, Result<Arc<PlayableChart>, LoadFailure>>,
}

#[derive(Debug, Clone)]
enum LoadFailure {
    Missing,
    Failed(String),
}

impl ChartLoader {
    pub fn new(library_db_path: PathBuf) -> Self {
        Self { library_db_path, library_db: None, cache: HashMap::new() }
    }

    fn db(&mut self) -> Result<&LibraryDatabase, String> {
        if self.library_db.is_none() {
            let db = LibraryDatabase::open_read_only(&self.library_db_path)
                .map_err(|e| format!("{e:#}"))?;
            self.library_db = Some(db);
        }
        self.library_db.as_ref().ok_or_else(|| "library is not open".to_string())
    }

    /// 譜面を読む（読んだものは持っておく）。読めなければ `None`。
    pub fn chart(&mut self, sha256: &str, random: Option<&[i32]>) -> Option<Arc<PlayableChart>> {
        if self.cache.len() > CACHE_LIMIT * 2 {
            self.cache.clear();
        }
        self.load(sha256, random).ok()
    }

    fn load(
        &mut self,
        sha256: &str,
        random: Option<&[i32]>,
    ) -> Result<Arc<PlayableChart>, LoadFailure> {
        let key: ChartKey = (sha256.to_ascii_lowercase(), random.map(<[i32]>::to_vec));
        if let Some(known) = self.cache.get(&key) {
            // 読み込みに失敗したものは、ライブラリが変わったかもしれないので次も試す
            if known.is_ok() {
                return known.clone();
            }
        }
        let loaded = self.load_uncached(&key.0, random);
        self.cache.insert(key, loaded.clone());
        loaded
    }

    fn load_uncached(
        &mut self,
        sha256: &str,
        random: Option<&[i32]>,
    ) -> Result<Arc<PlayableChart>, LoadFailure> {
        let hash = hex_to_hash::<32>(sha256).map_err(|_| LoadFailure::Missing)?;
        let db = self.db().map_err(LoadFailure::Failed)?;
        let chart_id = db
            .chart_id_by_sha256(hash)
            .map_err(|e| LoadFailure::Failed(format!("{e:#}")))?
            .ok_or(LoadFailure::Missing)?;
        let random = match random {
            Some(choices) => {
                BmsRandomSource::Choices { random: choices.to_vec(), switches: Vec::new() }
            }
            None => BmsRandomSource::Seed(Some(0)),
        };
        // 書庫の曲も読めるよう、遊ぶときと同じ経路を使う。音源は読み込まない。
        let (_, _, import) = db
            .resolve_chart_source_for_play_with_verified_bytes(chart_id, random, false, None)
            .map_err(|e| LoadFailure::Failed(format!("{e:#}")))?;
        Ok(Arc::new(import.chart))
    }

    /// 今のセットに無い曲を捨てる。
    fn retain_for(&mut self, plan: &MixPlan) {
        let keep: Vec<ChartKey> =
            plan.tracks.iter().map(|t| (t.sha256.to_ascii_lowercase(), t.random.clone())).collect();
        self.cache.retain(|key, _| keep.contains(key));
        if self.cache.len() > CACHE_LIMIT {
            self.cache.clear();
        }
    }
}

fn analyze(loader: &mut ChartLoader, request: &AnalysisRequest) -> AnalysisResult {
    let plan = &request.plan;
    loader.retain_for(plan);
    let loaded: Vec<Result<Arc<PlayableChart>, LoadFailure>> =
        plan.tracks.iter().map(|t| loader.load(&t.sha256, t.random.as_deref())).collect();
    let sources: Vec<TrackSource<'_>> = loaded
        .iter()
        .map(|result| match result {
            Ok(chart) => TrackSource::Loaded(chart.as_ref()),
            Err(_) => TrackSource::Missing,
        })
        .collect();
    let review = bmz_nonstop::review(plan, &sources);
    let tracks = loaded
        .iter()
        .map(|result| match result {
            Ok(chart) => {
                TrackAnalysis::Ready(Arc::new(ChartOverview::build(chart, OVERVIEW_BIN_MS)))
            }
            Err(LoadFailure::Missing) => TrackAnalysis::Missing,
            Err(LoadFailure::Failed(message)) => TrackAnalysis::Failed(message.clone()),
        })
        .collect();
    AnalysisResult { generation: request.generation, tracks, review }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use bmz_chart::import::import_bms_chart_with_random_source;
    use bmz_core::lane::KeyMode;
    use bmz_nonstop::MixTrack;

    use super::*;
    use crate::storage::common::hash_to_hex;
    use crate::storage::library_db::ChartImportRecord;

    fn register(dir: &std::path::Path, name: &str, body: &str) -> (PathBuf, String) {
        let db_path = dir.join("library.db");
        let mut db = LibraryDatabase::open(&db_path).unwrap();
        crate::storage::migration::run_migrations(
            db.conn_mut(),
            crate::storage::migration::LIBRARY_MIGRATIONS,
        )
        .unwrap();
        let text = format!("#TITLE {name}\n#BPM 120\n#WAV01 a.wav\n{body}\n");
        let path = dir.join(format!("{name}.bms"));
        std::fs::write(&path, &text).unwrap();
        let imported = import_bms_chart_with_random_source(
            &path,
            BmsRandomSource::Choices { random: vec![], switches: vec![] },
            true,
        )
        .unwrap();
        db.upsert_chart_import(&ChartImportRecord {
            root_id: None,
            file_path: &path,
            file_size: text.len() as u64,
            modified_at: 1,
            scanned_at: 1,
            chart: &imported.chart,
        })
        .unwrap();
        (db_path, hash_to_hex(&imported.chart.identity.file_sha256))
    }

    fn plan_of(shas: &[&str], key_mode: KeyMode) -> MixPlan {
        let mut plan = MixPlan::new("t", key_mode);
        for sha in shas {
            plan.tracks.push(MixTrack::new(*sha));
        }
        plan.normalize_transitions();
        plan
    }

    fn key_mode_of(db_path: &std::path::Path, sha: &str) -> KeyMode {
        let db = LibraryDatabase::open_read_only(db_path).unwrap();
        let item = db.list_charts_by_sha256(hex_to_hash::<32>(sha).unwrap()).unwrap();
        KeyMode::from_str_opt(&item[0].mode).unwrap()
    }

    #[test]
    fn a_known_chart_gets_an_overview_and_a_missing_one_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let (db_path, sha) = register(dir.path(), "a", "#00111:0100\n#00113:01");
        let key_mode = key_mode_of(&db_path, &sha);
        let mut loader = ChartLoader::new(db_path);
        let plan = plan_of(&[&sha, &"cd".repeat(32)], key_mode);

        let result = analyze(&mut loader, &AnalysisRequest { generation: 7, plan });
        assert_eq!(result.generation, 7);
        assert!(matches!(result.tracks[0], TrackAnalysis::Ready(_)));
        assert!(matches!(result.tracks[1], TrackAnalysis::Missing));
        let overview = result.tracks[0].overview().unwrap();
        assert!(overview.total_notes() >= 1);
        // 持っていない曲はエラー、合成まで確かめ終えていない
        assert!(result.review.errors().any(|i| i.track == Some(1)));
        assert!(!result.review.can_start());
    }

    #[test]
    fn a_complete_set_is_checked_through_the_compiler() {
        let dir = tempfile::tempdir().unwrap();
        let (db_path, a) = register(dir.path(), "a", "#00111:0100\n#00113:01");
        let (_, b) = register(dir.path(), "b", "#00111:0100\n#00114:01");
        let key_mode = key_mode_of(&db_path, &a);
        let mut loader = ChartLoader::new(db_path);
        let mut plan = plan_of(&[&a, &b], key_mode);
        plan.transitions[0].kind = bmz_nonstop::TransitionType::Cut;
        let result = analyze(&mut loader, &AnalysisRequest { generation: 1, plan });
        assert!(result.review.complete, "{:?}", result.review.issues);
        assert!(result.review.can_start(), "{:?}", result.review.issues);
    }

    #[test]
    fn charts_are_cached_between_requests_and_dropped_when_leaving_the_set() {
        let dir = tempfile::tempdir().unwrap();
        let (db_path, sha) = register(dir.path(), "a", "#00111:0100\n#00113:01");
        let key_mode = key_mode_of(&db_path, &sha);
        let mut loader = ChartLoader::new(db_path.clone());
        let plan = plan_of(&[&sha], key_mode);
        analyze(&mut loader, &AnalysisRequest { generation: 1, plan: plan.clone() });
        assert_eq!(loader.cache.len(), 1);
        // ライブラリを消しても、持っている譜面で解析できる
        std::fs::remove_file(&db_path).ok();
        let again = analyze(&mut loader, &AnalysisRequest { generation: 2, plan });
        assert!(matches!(again.tracks[0], TrackAnalysis::Ready(_)));
        analyze(&mut loader, &AnalysisRequest { generation: 3, plan: plan_of(&[], key_mode) });
        assert!(loader.cache.is_empty());
    }

    #[test]
    fn the_worker_answers_with_the_generation_it_was_given_and_stops_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let (db_path, sha) = register(dir.path(), "a", "#00111:0100\n#00113:01");
        let key_mode = key_mode_of(&db_path, &sha);
        let woken = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&woken);
        let worker = AnalysisWorker::spawn(db_path, move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        worker.submit(AnalysisRequest { generation: 42, plan: plan_of(&[&sha], key_mode) });
        let mut result = None;
        for _ in 0..200 {
            result = worker.poll();
            if result.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let result = result.expect("the worker answered");
        assert_eq!(result.generation, 42);
        assert!(woken.load(Ordering::SeqCst) >= 1);
        drop(worker);
    }
}
