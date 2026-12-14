//! おまかせ生成のページの設定と、背景のワーカー。
//!
//! 重い仕事（ライブラリ全体から候補を作る・条件に合う曲数を数える・譜面を読んで生成する・全曲を
//! 別の差分に替える）はワーカーが受け持つ。要求は世代つきで、結果にも世代が付き、画面は古い世代の
//! 結果を使わない。ライブラリはワーカーが自分で開く（接続を共有しない）。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use bmz_chart::model::PlayableChart;
use bmz_core::lane::KeyMode;
use bmz_nonstop::difficulty::{self, LevelBound, LevelRange, Scale, TablePlaces};
use bmz_nonstop::genre::{GenreCondition, GenreFamily, Match};
use bmz_nonstop::song::SongSet;
use bmz_nonstop::{
    ChartProvider, Flow, GenerateError, GenerateRequest, GenerateScope, Generated, GenreStrictness,
    JoinSettings, MixPlan, PoolSong, ShiftDirection, Shifted, Usage, store,
};

use super::analysis::ChartLoader;
use crate::storage::common::hash_to_hex;
use crate::storage::library_db::{ChartListItem, LibraryDatabase};

/// 「最近作った案」として覚えておく案の数。
pub const RECENT_SETS: usize = 3;
pub const MIN_MINUTES: u32 = 1;
pub const MAX_MINUTES: u32 = 240;
/// 画面が選べる鍵盤モード。
pub const KEY_MODES: [KeyMode; 8] = [
    KeyMode::K7,
    KeyMode::K5,
    KeyMode::K14,
    KeyMode::K10,
    KeyMode::K9,
    KeyMode::K4,
    KeyMode::K6,
    KeyMode::K8,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoScope {
    Everything,
    OrderAndJoins,
    JoinsOnly,
    /// `range_from..=range_to`（0 始まり）の曲だけ入れ替える。
    Range,
}

/// 基準曲（最初の曲にする）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceSong {
    pub sha256: String,
    pub title: String,
}

/// おまかせ生成のページで決める条件。
#[derive(Debug, Clone, PartialEq)]
pub struct AutoSettings {
    pub scope: AutoScope,
    pub range_from: usize,
    pub range_to: usize,
    /// セットに曲が無いときの鍵盤モード（曲があるときはセットのもの）。
    pub key_mode: KeyMode,
    pub minutes: u32,
    pub families: Vec<GenreFamily>,
    pub genre_text: String,
    pub near_genres: bool,
    pub level_enabled: bool,
    pub level_low: LevelBound,
    pub level_high: LevelBound,
    pub flow: Flow,
    pub usage: Usage,
    pub blend_bars: u32,
    pub allow_blend: bool,
    pub allow_fade: bool,
    pub allow_cut: bool,
    pub reference: Option<ReferenceSong>,
    pub variety: f64,
}

impl Default for AutoSettings {
    fn default() -> Self {
        Self {
            scope: AutoScope::Everything,
            range_from: 0,
            range_to: 0,
            key_mode: KeyMode::K7,
            minutes: 20,
            families: Vec::new(),
            genre_text: String::new(),
            near_genres: false,
            level_enabled: false,
            level_low: LevelBound::new(Scale::Normal, 1),
            level_high: LevelBound::new(Scale::Normal, 12),
            flow: Flow::Flat,
            usage: Usage::Full,
            blend_bars: 8,
            allow_blend: true,
            allow_fade: true,
            allow_cut: true,
            reference: None,
            variety: 0.5,
        }
    }
}

impl AutoSettings {
    pub fn genre_condition(&self) -> GenreCondition {
        GenreCondition { families: self.families.clone(), free_text: self.genre_text.clone() }
    }

    pub fn level_range(&self) -> Option<LevelRange> {
        self.level_enabled.then(|| LevelRange::new(self.level_low, self.level_high))
    }

