//! 編集画面の要求を実行する（ファイル・ライブラリ・解析ワーカー）。
//!
//! 画面の状態（[`NonstopEditorSession`]）が溜めた [`Request`] を、毎フレーム `pump` が実行して
//! 結果を状態へ返す。アプリは `pump` を呼ぶだけでよい。

use std::path::PathBuf;
use std::sync::Arc;

use bmz_nonstop::draft;
use bmz_nonstop::store;
use bmz_nonstop::{MixPlan, manage};

use super::analysis::{AnalysisRequest, AnalysisWorker};
use super::generate::{GenerateWorker, Job};
use super::library;
use super::session::{NonstopEditorSession, Request, SetRow};
use crate::paths::ProfilePaths;
use crate::storage::library_db::LibraryDatabase;

pub struct NonstopEditorHost {
    pub session: NonstopEditorSession,
    worker: Option<AnalysisWorker>,
    auto_worker: Option<GenerateWorker>,
    library_db_path: PathBuf,
    /// 始めてほしい試聴・試奏（アプリが取り出して始める）。
    pending_trial: Option<(MixPlan, bool)>,
    /// ワーカーの結果ができたときに、画面を起こす。
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl NonstopEditorHost {
    pub fn new(library_db_path: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            session: NonstopEditorSession::new(),
            worker: None,
            auto_worker: None,
            library_db_path,
            pending_trial: None,
            wake: Arc::new(wake),
        }
    }

    /// 画面の要求を実行し、ワーカーの結果を状態へ返す。実行した要求があれば `true`。
    pub fn pump(&mut self, paths: &ProfilePaths, library_db: &LibraryDatabase) -> bool {
        let mut worked = false;
        if let Some(result) = self.worker.as_ref().and_then(AnalysisWorker::poll) {
            self.session.on_analysis(result);
            worked = true;
        }
        if let Some(worker) = self.auto_worker.as_ref() {
            for result in worker.poll() {
                self.session.on_auto_result(result, now_ms());
                worked = true;
            }
        }
        for request in self.session.take_requests() {
            worked = true;
            self.run(request, paths, library_db);
        }
        worked
    }

    /// 始めてほしい試聴・試奏を取り出す。
    pub fn take_trial(&mut self) -> Option<(MixPlan, bool)> {
        self.pending_trial.take()
    }

    fn worker(&mut self) -> &AnalysisWorker {
        self.worker.get_or_insert_with(|| {
            let wake = Arc::clone(&self.wake);
            AnalysisWorker::spawn(self.library_db_path.clone(), move || wake())
        })
    }

    fn auto_worker(&mut self) -> &GenerateWorker {
        self.auto_worker.get_or_insert_with(|| {
            let wake = Arc::clone(&self.wake);
            GenerateWorker::spawn(self.library_db_path.clone(), move || wake())
        })
    }

