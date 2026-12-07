//! 判定プラグインのプレイの記録先（Issue #90）。
//!
//! ```text
//! profiles/<profile_id>/
//!   score.db                      内蔵ルール（IR 向き）。プラグインのプレイは何も書かない
//!   judges/<plugin_id>/score.db   プラグインごとに 1 つ。スキーマは score.db と同じ
//!   judges/<plugin_id>/replay/    そのリプレイ
//! ```
//!
//! 記録をまとめる単位は `plugin_id + rule_revision`。`rule_revision` が変わったら、古い
//! DB を `score.rev<N>.db` に移して新しい DB を始める（消さない）。

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use bmz_gameplay::plugin_rule::PluginRule;
use rusqlite::{Connection, OptionalExtension, params};

use super::score_db::ScoreDatabase;
use crate::paths::ProfilePaths;

pub const JUDGES_DIR: &str = "judges";
/// 成績の行の `gauge_option` に、選んだゲージの種類の `id` を残すときの接頭辞（例：`plugin-kind:12`）。
pub const GAUGE_KIND_OPTION_PREFIX: &str = "plugin-kind:";
const SCORE_DB_FILE: &str = "score.db";
const REPLAY_DIR: &str = "replay";

/// DB の `meta` 表に残す、プラグインの印。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginRecordMeta {
    pub plugin_id: String,
    /// ABI v0 には版の項目が `rule_revision` しか無いので、同じ値を入れる。
    pub plugin_version: u32,
    pub rule_revision: u32,
    pub wasm_sha256: String,
    pub abi_version: u32,
    /// このプレイで使ったゲージの種類の `id`（プラグインが種類を宣言しているときだけ。Issue #145）。
    pub gauge_kind: Option<u16>,
}

impl PluginRecordMeta {
    /// 成績の行の `gauge_option` に残す文字列（種類を宣言していないプラグインは空）。
    pub fn gauge_option(&self) -> String {
        self.gauge_kind.map(|id| format!("{GAUGE_KIND_OPTION_PREFIX}{id}")).unwrap_or_default()
    }

    pub fn from_rule(rule: &PluginRule) -> Self {
        Self {
            plugin_id: rule.id().to_string(),
            plugin_version: rule.rule_revision(),
            rule_revision: rule.rule_revision(),
            wasm_sha256: rule.wasm_sha256().to_string(),
            abi_version: bmz_judge_plugin::ABI_VERSION as u32,
            gauge_kind: rule.selected_gauge_kind().map(|k| k.id),
        }
    }
}

/// 開いたプラグインの記録先。`paths` は `store_play_result` にそのまま渡せる
/// （`root_dir` がプラグインのフォルダ、`replay_dir` がそのリプレイ）。
pub struct PluginRecordStore {
    pub db: ScoreDatabase,
    pub paths: ProfilePaths,
}

/// `profiles/<profile_id>/judges/<plugin_id>`。
pub fn plugin_record_dir(profile_paths: &ProfilePaths, plugin_id: &str) -> Result<PathBuf> {
    crate::judge_plugins::validate_plugin_id(plugin_id)?;
    Ok(profile_paths.root_dir.join(JUDGES_DIR).join(plugin_id))
}

/// 選曲画面が読む `judges/<plugin_id>/score.db`。まだ無いときは、中身が空の DB を作る
/// （作った直後に止まって meta だけ無い空の DB は、記録の保存でそのまま使える）。
pub fn plugin_score_db_for_view(profile_paths: &ProfilePaths, plugin_id: &str) -> Result<PathBuf> {
    let root = plugin_record_dir(profile_paths, plugin_id)?;
    let score_db = root.join(SCORE_DB_FILE);
    if !score_db.exists() {
        std::fs::create_dir_all(&root)
            .with_context(|| format!("failed to create {}", root.display()))?;
        super::migration::migrate_score_db(&score_db)?;
    }
    Ok(score_db)
}