    pub fn strictness(&self) -> GenreStrictness {
        if self.near_genres { GenreStrictness::NearToo } else { GenreStrictness::SameOnly }
    }

    /// 生成の要求にする。`key_mode` はセットの鍵盤モード（曲が無いときは設定のもの）。
    pub fn to_request(
        &self,
        key_mode: KeyMode,
        seed: u64,
        recent: Vec<String>,
        saved: Vec<String>,
        reference: Option<PoolSong>,
    ) -> GenerateRequest {
        let scope = match self.scope {
            AutoScope::Everything => GenerateScope::Everything,
            AutoScope::OrderAndJoins => GenerateScope::OrderAndJoins,
            AutoScope::JoinsOnly => GenerateScope::JoinsOnly,
            AutoScope::Range => GenerateScope::Range {
                from: self.range_from.min(self.range_to),
                to: self.range_from.max(self.range_to),
            },
        };
        let mut request = GenerateRequest::new(
            scope,
            key_mode,
            i64::from(self.minutes.clamp(MIN_MINUTES, MAX_MINUTES)) * 60_000,
            seed,
        );
        request.genre = self.genre_condition();
        request.genre_strictness = self.strictness();
        request.level = self.level_range();
        request.flow = self.flow;
        request.join = JoinSettings {
            usage: self.usage,
            blend_bars: self.blend_bars.clamp(2, 32),
            allow_blend: self.allow_blend,
            allow_fade: self.allow_fade,
            allow_cut: self.allow_cut,
            ..JoinSettings::default()
        };
        request.reference = reference;
        request.variety = self.variety.clamp(0.0, 1.0);
        request.recent = recent;
        request.saved = saved;
        request
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CountSummary {
    /// 条件に合う曲（同じ曲は 1 つに数える）。
    pub matching: usize,
    /// 同じ鍵盤モードの曲の総数。
    pub total: usize,
}

/// 条件（鍵盤モード・ジャンル・レベル）に合う曲の数。
pub fn count_matches(
    pool: &[PoolSong],
    settings: &AutoSettings,
    key_mode: KeyMode,
) -> CountSummary {
    let genre = settings.genre_condition();
    let allow = if settings.near_genres { Match::Near } else { Match::Same };
    let range = settings.level_range();
    let (mut seen_all, mut seen_match) = (SongSet::new(), SongSet::new());
    let (mut total, mut matching) = (0, 0);
    for song in pool.iter().filter(|s| s.key_mode == key_mode) {
        let identity = song.identity();
        if seen_all.try_insert(&identity) {
            total += 1;
        }
        let fits = range.is_none_or(|r| r.contains(song.difficulty))
            && genre.classify(&song.genre) <= allow;
        if fits && seen_match.try_insert(&identity) {
            matching += 1;
        }
    }
    CountSummary { matching, total }
}

// ---- 候補の作成 ----

/// ライブラリの譜面から候補を作る。同じ譜面が複数のフォルダにあるときは 1 つにする。
/// 使えない譜面（鍵盤モード不明・ノーツなし・`#RANDOM` あり）は入れない。
pub fn pool_from_items(items: &[ChartListItem], places: &TablePlaces) -> Vec<PoolSong> {
    let mut seen = HashSet::new();
    items
        .iter()
        .filter(|item| item.total_notes > 0 && !item.has_bms_random)
        .filter_map(|item| {
            let key_mode = KeyMode::from_str_opt(&item.mode)?;
            let sha256 = hash_to_hex(&item.sha256);
            let md5 = hash_to_hex(&item.md5);
            if !seen.insert(sha256.clone()) {
                return None;
            }
            let play_level = item.play_level.trim().parse().unwrap_or(0);
            let axis = places.lookup(&sha256, &md5);
            let resolved =
                difficulty::resolve_from_stats(axis, item.total_notes, item.length_ms, play_level);
            Some(PoolSong {
                sha256,
                md5,
                title: item.title.clone(),
                subtitle: item.subtitle.clone(),
                artist: item.artist.clone(),
                genre: item.genre.clone(),
                path: None,
                folder: item.folder_path.clone(),
                key_mode,
                bpm: item.initial_bpm,
                length_ms: item.length_ms,
                play_level,
                difficulty: resolved.axis,
            })
        })
        .collect()
}

/// 読み込んでいる難易度表（☆/★ の表）から、譜面の軸の位置を集める。
pub fn table_places(db: &LibraryDatabase) -> TablePlaces {
    let mut places = TablePlaces::new();
    let Ok(tables) = db.list_difficulty_tables() else {
        return places;
    };
    for table in tables {
        let Ok(entries) = db.list_table_entries_with_chart(&table.source_url) else {
            continue;
        };
        for entry in &entries {
            places.add_folder(
                &entry.level,
                &table.symbol,
                [entry.sha256.as_str(), entry.md5.as_str()],
            );
        }
    }
    places
}

pub fn build_pool(db: &LibraryDatabase) -> Result<Vec<PoolSong>, String> {
    let items = db.list_all_charts().map_err(|e| format!("{e:#}"))?;
    Ok(pool_from_items(&items, &table_places(db)))
}

/// 保存済みセットの譜面（直近の案と同じく、少し選ばれにくくする）。
pub fn saved_shas(sets_dir: &Path) -> Vec<String> {
    let Ok(sets) = store::list_plans(sets_dir) else {
        return Vec::new();
    };
    sets.iter()
        .filter_map(|s| s.plan.as_ref().ok())
        .flat_map(|p| p.tracks.iter().map(|t| t.sha256.clone()))
        .collect()
}

// ---- ワーカー ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Generate,
    Count,
    Shift(ShiftDirection),
}

#[derive(Debug, Clone)]
pub struct Job {
    pub generation: u64,
    pub kind: JobKind,
    pub base: MixPlan,
    pub settings: AutoSettings,
    pub seed: u64,
    pub recent: Vec<String>,
    pub sets_dir: PathBuf,
}

#[derive(Debug, Clone)]
pub enum Output {
    Generated(Box<Result<Generated, GenerateError>>),
    Counted(CountSummary),
    Shifted(Box<Shifted>),
    /// ライブラリを開けないなど（開発者向けの英語）。
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct JobResult {
    pub generation: u64,
    pub kind: JobKind,
    pub output: Output,
}

pub struct GenerateWorker {
    jobs: Option<Sender<Job>>,
    results: Receiver<JobResult>,
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl GenerateWorker {
    pub fn spawn(library_db_path: PathBuf, on_result: impl Fn() + Send + 'static) -> Self {
        let (job_tx, job_rx) = channel::<Job>();
        let (result_tx, result_rx) = channel::<JobResult>();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let thread = std::thread::Builder::new()
            .name("nonstop-editor-generate".into())
            .spawn(move || {
                let mut state = WorkerState::new(library_db_path, worker_cancel);
                while let Ok(first) = job_rx.recv() {
                    // 溜まった要求は、種類ごとに最新のものだけを処理する（生成・替えは数えるより先）
                    let mut pending = vec![first];
                    while let Ok(next) = job_rx.try_recv() {
                        pending.push(next);
                    }
                    for job in latest_per_kind(pending) {
                        let result = state.run(&job);
                        if result_tx.send(result).is_err() {
                            return;
                        }
                        on_result();
                    }
                }
            })
            .ok();
        Self { jobs: Some(job_tx), results: result_rx, cancel, thread }
    }

    pub fn submit(&self, job: Job) {
        if let Some(tx) = &self.jobs {
            let _ = tx.send(job);
        }
    }

    /// 動いている生成を止める（結果は `Cancelled` で返る）。
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn poll(&self) -> Vec<JobResult> {
        self.results.try_iter().collect()
    }
}

impl Drop for GenerateWorker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn latest_per_kind(jobs: Vec<Job>) -> Vec<Job> {
    let mut generate = None;
    let mut shift = None;
    let mut count = None;
    for job in jobs {
        match job.kind {
            JobKind::Generate => generate = Some(job),
            JobKind::Shift(_) => shift = Some(job),
            JobKind::Count => count = Some(job),
        }
    }
    [generate, shift, count].into_iter().flatten().collect()
}

#[derive(PartialEq, Eq, Clone, Copy)]
struct Stamp(Option<(std::time::SystemTime, u64)>, Option<(std::time::SystemTime, u64)>);

fn stamp_of(path: &Path) -> Stamp {
    let one =
        |p: &Path| std::fs::metadata(p).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    Stamp(one(path), one(Path::new(&wal)))
}

struct WorkerState {
    library_db_path: PathBuf,
    loader: ChartLoader,
    pool: Option<(Stamp, Arc<Vec<PoolSong>>)>,
    cancel: Arc<AtomicBool>,
}

impl WorkerState {
    fn new(library_db_path: PathBuf, cancel: Arc<AtomicBool>) -> Self {
        Self {
            loader: ChartLoader::new(library_db_path.clone()),
            library_db_path,
            pool: None,
            cancel,
        }
    }

