//! ライブラリから、編集画面が使う曲の情報を集める。

use std::collections::{HashMap, HashSet};

use bmz_core::lane::KeyMode;
use bmz_nonstop::ChartCandidate;

use crate::storage::common::{hash_to_hex, hex_to_hash};
use crate::storage::library_db::{ChartListItem, LibraryDatabase};

/// 曲の検索で返す最大数。
pub const SEARCH_LIMIT: u32 = 100;

pub fn candidate_from_item(item: &ChartListItem) -> Option<ChartCandidate> {
    Some(ChartCandidate {
        sha256: hash_to_hex(&item.sha256),
        md5: hash_to_hex(&item.md5),
        folder: item.folder_path.clone(),
        key_mode: KeyMode::from_str_opt(&item.mode)?,
        title: item.title.clone(),
        subtitle: item.subtitle.clone(),
        artist: item.artist.clone(),
        genre: item.genre.clone(),
        difficulty_name: item.difficulty_name.clone(),
        level: item.play_level.trim().parse().unwrap_or(0),
        bpm: item.initial_bpm,
        path: None,
    })
}

/// 同じ譜面が複数のフォルダにあるときは、最初の1つだけにする。
fn dedupe(items: &[ChartListItem]) -> Vec<ChartCandidate> {
    let mut seen = HashSet::new();
    items
        .iter()
        .filter_map(candidate_from_item)
        .filter(|candidate| seen.insert(candidate.sha256.clone()))
        .collect()
}

/// タイトル・アーティスト・ジャンルなどに `query` を含む譜面。空の検索は何も返さない。
pub fn search(library_db: &LibraryDatabase, query: &str) -> Vec<ChartCandidate> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    match library_db.search_charts_limited(query, SEARCH_LIMIT) {
        Ok(items) => dedupe(&items),
        Err(error) => {
            tracing::warn!(%error, "nonstop editor: song search failed");
            Vec::new()
        }
    }
}

/// `sha256` の曲と同じフォルダ・同じ鍵盤モードの、別の譜面。
pub fn alternates_for(library_db: &LibraryDatabase, sha256: &str) -> Vec<ChartCandidate> {
    let Ok(hash) = hex_to_hash::<32>(sha256) else {
        return Vec::new();
    };
    let Ok(copies) = library_db.list_charts_by_sha256(hash) else {
        return Vec::new();
    };
    let mut found: Vec<ChartCandidate> = Vec::new();
    for copy in &copies {
        let Some(current) = candidate_from_item(copy) else {
            continue;
        };
        let Ok(siblings) = library_db.list_charts_in_folder(&copy.folder_path) else {
            continue;
        };
        let all = dedupe(&siblings);
        for alt in bmz_nonstop::alternates(&current, &all) {
            if !found.iter().any(|known| known.sha256 == alt.sha256) {
                found.push(alt.clone());
            }
        }
    }
    found
}

/// ライブラリにある曲の情報（レシピの取り込みで、持っている曲を調べるのに使う）。
pub fn lookup(library_db: &LibraryDatabase, sha256s: &[String]) -> HashMap<String, ChartCandidate> {
    let mut found = HashMap::new();
    for sha in sha256s {
        let Ok(hash) = hex_to_hash::<32>(sha) else {
            continue;
        };
        let Ok(copies) = library_db.list_charts_by_sha256(hash) else {
            continue;
        };
        if let Some(candidate) = copies.iter().find_map(candidate_from_item) {
            found.insert(sha.to_ascii_lowercase(), candidate);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use bmz_chart::import::{BmsRandomSource, import_bms_chart_with_random_source};

    use super::*;
    use crate::storage::library_db::ChartImportRecord;

    fn library(dir: &std::path::Path) -> LibraryDatabase {
        let mut db = LibraryDatabase::open(&dir.join("library.db")).unwrap();
        crate::storage::migration::run_migrations(
            db.conn_mut(),
            crate::storage::migration::LIBRARY_MIGRATIONS,
        )
        .unwrap();
        db
    }

    /// 曲フォルダ `folder` に、タイトル `title`・`lane` のノーツの譜面を登録して、その `sha256` を返す。
    fn register(
        db: &mut LibraryDatabase,
        root: &std::path::Path,
        folder: &str,
        file: &str,
        title: &str,
        lane: &str,
    ) -> String {
        let dir = root.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        let text = format!(
            "#TITLE {title}\n#ARTIST artist\n#BPM 120\n#PLAYLEVEL 5\n#WAV01 a.wav\n#00111:0100\n#001{lane}:01\n"
        );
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

    #[test]
    fn search_finds_charts_by_text_and_returns_nothing_for_an_empty_query() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = library(dir.path());
        let sha = register(&mut db, dir.path(), "a", "n.bms", "Moonlight", "13");
        register(&mut db, dir.path(), "b", "n.bms", "Sunrise", "14");

        let found = search(&db, "moon");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].sha256, sha);
        assert_eq!(found[0].title, "Moonlight");
        assert_eq!(found[0].level, 5);
        assert!(search(&db, "  ").is_empty());
        assert!(search(&db, "no such song").is_empty());
    }

    #[test]
    fn alternates_are_the_other_charts_in_the_same_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = library(dir.path());
        let a = register(&mut db, dir.path(), "song", "normal.bms", "Song", "13");
        let b = register(&mut db, dir.path(), "song", "hyper.bms", "Song", "14");
        register(&mut db, dir.path(), "other", "x.bms", "Other", "15");

        let alts = alternates_for(&db, &a);
        assert_eq!(alts.iter().map(|c| c.sha256.as_str()).collect::<Vec<_>>(), [b.as_str()]);
        assert!(alternates_for(&db, &"ab".repeat(32)).is_empty());
        assert!(alternates_for(&db, "not-a-hash").is_empty());
    }

    #[test]
    fn lookup_returns_only_the_charts_the_library_has() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = library(dir.path());
        let a = register(&mut db, dir.path(), "a", "n.bms", "A", "13");
        let missing = "cd".repeat(32);
        let found = lookup(&db, &[a.clone(), missing.clone(), "bad".into()]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[&a].title, "A");
        assert!(!found.contains_key(&missing));
    }
}