/// プラグインの記録先を開く（無ければ作る）。`played_at` は初めて見た `.wasm` の記録に使う。
pub fn open_plugin_record_store(
    profile_paths: &ProfilePaths,
    meta: &PluginRecordMeta,
    played_at: i64,
) -> Result<PluginRecordStore> {
    let root = plugin_record_dir(profile_paths, &meta.plugin_id)?;
    let replay_dir = root.join(REPLAY_DIR);
    std::fs::create_dir_all(&replay_dir)
        .with_context(|| format!("failed to create {}", replay_dir.display()))?;
    let score_db = root.join(SCORE_DB_FILE);

    archive_if_revision_changed(&root, &score_db, meta.rule_revision)?;
    super::migration::migrate_score_db(&score_db)?;
    let db = ScoreDatabase::open(&score_db)?;
    write_meta(db.conn(), meta, played_at)?;
    Ok(PluginRecordStore {
        db,
        paths: ProfilePaths {
            root_dir: root.clone(),
            profile_toml: profile_paths.profile_toml.clone(),
            collection_db: profile_paths.collection_db.clone(),
            score_db,
            network_db: profile_paths.network_db.clone(),
            replay_dir,
        },
    })
}

fn read_meta(conn: &Connection, key: &str) -> Result<Option<String>> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get(0))
        .optional()
        .map_err(Into::into)
}

/// 記録した `rule_revision` が今と違う DB は、`score.rev<N>.db` に移す。
fn archive_if_revision_changed(root: &Path, score_db: &Path, revision: u32) -> Result<()> {
    if !score_db.exists() {
        return Ok(());
    }
    let conn = Connection::open_with_flags(
        score_db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let recorded =
        read_meta(&conn, "rule_revision").ok().flatten().and_then(|v| v.parse::<u32>().ok());
    match recorded {
        Some(recorded) if recorded == revision => return Ok(()),
        // meta が無い DB は、この仕組みで作ったものではない。記録があれば触らず止める
        // （作った直後に止まって meta だけ無い空の DB は、そのまま使う）。
        None => {
            let rows: Option<i64> =
                conn.query_row("SELECT COUNT(*) FROM score_history", [], |row| row.get(0)).ok();
            if rows == Some(0) {
                return Ok(());
            }
            bail!("{} has no judge plugin meta; refusing to use it", score_db.display())
        }
        Some(_) => {}
    }
    drop(conn);
    let recorded = recorded.unwrap_or_default();
    let mut target = root.join(format!("score.rev{recorded}.db"));
    let mut n = 1;
    while target.exists() {
        target = root.join(format!("score.rev{recorded}.{n}.db"));
        n += 1;
    }
    std::fs::rename(score_db, &target)
        .with_context(|| format!("failed to archive {}", score_db.display()))?;
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{suffix}", score_db.display()));
        if side.exists() {
            let _ = std::fs::rename(&side, PathBuf::from(format!("{}{suffix}", target.display())));
        }
    }
    tracing::info!(from = %score_db.display(), to = %target.display(), "archived judge plugin records for an older rule_revision");
    Ok(())
}