    /// 候補。ライブラリのファイルが変わったときだけ作り直す。
    fn pool(&mut self) -> Result<Arc<Vec<PoolSong>>, String> {
        let stamp = stamp_of(&self.library_db_path);
        if let Some((known, pool)) = &self.pool
            && *known == stamp
        {
            return Ok(Arc::clone(pool));
        }
        let db =
            LibraryDatabase::open_read_only(&self.library_db_path).map_err(|e| format!("{e:#}"))?;
        let pool = Arc::new(build_pool(&db)?);
        self.pool = Some((stamp, Arc::clone(&pool)));
        Ok(pool)
    }

    fn run(&mut self, job: &Job) -> JobResult {
        if matches!(job.kind, JobKind::Generate | JobKind::Shift(_)) {
            self.cancel.store(false, Ordering::Relaxed);
        }
        let output = match self.pool() {
            Err(message) => Output::Failed(message),
            Ok(pool) => match job.kind {
                JobKind::Count => {
                    let key_mode = effective_key_mode(&job.base, &job.settings);
                    Output::Counted(count_matches(&pool, &job.settings, key_mode))
                }
                JobKind::Generate => Output::Generated(Box::new(self.generate(job, &pool))),
                JobKind::Shift(direction) => {
                    Output::Shifted(Box::new(shift(&job.base, direction, &pool)))
                }
            },
        };
        JobResult { generation: job.generation, kind: job.kind, output }
    }