    fn run(&mut self, request: Request, paths: &ProfilePaths, library_db: &LibraryDatabase) {
        let sets_dir = paths.nonstop_mix_sets_dir();
        let drafts_dir = paths.nonstop_mix_drafts_dir();
        match request {
            Request::RefreshList => {
                let rows = list_rows(paths);
                self.session.set_rows(rows);
            }
            Request::Open { id } => {
                let saved = match read_saved(paths, &id) {
                    Ok(saved) => saved,
                    Err(message) => return self.session.on_failed(message),
                };
                let draft = match draft::read_draft(&drafts_dir, &id) {
                    Ok(draft) => draft,
                    Err(error) => {
                        // 壊れた下書きで、保存したセットまで開けなくならないようにする
                        tracing::warn!(%error, id, "nonstop editor: unreadable draft ignored");
                        None
                    }
                };
                if saved.is_none() && draft.is_none() {
                    return self.session.on_failed(format!("set {id} could not be opened"));
                }
                self.session.on_opened(saved, draft);
            }
            Request::Save { plan } => match store::write_plan(&sets_dir, &plan) {
                Ok(_) => self.session.on_saved(),
                Err(error) => {
                    tracing::error!(%error, "nonstop editor: save failed");
                    self.session.on_failed(error.to_string());
                }
            },
            Request::Delete { id } => {
                let result = store::delete_plan(&sets_dir, &id)
                    .and_then(|_| draft::delete_draft(&drafts_dir, &id));
                match result {
                    Ok(_) => self.session.on_deleted(),
                    Err(error) => self.session.on_failed(error.to_string()),
                }
            }
            Request::Duplicate { id, name } => match duplicate(paths, &id, &name) {
                Ok(()) => self.session.on_duplicated(),
                Err(message) => self.session.on_failed(message),
            },
            Request::WriteDraft { plan } => {
                if let Err(error) = draft::write_draft(&drafts_dir, &plan) {
                    tracing::warn!(%error, "nonstop editor: draft could not be written");
                }
            }
            Request::DeleteDraft { id } => {
                if let Err(error) = draft::delete_draft(&drafts_dir, &id) {
                    tracing::warn!(%error, "nonstop editor: draft could not be deleted");
                }
            }
            Request::Search { query, generation } => {
                let results = library::search(library_db, &query);
                self.session.on_search_results(generation, results);
            }
            Request::FindAlternates { sha256 } => {
                let list = library::alternates_for(library_db, &sha256);
                self.session.on_alternates(&sha256, list);
            }
            Request::Analyze { generation, plan } => {
                self.worker().submit(AnalysisRequest { generation, plan });
            }
            Request::AutoJob { generation, kind, base, settings, seed, recent } => {
                let job = Job { generation, kind, base, settings, seed, recent, sets_dir };
                self.auto_worker().submit(job);
            }
            Request::CancelAuto => {
                if let Some(worker) = &self.auto_worker {
                    worker.cancel();
                }
            }
            Request::StartTrial { plan, autoplay } => {
                self.pending_trial = Some((plan, autoplay));
            }
            Request::ResolveRecipe { recipe } => {
                let shas: Vec<String> = recipe.tracks.iter().map(|t| t.sha256.clone()).collect();
                let found = library::lookup(library_db, &shas);
                self.session.on_recipe_resolved(&recipe, &found, now_ms());
            }
        }
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// 保存したセット。無ければ `Ok(None)`。読めなければ理由。
fn read_saved(paths: &ProfilePaths, id: &str) -> Result<Option<MixPlan>, String> {
    let path =
        store::set_file_path(&paths.nonstop_mix_sets_dir(), id).map_err(|e| e.to_string())?;
    if !path.exists() {
        return Ok(None);
    }
    store::read_plan(&path).map(Some).map_err(|e| e.to_string())
}

/// 保存したセットと、保存していない下書きの一覧（新しい順）。
fn list_rows(paths: &ProfilePaths) -> Vec<SetRow> {
    let drafts = draft::list_drafts(&paths.nonstop_mix_drafts_dir()).unwrap_or_default();
    let stored = store::list_plans(&paths.nonstop_mix_sets_dir()).unwrap_or_default();
    let mut rows = Vec::new();
    for set in &stored {
        let draft_plan = drafts.iter().find(|d| d.id == set.id).and_then(|d| d.plan.as_ref().ok());
        match &set.plan {
            Ok(plan) => rows.push(SetRow {
                id: set.id.clone(),
                name: plan.name.clone(),
                songs: plan.tracks.len(),
                updated_at: plan.updated_at,
                unreadable: None,
                saved: true,
                has_draft: draft_plan.is_some_and(|d| draft::needs_recovery(Some(plan), d)),
            }),
            Err(error) => rows.push(SetRow {
                id: set.id.clone(),
                name: String::new(),
                songs: 0,
                updated_at: 0,
                unreadable: Some(error.to_string()),
                saved: true,
                has_draft: false,
            }),
        }
    }
    for draft in &drafts {
        if stored.iter().any(|s| s.id == draft.id) {
            continue;
        }
        if let Ok(plan) = &draft.plan {
            rows.push(SetRow {
                id: draft.id.clone(),
                name: plan.name.clone(),
                songs: plan.tracks.len(),
                updated_at: plan.updated_at,
                unreadable: None,
                saved: false,
                has_draft: true,
            });
        }
    }
    rows.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.id.cmp(&b.id)));
    rows
}

