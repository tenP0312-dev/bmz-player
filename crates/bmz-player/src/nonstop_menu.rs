//! ノンストップミックスの保存済みセットの一覧（モード選択の「ノンストップミックス」）。
//!
//! 一覧を作るときに分かる範囲（セットの形、ライブラリに無い曲、鍵盤モードの違い）だけを調べる。
//! 譜面を読まないと分からない問題（ロングノーツが交代位置をまたぐなど）は、始めるときに
//! 理由つきで断る（`PlayPreloadSource::Nonstop`）。

use std::sync::Arc;

use bmz_nonstop::{MixPlan, MixRecord, MixTrack};

use crate::paths::ProfilePaths;
use crate::storage::library_db::LibraryDatabase;

/// 曲数がこれを超えるセットには、開始時に全曲を読み込むことの注意を出す。
pub const MANY_SONGS: usize = 12;

/// セットを遊べない理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NonstopProblem {
    /// ファイルを読めなかった（壊れている・新しすぎる版など）。
    Unreadable(String),
    /// セットの形が正しくない（`MixPlan::validate` のエラー）。
    Invalid(String),
    /// ライブラリに無い曲の数。
    MissingSongs(usize),
    /// セットの鍵盤モードと違う曲（1曲目の番号、0始まり）。
    KeyModeMismatch(usize),
}

/// 曲の1行分。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NonstopSongRow {
    pub title: String,
    pub artist: String,
    /// ライブラリにある。
    pub present: bool,
}

#[derive(Debug, Clone)]
pub struct NonstopSetEntry {
    /// 保存名（ファイル名）。
    pub id: String,
    pub name: String,
    /// 読めたセット。読めなかったときは `None`（`problems` に理由がある）。
    pub plan: Option<Arc<MixPlan>>,
    pub songs: Vec<NonstopSongRow>,
    /// 遊ぶ長さの目安（ms）。ライブラリの譜面の長さで見積もる。
    pub duration_ms: Option<u64>,
    pub problems: Vec<NonstopProblem>,
    /// 同じ内容で遊んだ自己ベスト。
    pub best: Option<MixRecord>,
    pub judge: Option<bmz_nonstop::JudgeRule>,
}

impl NonstopSetEntry {
    pub fn playable(&self) -> bool {
        self.problems.is_empty()
    }

    /// 曲数が多く、開始まで時間がかかる・メモリを多く使うセットか。
    pub fn is_large(&self) -> bool {
        self.songs.len() > MANY_SONGS
    }
}

/// 保存済みのセットを新しい順に並べる。読めないセットも、理由つきで残す。
pub fn scan_nonstop_sets(
    profile_paths: &ProfilePaths,
    library_db: &LibraryDatabase,
) -> Vec<NonstopSetEntry> {
    let stored = match bmz_nonstop::store::list_plans(&profile_paths.nonstop_mix_sets_dir()) {
        Ok(stored) => stored,
        Err(error) => {
            tracing::warn!(%error, "failed to list nonstop mix sets");
            return Vec::new();
        }
    };
    let records_dir = profile_paths.nonstop_mix_records_dir();
    stored
        .into_iter()
        .map(|set| match set.plan {
            Ok(plan) => inspect(set.id, plan, library_db, &records_dir),
            Err(error) => NonstopSetEntry {
                name: set.id.clone(),
                id: set.id,
                plan: None,
                songs: Vec::new(),
                duration_ms: None,
                problems: vec![NonstopProblem::Unreadable(error.to_string())],
                best: None,
                judge: None,
            },
        })
        .collect()
}