    fn generate(&mut self, job: &Job, pool: &[PoolSong]) -> Result<Generated, GenerateError> {
        let key_mode = effective_key_mode(&job.base, &job.settings);
        let reference =
            job.settings.reference.as_ref().and_then(|r| {
                pool.iter().find(|p| p.sha256.eq_ignore_ascii_case(&r.sha256)).cloned()
            });
        let request = job.settings.to_request(
            key_mode,
            job.seed,
            job.recent.clone(),
            saved_shas(&job.sets_dir),
            reference,
        );
        let randoms: HashMap<String, Vec<i32>> = job
            .base
            .tracks
            .iter()
            .filter_map(|t| t.random.clone().map(|r| (t.sha256.to_ascii_lowercase(), r)))
            .collect();
        let provider = LoaderProvider { loader: RefCell::new(&mut self.loader), randoms };
        bmz_nonstop::generate(&job.base, &request, pool, &provider, &self.cancel)
    }
}

fn effective_key_mode(base: &MixPlan, settings: &AutoSettings) -> KeyMode {
    if base.tracks.is_empty() { settings.key_mode } else { base.key_mode }
}

struct LoaderProvider<'a> {
    loader: RefCell<&'a mut ChartLoader>,
    randoms: HashMap<String, Vec<i32>>,
}

impl ChartProvider for LoaderProvider<'_> {
    fn chart(&self, sha256: &str) -> Option<Arc<PlayableChart>> {
        let random = self.randoms.get(&sha256.to_ascii_lowercase());
        self.loader.borrow_mut().chart(sha256, random.map(Vec::as_slice))
    }
}

/// 全曲を一段易しい / 難しい差分に替える（同じフォルダ・同じ鍵盤モードの譜面から選ぶ）。
pub fn shift(plan: &MixPlan, direction: ShiftDirection, pool: &[PoolSong]) -> Shifted {
    let siblings: Vec<Vec<PoolSong>> = plan
        .tracks
        .iter()
        .map(|track| {
            let Some(own) = pool.iter().find(|p| p.sha256.eq_ignore_ascii_case(&track.sha256))
            else {
                return Vec::new();
            };
            pool.iter()
                .filter(|p| p.folder == own.folder && p.key_mode == own.key_mode)
                .cloned()
                .collect()
        })
        .collect();
    bmz_nonstop::shift_difficulty(plan, direction, &siblings)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use bmz_chart::import::{BmsRandomSource, import_bms_chart_with_random_source};
    use bmz_nonstop::{LevelBound, ShiftDirection as Direction};

    use super::*;
    use crate::storage::library_db::ChartImportRecord;

    fn open_db(dir: &Path) -> LibraryDatabase {
        let mut db = LibraryDatabase::open(&dir.join("library.db")).unwrap();
        crate::storage::migration::run_migrations(
            db.conn_mut(),
            crate::storage::migration::LIBRARY_MIGRATIONS,
        )
        .unwrap();
        db
    }

    /// `measures` 小節（120BPM で 1 小節 2 秒）、毎小節 4 ノーツの譜面を登録する。
    fn register(
        db: &mut LibraryDatabase,
        root: &Path,
        folder: &str,
        file: &str,
        title: &str,
        genre: &str,
        level: i32,
        measures: u32,
        lane: &str,
        pattern: &str,
    ) -> String {
        let dir = root.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        let mut text = format!(
            "#TITLE {title}\n#ARTIST artist {folder}\n#GENRE {genre}\n#BPM 120\n#PLAYLEVEL {level}\n#WAV01 a.wav\n#00111:0100\n#00118:01\n#00119:01\n"
        );
        for m in 1..=measures {
            text.push_str(&format!("#{m:03}1{lane}:{pattern}\n"));
        }
        let path = dir.join(file);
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
        hash_to_hex(&imported.chart.identity.file_sha256)
    }

    fn library(dir: &Path) -> (PathBuf, Vec<String>) {
        let mut db = open_db(dir);
        let shas = vec![
            register(&mut db, dir, "s1", "a.bms", "Alpha", "Trance", 5, 16, "3", "01010101"),
            register(&mut db, dir, "s2", "a.bms", "Bravo", "Trance", 5, 16, "4", "01010101"),
            register(&mut db, dir, "s3", "a.bms", "Charlie", "Trance", 5, 16, "5", "01010101"),
            register(
                &mut db,
                dir,
                "s4",
                "a.bms",
                "Delta",
                "Classical Piano",
                5,
                16,
                "6",
                "01010101",
            ),
            // Alpha の別の差分（同じフォルダ）
            register(
                &mut db,
                dir,
                "s1",
                "b.bms",
                "Alpha",
                "Trance",
                9,
                16,
                "1",
                "0101010101010101",
            ),
        ];
        (dir.join("library.db"), shas)
    }

    #[test]
    fn the_pool_has_one_entry_per_chart_with_folder_genre_and_an_estimated_axis() {
        let dir = tempfile::tempdir().unwrap();
        let (path, shas) = library(dir.path());
        let db = LibraryDatabase::open_read_only(&path).unwrap();
        let pool = build_pool(&db).unwrap();
        assert_eq!(pool.len(), 5);
        let alpha = pool.iter().find(|p| p.sha256 == shas[0]).unwrap();
        assert_eq!(
            (alpha.title.as_str(), alpha.genre.as_str(), alpha.key_mode),
            ("Alpha", "Trance", KeyMode::K7)
        );
        assert!(alpha.folder.ends_with("s1"), "{}", alpha.folder);
        assert!(alpha.length_ms > 30_000);
        // 同じフォルダの 2 譜面は同じ曲として数える
        let summary = count_matches(&pool, &AutoSettings::default(), KeyMode::K7);
        assert_eq!((summary.matching, summary.total), (4, 4));
    }

    #[test]
    fn counting_follows_genre_strictness_and_level() {
        let dir = tempfile::tempdir().unwrap();
        let (path, _) = library(dir.path());
        let pool = build_pool(&LibraryDatabase::open_read_only(&path).unwrap()).unwrap();
        let mut settings =
            AutoSettings { families: vec![GenreFamily::Trance], ..AutoSettings::default() };
        assert_eq!(count_matches(&pool, &settings, KeyMode::K7).matching, 3);
        settings.families = vec![GenreFamily::Classical];
        assert_eq!(count_matches(&pool, &settings, KeyMode::K7).matching, 1);
        settings.families = vec![GenreFamily::Hardcore];
        assert_eq!(count_matches(&pool, &settings, KeyMode::K7).matching, 0);
        settings.near_genres = true;
        assert_eq!(count_matches(&pool, &settings, KeyMode::K7).matching, 3, "同じダンス系は近い");
        settings.families = vec![GenreFamily::Rock];
        assert_eq!(
            count_matches(&pool, &settings, KeyMode::K7).matching,
            0,
            "ダンス系はバンド系に近くない"
        );
        // 別の鍵盤モードの曲は数えない
        assert_eq!(count_matches(&pool, &settings, KeyMode::K14).total, 0);
        // レベルを絞る（どの曲も ☆ 6 前後より上ではない）
        let settings = AutoSettings {
            level_enabled: true,
            level_low: LevelBound::new(Scale::Insane, 10),
            level_high: LevelBound::new(Scale::Insane, 12),
            ..AutoSettings::default()
        };
        assert_eq!(count_matches(&pool, &settings, KeyMode::K7).matching, 0);
    }

    #[test]
    fn the_request_follows_the_settings_and_keeps_the_range_in_order() {
        let settings = AutoSettings {
            scope: AutoScope::Range,
            range_from: 4,
            range_to: 2,
            minutes: 9999,
            blend_bars: 1,
            near_genres: true,
            variety: 7.0,
            allow_cut: false,
            ..AutoSettings::default()
        };
        let request =
            settings.to_request(KeyMode::K14, 5, vec!["r".into()], vec!["s".into()], None);
        assert_eq!(request.scope, GenerateScope::Range { from: 2, to: 4 });
        assert_eq!(request.target_ms, 240 * 60_000);
        assert_eq!(request.join.blend_bars, 2);
        assert_eq!(request.genre_strictness, GenreStrictness::NearToo);
        assert_eq!(request.variety, 1.0);
        assert!(!request.join.allow_cut);
        assert_eq!((request.key_mode, request.seed), (KeyMode::K14, 5));
        assert_eq!((request.recent.len(), request.saved.len()), (1, 1));
    }

    #[test]
    fn queued_jobs_keep_only_the_latest_of_each_kind() {
        let job = |generation, kind| Job {
            generation,
            kind,
            base: MixPlan::new("x", KeyMode::K7),
            settings: AutoSettings::default(),
            seed: 0,
            recent: Vec::new(),
            sets_dir: PathBuf::new(),
        };
        let kept = latest_per_kind(vec![
            job(1, JobKind::Count),
            job(2, JobKind::Generate),
            job(3, JobKind::Count),
            job(4, JobKind::Generate),
        ]);
        assert_eq!(
            kept.iter().map(|j| (j.generation, j.kind)).collect::<Vec<_>>(),
            [(4, JobKind::Generate), (3, JobKind::Count)]
        );
    }

    fn wait(worker: &GenerateWorker, count: usize) -> Vec<JobResult> {
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut got = Vec::new();
        while got.len() < count && Instant::now() < deadline {
            got.extend(worker.poll());
            std::thread::sleep(Duration::from_millis(20));
        }
        got
    }

    #[test]
    fn the_worker_counts_generates_from_the_real_library_and_shifts() {
        let dir = tempfile::tempdir().unwrap();
        let (path, shas) = library(dir.path());
        let worker = GenerateWorker::spawn(path, || {});
        let sets_dir = dir.path().join("sets");
        let base = MixPlan::new("auto", KeyMode::K7);
        let settings = AutoSettings {
            minutes: 1,
            families: vec![GenreFamily::Trance],
            ..AutoSettings::default()
        };
        let job = |generation, kind, base: &MixPlan| Job {
            generation,
            kind,
            base: base.clone(),
            settings: settings.clone(),
            seed: 11,
            recent: Vec::new(),
            sets_dir: sets_dir.clone(),
        };
        worker.submit(job(1, JobKind::Count, &base));
        let counted = wait(&worker, 1);
        assert!(
            matches!(counted[0].output, Output::Counted(CountSummary { matching: 3, total: 4 })),
            "{:?}",
            counted[0].output
        );

        worker.submit(job(2, JobKind::Generate, &base));
        let generated = wait(&worker, 1).remove(0);
        let Output::Generated(result) = generated.output else { panic!("{:?}", generated.output) };
        let generated = (*result).unwrap();
        assert!(generated.plan.tracks.len() >= 2, "{:?}", generated.plan.tracks.len());
        assert_eq!(generated.plan.origin, "auto");
        assert!(!generated.makes_new_set);
        for track in &generated.plan.tracks {
            assert!(shas.contains(&track.sha256));
            assert_eq!(track.genre, "Trance", "同じジャンルだけ");
        }
        // 同じフォルダの 2 譜面（Alpha）は 1 つだけ
        let alphas = generated.plan.tracks.iter().filter(|t| t.title == "Alpha").count();
        assert!(alphas <= 1);

        // 全曲を一段難しい差分へ（Alpha の ☆5 → 難しい方）
        let mut plan = MixPlan::new("auto", KeyMode::K7);
        let pool =
            build_pool(&LibraryDatabase::open_read_only(&dir.path().join("library.db")).unwrap())
                .unwrap();
        plan.tracks.push(pool.iter().find(|p| p.sha256 == shas[0]).unwrap().to_track());
        plan.normalize_transitions();
        worker.submit(job(3, JobKind::Shift(Direction::Harder), &plan));
        let shifted = wait(&worker, 1).remove(0);
        let Output::Shifted(shifted) = shifted.output else { panic!("{:?}", shifted.output) };
        assert_eq!((shifted.changed, shifted.unchanged), (1, 0));
        assert_eq!(shifted.plan.tracks[0].sha256, shas[4]);
    }

    #[test]
    fn a_missing_library_is_reported_not_panicked() {
        let dir = tempfile::tempdir().unwrap();
        let worker = GenerateWorker::spawn(dir.path().join("missing.db"), || {});
        worker.submit(Job {
            generation: 1,
            kind: JobKind::Count,
            base: MixPlan::new("x", KeyMode::K7),
            settings: AutoSettings::default(),
            seed: 0,
            recent: Vec::new(),
            sets_dir: dir.path().to_path_buf(),
        });
        let result = wait(&worker, 1).remove(0);
        assert!(matches!(result.output, Output::Failed(_)), "{:?}", result.output);
    }
}