fn write_meta(conn: &Connection, meta: &PluginRecordMeta, played_at: i64) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS plugin_wasm_history (
             wasm_sha256 TEXT PRIMARY KEY,
             first_played_at INTEGER NOT NULL
         );",
    )?;
    for (key, value) in [
        ("plugin_id", meta.plugin_id.clone()),
        ("plugin_version", meta.plugin_version.to_string()),
        ("rule_revision", meta.rule_revision.to_string()),
        ("wasm_sha256", meta.wasm_sha256.clone()),
        ("abi_version", meta.abi_version.to_string()),
    ] {
        conn.execute(
            "INSERT INTO meta(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
    }
    conn.execute(
        "INSERT OR IGNORE INTO plugin_wasm_history(wasm_sha256, first_played_at) VALUES (?1, ?2)",
        params![meta.wasm_sha256, played_at],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(root: &Path) -> ProfilePaths {
        ProfilePaths {
            root_dir: root.to_path_buf(),
            profile_toml: root.join("profile.toml"),
            collection_db: root.join("collection.db"),
            score_db: root.join("score.db"),
            network_db: root.join("network.db"),
            replay_dir: root.join("replay"),
        }
    }

    fn meta(revision: u32, sha: &str) -> PluginRecordMeta {
        PluginRecordMeta {
            plugin_id: "osu".into(),
            plugin_version: revision,
            rule_revision: revision,
            wasm_sha256: sha.into(),
            abi_version: 0,
            gauge_kind: None,
        }
    }

    fn meta_value(store: &PluginRecordStore, key: &str) -> Option<String> {
        read_meta(store.db.conn(), key).unwrap()
    }

    #[test]
    fn the_chosen_gauge_kind_is_written_into_the_meta_of_the_play() {
        let plain = crate::judge_plugins::test_support::fixed_window_rule();
        let plain = PluginRecordMeta::from_rule(&plain);
        assert_eq!((plain.gauge_kind, plain.gauge_option().as_str()), (None, ""));

        let rule = crate::judge_plugins::test_support::gauge_kinds_rule("osu");
        assert_eq!(PluginRecordMeta::from_rule(&rule).gauge_kind, Some(11), "the default kind");
        rule.set_gauge_kind(Some(12)).unwrap();
        let meta = PluginRecordMeta::from_rule(&rule);
        assert_eq!((meta.gauge_kind, meta.gauge_option().as_str()), (Some(12), "plugin-kind:12"));
    }

    #[test]
    fn records_live_under_the_plugin_folder_with_a_meta_table() {
        let dir = tempfile::tempdir().unwrap();
        let profile = paths(dir.path());
        let store = open_plugin_record_store(&profile, &meta(1, "aaa"), 100).unwrap();
        assert_eq!(store.paths.root_dir, dir.path().join("judges/osu"));
        assert_eq!(store.paths.replay_dir, dir.path().join("judges/osu/replay"));
        assert!(dir.path().join("judges/osu/score.db").is_file());
        // 内蔵ルールの score.db には触らない。
        assert!(!dir.path().join("score.db").exists());
        for (key, value) in [
            ("plugin_id", "osu"),
            ("plugin_version", "1"),
            ("rule_revision", "1"),
            ("wasm_sha256", "aaa"),
            ("abi_version", "0"),
        ] {
            assert_eq!(meta_value(&store, key).as_deref(), Some(value), "{key}");
        }
    }

    #[test]
    fn a_new_wasm_with_the_same_revision_shares_the_records_and_keeps_every_hash() {
        let dir = tempfile::tempdir().unwrap();
        let profile = paths(dir.path());
        drop(open_plugin_record_store(&profile, &meta(1, "aaa"), 100).unwrap());
        let store = open_plugin_record_store(&profile, &meta(1, "bbb"), 200).unwrap();
        assert_eq!(meta_value(&store, "wasm_sha256").as_deref(), Some("bbb"));
        let count: i64 = store
            .db
            .conn()
            .query_row("SELECT COUNT(*) FROM plugin_wasm_history", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 2);
        assert!(!dir.path().join("judges/osu/score.rev1.db").exists());
    }

    #[test]
    fn a_new_rule_revision_archives_the_old_records_without_deleting_them() {
        let dir = tempfile::tempdir().unwrap();
        let profile = paths(dir.path());
        let old = open_plugin_record_store(&profile, &meta(1, "aaa"), 100).unwrap();
        old.db.conn().execute("CREATE TABLE marker (v INTEGER)", []).unwrap();
        drop(old);

        let store = open_plugin_record_store(&profile, &meta(2, "bbb"), 200).unwrap();
        assert_eq!(meta_value(&store, "rule_revision").as_deref(), Some("2"));
        let archived = dir.path().join("judges/osu/score.rev1.db");
        assert!(archived.is_file());
        let conn = Connection::open(&archived).unwrap();
        assert!(conn.prepare("SELECT v FROM marker").is_ok());
        // 新しい DB には、古い記録が入っていない。
        assert!(store.db.conn().prepare("SELECT v FROM marker").is_err());
    }

    #[test]
    fn plugin_ids_that_could_escape_the_folder_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let profile = paths(dir.path());
        for id in ["../x", "a/b", "", "A"] {
            let mut m = meta(1, "aaa");
            m.plugin_id = id.into();
            assert!(open_plugin_record_store(&profile, &m, 1).is_err(), "{id}");
        }
    }

    #[test]
    fn a_foreign_db_without_meta_is_not_touched() {
        let dir = tempfile::tempdir().unwrap();
        let profile = paths(dir.path());
        std::fs::create_dir_all(dir.path().join("judges/osu")).unwrap();
        let foreign = dir.path().join("judges/osu/score.db");
        drop(Connection::open(&foreign).unwrap().execute("CREATE TABLE x (v INTEGER)", []));
        assert!(open_plugin_record_store(&profile, &meta(1, "aaa"), 1).is_err());
        assert!(foreign.is_file());
    }
}