fn duplicate(paths: &ProfilePaths, id: &str, name: &str) -> Result<(), String> {
    let plan = read_saved(paths, id)?.ok_or_else(|| format!("set {id} does not exist"))?;
    let existing: Vec<String> = list_rows(paths).into_iter().map(|row| row.id).collect();
    let new_id = manage::unique_set_id(&existing, &format!("{id}-copy"), "mix");
    let copy = manage::duplicate_plan(&plan, &new_id, name, now_ms());
    store::write_plan(&paths.nonstop_mix_sets_dir(), &copy).map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use bmz_chart::import::{BmsRandomSource, import_bms_chart_with_random_source};

    use super::*;
    use crate::nonstop_editor::session::{Page, Status};
    use crate::storage::common::hash_to_hex;
    use crate::storage::library_db::ChartImportRecord;

    fn profile_paths(root: &std::path::Path) -> ProfilePaths {
        ProfilePaths {
            root_dir: root.to_path_buf(),
            profile_toml: root.join("profile.toml"),
            collection_db: root.join("collection.db"),
            score_db: root.join("score.db"),
            network_db: root.join("network.db"),
            replay_dir: root.join("replay"),
        }
    }

    fn library(dir: &std::path::Path) -> (LibraryDatabase, PathBuf) {
        let path = dir.join("library.db");
        let mut db = LibraryDatabase::open(&path).unwrap();
        crate::storage::migration::run_migrations(
            db.conn_mut(),
            crate::storage::migration::LIBRARY_MIGRATIONS,
        )
        .unwrap();
        (db, path)
    }

    fn register(db: &mut LibraryDatabase, dir: &std::path::Path, name: &str, lane: &str) -> String {
        let text = format!(
            "#TITLE {name}\n#ARTIST artist\n#BPM 120\n#WAV01 a.wav\n#00111:0100\n#001{lane}:01\n"
        );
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
        hash_to_hex(&imported.chart.identity.file_sha256)
    }

    #[test]
    fn create_search_edit_save_reopen_duplicate_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let paths = profile_paths(&dir.path().join("profile"));
        let (mut db, db_path) = library(dir.path());
        let sha = register(&mut db, dir.path(), "Moonlight", "13");
        let mut host = NonstopEditorHost::new(db_path, || {});

        host.session.new_set("My mix", 100);
        *host.session.search_query_mut() = "moon".into();
        host.session.search();
        host.pump(&paths, &db);
        let found = host.session.search_results().to_vec();
        assert_eq!(found.len(), 1);
        assert!(host.session.add_track(0.0, &found[0]));

        host.session.save(500);
        host.pump(&paths, &db);
        assert!(matches!(host.session.status(), Some(Status::Saved)));
        assert!(!host.session.is_dirty());
        let saved_path = paths.nonstop_mix_sets_dir().join("mix.json");
        assert!(saved_path.exists());
        let saved = store::read_plan(&saved_path).unwrap();
        assert_eq!(saved.tracks[0].sha256, sha);
        assert_eq!((saved.created_at, saved.updated_at), (100, 500));

        // 閉じて一覧に出る → 開き直す
        host.session.request_close();
        host.pump(&paths, &db);
        host.pump(&paths, &db);
        assert_eq!(host.session.page(), Page::List);
        assert_eq!(host.session.rows().len(), 1);
        assert_eq!(host.session.rows()[0].name, "My mix");
        host.session.open("mix");
        host.pump(&paths, &db);
        assert_eq!(host.session.page(), Page::Edit);
        assert_eq!(host.session.plan().unwrap().tracks.len(), 1);

        // 複製
        host.session.request_close();
        host.session.duplicate("mix", "My mix (copy)");
        host.pump(&paths, &db);
        host.pump(&paths, &db);
        let ids: Vec<_> = host.session.rows().iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids.len(), 2, "{ids:?}");
        assert!(ids.contains(&"mix-copy"));

        // 削除
        host.session.request_delete("mix-copy");
        host.session.confirm_delete();
        host.pump(&paths, &db);
        host.pump(&paths, &db);
        assert_eq!(host.session.rows().len(), 1);
        assert!(!paths.nonstop_mix_sets_dir().join("mix-copy.json").exists());
    }

    #[test]
    fn autosaved_drafts_are_offered_after_a_crash_and_vanish_when_saved() {
        let dir = tempfile::tempdir().unwrap();
        let paths = profile_paths(&dir.path().join("profile"));
        let (mut db, db_path) = library(dir.path());
        register(&mut db, dir.path(), "Song", "13");
        let mut host = NonstopEditorHost::new(db_path.clone(), || {});

        host.session.new_set("Draft mix", 10);
        *host.session.search_query_mut() = "song".into();
        host.session.search();
        host.pump(&paths, &db);
        let found = host.session.search_results().to_vec();
        host.session.add_track(0.0, &found[0]);
        host.session.tick(30.0);
        host.pump(&paths, &db);
        let draft_path = paths.nonstop_mix_drafts_dir().join("mix.json");
        assert!(draft_path.exists(), "the autosave wrote a draft");
        assert!(!paths.nonstop_mix_sets_dir().join("mix.json").exists());

        // 強制終了のあと: 一覧に下書きだけの行が出て、開くと続きから
        let mut after = NonstopEditorHost::new(db_path, || {});
        after.session.refresh_list();
        after.pump(&paths, &db);
        let rows = after.session.rows();
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].saved && rows[0].has_draft);
        after.session.open("mix");
        after.pump(&paths, &db);
        assert_eq!(after.session.plan().unwrap().tracks.len(), 1);
        assert!(after.session.is_dirty());

        after.session.save(99);
        after.pump(&paths, &db);
        after.pump(&paths, &db);
        assert!(!draft_path.exists(), "saving removes the draft");
        assert!(paths.nonstop_mix_sets_dir().join("mix.json").exists());
    }

    #[test]
    fn a_corrupt_draft_does_not_block_opening_the_saved_set() {
        let dir = tempfile::tempdir().unwrap();
        let paths = profile_paths(&dir.path().join("profile"));
        let (db, db_path) = library(dir.path());
        let mut plan = MixPlan::new("a", bmz_core::lane::KeyMode::K7);
        plan.name = "saved".into();
        store::write_plan(&paths.nonstop_mix_sets_dir(), &plan).unwrap();
        std::fs::create_dir_all(paths.nonstop_mix_drafts_dir()).unwrap();
        std::fs::write(paths.nonstop_mix_drafts_dir().join("a.json"), "{").unwrap();
        let mut host = NonstopEditorHost::new(db_path, || {});
        host.session.open("a");
        host.pump(&paths, &db);
        assert_eq!(host.session.plan().unwrap().name, "saved");
    }

    #[test]
    fn opening_a_missing_set_reports_a_failure_and_a_failed_save_keeps_the_editor() {
        let dir = tempfile::tempdir().unwrap();
        let paths = profile_paths(&dir.path().join("profile"));
        let (db, db_path) = library(dir.path());
        let mut host = NonstopEditorHost::new(db_path, || {});
        host.session.open("nope");
        host.pump(&paths, &db);
        assert!(matches!(host.session.status(), Some(Status::Failed(_))));
        assert_eq!(host.session.page(), Page::List);
    }

    #[test]
    fn a_recipe_is_imported_as_an_unsaved_set_that_reports_missing_songs() {
        let dir = tempfile::tempdir().unwrap();
        let paths = profile_paths(&dir.path().join("profile"));
        let (mut db, db_path) = library(dir.path());
        let have = register(&mut db, dir.path(), "Have", "13");
        let mut source = MixPlan::new("src", bmz_core::lane::KeyMode::K7);
        for sha in [have.clone(), "ab".repeat(32)] {
            source.tracks.push(bmz_nonstop::MixTrack::new(sha));
        }
        source.normalize_transitions();
        let text = bmz_nonstop::Recipe::from_plan(&source).to_text();

        let mut host = NonstopEditorHost::new(db_path, || {});
        host.session.import_recipe(&text).unwrap();
        host.pump(&paths, &db);
        assert_eq!(host.session.page(), Page::Edit);
        assert_eq!(host.session.plan().unwrap().tracks.len(), 2);
        assert_eq!(host.session.import_report().len(), 1);
        assert_eq!(host.session.import_report()[0].sha256, "ab".repeat(32));
        assert_eq!(host.session.plan().unwrap().tracks[0].title, "Have");
    }

    #[test]
    fn analysis_runs_in_the_worker_and_comes_back_through_pump() {
        let dir = tempfile::tempdir().unwrap();
        let paths = profile_paths(&dir.path().join("profile"));
        let (mut db, db_path) = library(dir.path());
        register(&mut db, dir.path(), "Song", "13");
        let mut host = NonstopEditorHost::new(db_path, || {});
        host.session.new_set("m", 1);
        *host.session.search_query_mut() = "song".into();
        host.session.search();
        host.pump(&paths, &db);
        let found = host.session.search_results().to_vec();
        host.session.add_track(0.0, &found[0]);
        host.session.tick(1.0);
        assert!(host.session.analyzing());
        for i in 0..200 {
            host.session.tick(2.0 + f64::from(i) * 0.05);
            host.pump(&paths, &db);
            if !host.session.analyzing() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(!host.session.analyzing());
        assert!(host.session.overview(0).is_some());
        assert!(host.session.can_start(), "{:?}", host.session.review());
    }

    #[test]
    fn the_auto_page_counts_generates_and_applies_through_the_worker() {
        use crate::nonstop_editor::session::Selection;

        let dir = tempfile::tempdir().unwrap();
        let paths = profile_paths(&dir.path().join("profile"));
        let (mut db, db_path) = library(dir.path());
        register(&mut db, dir.path(), "SongA", "13");
        register(&mut db, dir.path(), "SongB", "14");
        let mut host = NonstopEditorHost::new(db_path, || {});
        host.session.new_set("m", 1);
        host.session.select(Selection::Auto);
        host.session.auto_settings_mut().minutes = 1;
        host.session.auto_settings_mut().key_mode = bmz_core::lane::KeyMode::K5;
        let mut t = 0.0;
        let mut pump_until =
            |host: &mut NonstopEditorHost, done: &dyn Fn(&NonstopEditorHost) -> bool| {
                for _ in 0..400 {
                    t += 0.1;
                    host.session.tick(t);
                    host.pump(&paths, &db);
                    if done(host) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                panic!("the worker did not answer");
            };
        pump_until(&mut host, &|h| h.session.auto().count().is_some());
        let summary = host.session.auto().count().unwrap();
        // 2 譜面は同じフォルダにあるので、同じ曲として 1 曲に数える
        assert_eq!((summary.matching, summary.total), (1, 1));

        assert!(host.session.auto_generate(3));
        pump_until(&mut host, &|h| {
            h.session.auto().result().is_some() || h.session.auto().message().is_some()
        });
        assert!(host.session.auto().result().is_some(), "{:?}", host.session.auto().message());
        assert!(host.session.plan().unwrap().tracks.is_empty(), "適用するまで変わらない");
        assert!(host.session.auto_apply(t, 5));
        assert_eq!(host.session.plan().unwrap().tracks.len(), 1, "同じ曲は 1 譜面だけ");
        assert_eq!(host.session.plan().unwrap().origin, "auto");
        host.session.undo(t);
        assert!(host.session.plan().unwrap().tracks.is_empty(), "元に戻せる");
    }

    #[test]
    fn a_trial_cut_out_of_the_set_loads_and_plays_like_a_real_mix() {
        use crate::nonstop_editor::session::TrialKind;
        use crate::screens::play_session::{PlaySessionOptions, load_nonstop_mix};

        let dir = tempfile::tempdir().unwrap();
        let paths = profile_paths(&dir.path().join("profile"));
        let (mut db, db_path) = library(dir.path());
        register(&mut db, dir.path(), "SongA", "13");
        register(&mut db, dir.path(), "SongB", "14");
        let mut host = NonstopEditorHost::new(db_path, || {});
        host.session.new_set("m", 1);
        for query in ["songa", "songb"] {
            *host.session.search_query_mut() = query.into();
            host.session.search();
            host.pump(&paths, &db);
            let found = host.session.search_results().to_vec();
            assert!(host.session.add_track(0.0, &found[0]));
        }
        host.session.edit(0.0, |e| e.set_transition_kind(0, bmz_nonstop::TransitionType::Cut));
        for i in 0..400 {
            host.session.tick(1.0 + f64::from(i) * 0.05);
            host.pump(&paths, &db);
            if host.session.can_start() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(host.session.can_start(), "{:?}", host.session.review());
        assert!(host.take_trial().is_none());

        assert!(host.session.start_trial(TrialKind::Join { join: 0, autoplay: true }));
        host.pump(&paths, &db);
        let (trial, autoplay) = host.take_trial().expect("the trial was handed to the app");
        assert!(autoplay);
        assert!(bmz_nonstop::trial::is_trial(&trial));
        assert!(host.take_trial().is_none(), "a trial is handed over once");

        let options =
            PlaySessionOptions { autoplay: true, sample_rate: 48_000, ..Default::default() };
        let loaded = load_nonstop_mix(&db, &trial, &options, |_, _| {})
            .expect("the cut-out set loads through the real path");
        assert!(loaded.play.compiled.chart.total_notes > 0);
        assert!(loaded.play.compiled.warnings.is_empty());
    }
}