fn inspect(
    id: String,
    plan: MixPlan,
    library_db: &LibraryDatabase,
    records_dir: &std::path::Path,
) -> NonstopSetEntry {
    let mut problems = Vec::new();
    let shape: Vec<String> = plan
        .validate()
        .into_iter()
        .filter(bmz_nonstop::Issue::is_error)
        .map(|issue| issue.to_string())
        .collect();
    if !shape.is_empty() {
        problems.push(NonstopProblem::Invalid(shape.join("; ")));
    }

    let mut songs = Vec::with_capacity(plan.tracks.len());
    let mut chart_ends = Vec::with_capacity(plan.tracks.len());
    let mut missing = 0;
    let mut first_mismatch = None;
    for (index, track) in plan.tracks.iter().enumerate() {
        let (row, length_ms, mode) = lookup_track(library_db, track);
        if !row.present {
            missing += 1;
        } else if first_mismatch.is_none() && mode.is_some_and(|mode| mode != plan.key_mode) {
            first_mismatch = Some(index);
        }
        songs.push(row);
        chart_ends.push(length_ms.unwrap_or(0));
    }
    if missing > 0 {
        problems.push(NonstopProblem::MissingSongs(missing));
    }
    if let Some(index) = first_mismatch {
        problems.push(NonstopProblem::KeyModeMismatch(index));
    }

    let duration_ms = (missing == 0 && !plan.tracks.is_empty())
        .then(|| u64::try_from(plan.layout(&chart_ends).total_ms()).unwrap_or_default());
    let best = (!plan.tracks.is_empty())
        .then(|| bmz_nonstop::record::read_records(records_dir, &plan.identity_hash()).ok())
        .flatten()
        .and_then(|loaded| bmz_nonstop::record::best(&loaded.records).cloned());
    NonstopSetEntry {
        name: if plan.name.trim().is_empty() { id.clone() } else { plan.name.clone() },
        id,
        judge: Some(plan.judge),
        songs,
        duration_ms,
        problems,
        best,
        plan: Some(Arc::new(plan)),
    }
}

/// ライブラリで曲を探す。`(表示用の行, 長さ(ms), 鍵盤モードの表記)`。
fn lookup_track(
    library_db: &LibraryDatabase,
    track: &MixTrack,
) -> (NonstopSongRow, Option<i64>, Option<bmz_core::lane::KeyMode>) {
    let title = track.display_title();
    let missing = || {
        (
            NonstopSongRow { title: title.clone(), artist: track.artist.clone(), present: false },
            None,
            None,
        )
    };
    let Ok(sha256) = crate::storage::common::hex_to_hash::<32>(&track.sha256) else {
        return missing();
    };
    let Ok(Some(chart_id)) = library_db.chart_id_by_sha256(sha256) else {
        return missing();
    };
    match library_db.list_charts_by_ids(&[chart_id]) {
        Ok(mut charts) => match charts.pop() {
            Some(chart) => {
                let title = if chart.title.trim().is_empty() {
                    title.clone()
                } else if chart.subtitle.trim().is_empty() {
                    chart.title.clone()
                } else {
                    format!("{} {}", chart.title, chart.subtitle)
                };
                (
                    NonstopSongRow { title, artist: chart.artist.clone(), present: true },
                    Some(chart.length_ms.max(0)),
                    bmz_core::lane::KeyMode::from_str_opt(&chart.mode),
                )
            }
            None => missing(),
        },
        Err(_) => missing(),
    }
}

#[cfg(test)]
mod tests {
    use bmz_chart::import::{BmsRandomSource, import_bms_chart_with_random_source};
    use bmz_core::lane::KeyMode;

    use super::*;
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

    fn library(dir: &std::path::Path) -> LibraryDatabase {
        let mut db = LibraryDatabase::open(&dir.join("library.db")).unwrap();
        crate::storage::migration::run_migrations(
            db.conn_mut(),
            crate::storage::migration::LIBRARY_MIGRATIONS,
        )
        .unwrap();
        db
    }

    /// 5鍵として読まれる短い譜面を登録して、`sha256` の16進を返す。
    fn register(db: &mut LibraryDatabase, dir: &std::path::Path, name: &str, lane: &str) -> String {
        let text = format!(
            "#TITLE {name}\n#ARTIST artist\n#BPM 120\n#WAV01 a.wav\n#00111:0100\n#00112:0001\n#001{lane}:01\n"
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
        imported.chart.identity.file_sha256.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn save(paths: &ProfilePaths, id: &str, updated_at: i64, shas: &[&str], key_mode: KeyMode) {
        let mut plan = MixPlan::new(id, key_mode);
        plan.name = format!("set {id}");
        plan.updated_at = updated_at;
        for sha in shas {
            plan.tracks.push(MixTrack::new(*sha));
        }
        plan.normalize_transitions();
        bmz_nonstop::store::write_plan(&paths.nonstop_mix_sets_dir(), &plan).unwrap();
    }

    #[test]
    fn sets_are_listed_newest_first_with_their_playability() {
        let dir = tempfile::tempdir().unwrap();
        let paths = profile_paths(&dir.path().join("profile"));
        let mut db = library(dir.path());
        let a = register(&mut db, dir.path(), "a", "13");
        let b = register(&mut db, dir.path(), "b", "14");
        let key_mode = KeyMode::from_str_opt(
            &db.list_charts_by_ids(&[db
                .chart_id_by_sha256(crate::storage::common::hex_to_hash::<32>(&a).unwrap())
                .unwrap()
                .unwrap()])
                .unwrap()[0]
                .mode,
        )
        .unwrap();

        save(&paths, "good", 30, &[&a, &b], key_mode);
        save(&paths, "missing", 20, &[&a, &"cd".repeat(32)], key_mode);
        save(&paths, "wrongmode", 10, &[&a], KeyMode::K14);
        std::fs::write(paths.nonstop_mix_sets_dir().join("broken.json"), "{").unwrap();

        let sets = scan_nonstop_sets(&paths, &db);
        let ids: Vec<_> = sets.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["good", "missing", "wrongmode", "broken"]);

        assert!(sets[0].playable(), "{:?}", sets[0].problems);
        assert_eq!(sets[0].name, "set good");
        assert_eq!(sets[0].songs.len(), 2);
        assert!(sets[0].songs.iter().all(|song| song.present));
        assert!(sets[0].duration_ms.is_some());
        assert!(!sets[0].is_large());

        assert_eq!(sets[1].problems, vec![NonstopProblem::MissingSongs(1)]);
        assert!(!sets[1].songs[1].present);
        assert_eq!(sets[1].duration_ms, None);

        assert_eq!(sets[2].problems, vec![NonstopProblem::KeyModeMismatch(0)]);

        assert!(matches!(sets[3].problems.as_slice(), [NonstopProblem::Unreadable(_)]));
        assert!(sets[3].plan.is_none());
        assert!(!sets[3].playable());
    }

    #[test]
    fn a_set_with_a_bad_shape_or_no_songs_is_not_playable() {
        let dir = tempfile::tempdir().unwrap();
        let paths = profile_paths(&dir.path().join("profile"));
        let db = library(dir.path());
        let empty = MixPlan::new("empty", KeyMode::K7);
        bmz_nonstop::store::write_plan(&paths.nonstop_mix_sets_dir(), &empty).unwrap();
        let sets = scan_nonstop_sets(&paths, &db);
        assert!(matches!(sets[0].problems.as_slice(), [NonstopProblem::Invalid(_)]));
        assert!(scan_nonstop_sets(&profile_paths(&dir.path().join("none")), &db).is_empty());
    }

    #[test]
    fn a_set_with_many_songs_is_flagged_as_large() {
        let mut entry = NonstopSetEntry {
            id: "x".into(),
            name: "x".into(),
            plan: None,
            songs: Vec::new(),
            duration_ms: None,
            problems: Vec::new(),
            best: None,
            judge: None,
        };
        assert!(!entry.is_large());
        entry.songs =
            vec![
                NonstopSongRow { title: String::new(), artist: String::new(), present: true };
                MANY_SONGS + 1
            ];
        assert!(entry.is_large());
    }
}
