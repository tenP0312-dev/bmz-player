//! 判定プラグインのプレイの記録先（Issue #90）。
//!
//! ```text
//! profiles/<profile_id>/
//!   score.db                      内蔵ルール（IR 向き）。プラグインのプレイは何も書かない
//!   judges/<plugin_id>/score.db   プラグインごとに 1 つ。スキーマは score.db と同じ。
//!                                 ゲージの種類を宣言しないプラグインの記録と、`meta`
//!   judges/<plugin_id>/score.kind-<id>.db
//!                                 種類を宣言するプラグインの、種類ごとの記録（Issue #158）
//!   judges/<plugin_id>/replay/    そのリプレイ（種類によらず共通）
//! ```
//!
//! 自己ベストとクリアランプは、ゲージの種類ごとに別の DB に入る（種類の鍵 = ファイル）。
//! 内蔵ルールの `score.db` とそのスキーマは変えない。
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
/// 種類ごとの DB のファイル名の前後（`score.kind-<id>.db`）。
const KIND_DB_PREFIX: &str = "score.kind-";
const KIND_DB_SUFFIX: &str = ".db";
/// 古い DB を種類ごとに分け終えた印（`score.db` の `meta`）。
const SPLIT_META_KEY: &str = "gauge_kind_split";
/// 分ける前の `score.db` のバックアップ（`VACUUM INTO`）。
const SPLIT_BACKUP_PREFIX: &str = "score.before-kind-split";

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

/// 記録の DB のパス。`kind` が `None`（種類を宣言しない）なら `score.db`、あれば `score.kind-<id>.db`。
pub fn plugin_score_db_path(root: &Path, kind: Option<u16>) -> PathBuf {
    match kind {
        None => root.join(SCORE_DB_FILE),
        Some(id) => root.join(format!("{KIND_DB_PREFIX}{id}{KIND_DB_SUFFIX}")),
    }
}

/// 選曲画面が読む記録の DB（種類を選んでいるときは、その種類の DB）。まだ無いときは、中身が
/// 空の DB を作る（作った直後に止まって meta だけ無い空の DB は、記録の保存でそのまま使える）。
/// 古い DB（種類を分ける前）は、ここでも分けてから返す。
pub fn plugin_score_db_for_view(
    profile_paths: &ProfilePaths,
    plugin_id: &str,
    kind: Option<u16>,
) -> Result<PathBuf> {
    let root = plugin_record_dir(profile_paths, plugin_id)?;
    let main = root.join(SCORE_DB_FILE);
    if !main.exists() {
        std::fs::create_dir_all(&root)
            .with_context(|| format!("failed to create {}", root.display()))?;
        super::migration::migrate_score_db(&main)?;
    }
    split_gauge_kind_records(&root)?;
    let score_db = plugin_score_db_path(&root, kind);
    if !score_db.exists() {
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
    let main = root.join(SCORE_DB_FILE);

    archive_if_revision_changed(&root, &main, meta.rule_revision)?;
    super::migration::migrate_score_db(&main)?;
    {
        // `score.db` は、種類によらず `meta`（版の印）を持つ。
        let db = ScoreDatabase::open(&main)?;
        write_meta(db.conn(), meta, played_at)?;
    }
    split_gauge_kind_records(&root)?;
    let score_db = plugin_score_db_path(&root, meta.gauge_kind);
    if meta.gauge_kind.is_some() {
        super::migration::migrate_score_db(&score_db)?;
    }
    let db = ScoreDatabase::open(&score_db)?;
    if meta.gauge_kind.is_some() {
        write_meta(db.conn(), meta, played_at)?;
    }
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
    let kind_dbs = kind_db_files(root)?;
    // `score.rev<N>.db`、あれば `score.rev<N>.1.db` …（種類ごとの DB は `score.rev<N>.kind-<id>.db`）。
    let mut tag = format!("rev{recorded}");
    let mut n = 0;
    loop {
        let taken = root.join(format!("score.{tag}.db")).exists()
            || kind_dbs
                .iter()
                .any(|(id, _)| root.join(format!("score.{tag}.kind-{id}.db")).exists());
        if !taken {
            break;
        }
        n += 1;
        tag = format!("rev{recorded}.{n}");
    }
    let target = root.join(format!("score.{tag}.db"));
    move_db(score_db, &target)?;
    for (id, path) in &kind_dbs {
        move_db(path, &root.join(format!("score.{tag}.kind-{id}.db")))?;
    }
    tracing::info!(from = %score_db.display(), to = %target.display(), "archived judge plugin records for an older rule_revision");
    Ok(())
}

/// DB 1 つを（あれば `-wal` / `-shm` も）移す。移し先がすでにあれば止める（上書きしない）。
fn move_db(from: &Path, to: &Path) -> Result<()> {
    if to.exists() {
        bail!("{} already exists; refusing to overwrite it", to.display());
    }
    std::fs::rename(from, to).with_context(|| format!("failed to archive {}", from.display()))?;
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{suffix}", from.display()));
        if side.exists() {
            let _ = std::fs::rename(&side, PathBuf::from(format!("{}{suffix}", to.display())));
        }
    }
    Ok(())
}

/// `root` の中の種類ごとの DB（`score.kind-<id>.db`）。`(id, パス)` を id 順で返す。
fn kind_db_files(root: &Path) -> Result<Vec<(u16, PathBuf)>> {
    let mut found = Vec::new();
    for entry in
        std::fs::read_dir(root).with_context(|| format!("failed to read {}", root.display()))?
    {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Some(id) = name
            .strip_prefix(KIND_DB_PREFIX)
            .and_then(|rest| rest.strip_suffix(KIND_DB_SUFFIX))
            .and_then(|id| id.parse::<u16>().ok())
        else {
            continue;
        };
        if name == format!("{KIND_DB_PREFIX}{id}{KIND_DB_SUFFIX}") {
            found.push((id, entry.path()));
        }
    }
    found.sort();
    Ok(found)
}

/// 種類を分ける前の `score.db`（成績の履歴に `plugin-kind:<id>` がある）を、種類ごとの DB に分ける
/// （Issue #158）。1 回だけ行い、2 回目以降は何もしない。
///
/// - 先に `score.db` を `score.before-kind-split[.N].db` に丸ごとバックアップする（上書きしない）。
/// - 種類ごとの DB は、その種類の履歴の行（id はそのまま）とリプレイのスロットを写し、最高記録
///   （ランプ・点数・回数）を履歴から作り直し、ゴーストは元の最高記録のものを引き継ぐ。
/// - 元の `score.db` は変えない（今ある最高記録は「種類なし」としてそのまま残る）。
/// - 種類ごとの DB がすでにあれば、その種類は触らない。途中で止まっても、一時ファイルを経由するので
///   半端な DB は残らない（次の起動でやり直す）。
fn split_gauge_kind_records(root: &Path) -> Result<()> {
    let main = root.join(SCORE_DB_FILE);
    let conn = Connection::open(&main)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    )?;
    if read_meta(&conn, SPLIT_META_KEY)?.as_deref() == Some("1") {
        return Ok(());
    }
    let kinds = recorded_gauge_kinds(&conn)?;
    if !kinds.is_empty() {
        let backup = unique_path(root, SPLIT_BACKUP_PREFIX, ".db");
        conn.execute("VACUUM INTO ?1", [backup.to_string_lossy().as_ref()])
            .with_context(|| format!("failed to back up {}", main.display()))?;
        tracing::info!(backup = %backup.display(), "backed up judge plugin records before splitting by gauge kind");
        for kind in &kinds {
            split_one_kind(root, &main, *kind)?;
        }
    }
    conn.execute(
        "INSERT INTO meta(key, value) VALUES (?1, '1')
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [SPLIT_META_KEY],
    )?;
    Ok(())
}

/// `score_history.gauge_option` に残っている種類の id（昇順、重複なし）。
fn recorded_gauge_kinds(conn: &Connection) -> Result<Vec<u16>> {
    let mut statement =
        conn.prepare("SELECT DISTINCT gauge_option FROM score_history WHERE gauge_option LIKE ?1")?;
    let options = statement
        .query_map([format!("{GAUGE_KIND_OPTION_PREFIX}%")], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut ids: Vec<u16> = options
        .iter()
        .filter_map(|option| option.strip_prefix(GAUGE_KIND_OPTION_PREFIX)?.parse().ok())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

/// `<prefix><suffix>`、あれば `<prefix>.1<suffix>` …のうち、まだ無いパス。
fn unique_path(root: &Path, prefix: &str, suffix: &str) -> PathBuf {
    let mut path = root.join(format!("{prefix}{suffix}"));
    let mut n = 1;
    while path.exists() {
        path = root.join(format!("{prefix}.{n}{suffix}"));
        n += 1;
    }
    path
}

fn split_one_kind(root: &Path, main: &Path, kind: u16) -> Result<()> {
    let target = plugin_score_db_path(root, Some(kind));
    if target.exists() {
        tracing::info!(kind, "gauge kind records already exist; leaving them as they are");
        return Ok(());
    }
    let tmp = root.join(format!("{KIND_DB_PREFIX}{kind}{KIND_DB_SUFFIX}.tmp"));
    for path in [
        &tmp,
        &PathBuf::from(format!("{}-wal", tmp.display())),
        &PathBuf::from(format!("{}-shm", tmp.display())),
    ] {
        if path.exists() {
            std::fs::remove_file(path)
                .with_context(|| format!("failed to remove {}", path.display()))?;
        }
    }
    super::migration::migrate_score_db(&tmp)?;
    {
        let mut conn = Connection::open(&tmp)?;
        conn.execute("ATTACH DATABASE ?1 AS old", [main.to_string_lossy().as_ref()])?;
        let tx = conn.transaction()?;
        let option = format!("{GAUGE_KIND_OPTION_PREFIX}{kind}");
        let columns = shared_columns(&tx, "score_history")?;
        tx.execute(
            &format!(
                "INSERT INTO main.score_history ({columns}) SELECT {columns} FROM old.score_history
                 WHERE gauge_option = ?1"
            ),
            [&option],
        )?;
        let slot_columns = shared_columns(&tx, "replay_slots")?;
        tx.execute(
            &format!(
                "INSERT OR IGNORE INTO main.replay_slots ({slot_columns})
                 SELECT {slot_columns} FROM old.replay_slots
                 WHERE replay_path IN (SELECT replay_path FROM main.score_history)"
            ),
            [],
        )?;
        super::score_db::rebuild_bests_from_history(&tx)?;
        // 履歴にゴーストは無いので、元の最高記録（同じ履歴 id）のものを引き継ぐ。
        tx.execute(
            "UPDATE main.score_best SET ghost = COALESCE(
                 (SELECT o.ghost FROM old.score_best AS o
                  WHERE o.best_score_history_id = main.score_best.best_score_history_id LIMIT 1), '')",
            [],
        )?;
        tx.commit()?;
        conn.execute("DETACH DATABASE old", [])?;
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    }
    std::fs::rename(&tmp, &target)
        .with_context(|| format!("failed to create {}", target.display()))?;
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{suffix}", tmp.display()));
        if side.exists() {
            let _ = std::fs::remove_file(side);
        }
    }
    Ok(())
}

/// `main.<table>` と `old.<table>` の両方にある列（`main` の順）。
fn shared_columns(conn: &Connection, table: &str) -> Result<String> {
    let columns = |schema: &str| -> Result<Vec<String>> {
        let mut statement = conn.prepare(&format!("PRAGMA {schema}.table_info({table})"))?;
        let names = statement
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(names)
    };
    let old = columns("old")?;
    let shared: Vec<String> = columns("main")?.into_iter().filter(|c| old.contains(c)).collect();
    Ok(shared.join(", "))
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

    // ---- ゲージの種類ごとの記録（Issue #158） ----

    use crate::storage::score_db::{
        ScoreKey, ScoreRecord, fixture_replay_slot, fixture_score_record,
    };
    use bmz_core::clear::ClearType;
    use bmz_gameplay::rule::RuleMode;

    fn meta_kind(revision: u32, kind: Option<u16>) -> PluginRecordMeta {
        PluginRecordMeta { gauge_kind: kind, ..meta(revision, "aaa") }
    }

    fn play(ex: u32, clear: ClearType, kind: Option<u16>, replay: &str) -> ScoreRecord {
        let mut record = fixture_score_record(ex, clear);
        record.rule_mode = "Beatoraja".into();
        record.gauge_option = meta_kind(1, kind).gauge_option();
        record.replay_path = replay.into();
        record
    }

    fn key() -> ScoreKey {
        ScoreKey::new([7; 32], crate::ln_policy::LnScorePolicy::ForceLn)
            .with_rule_mode(RuleMode::Beatoraja)
    }

    fn best(db: &ScoreDatabase) -> Option<(u32, String, u32)> {
        db.best_scores_for_charts(&[key()])
            .unwrap()
            .pop()
            .map(|b| (b.ex_score, b.clear_type, b.play_count))
    }

    fn history_count(db: &ScoreDatabase) -> i64 {
        db.conn().query_row("SELECT COUNT(*) FROM score_history", [], |r| r.get(0)).unwrap()
    }

    /// 種類を分ける前の `score.db`：種類 11 が 2 回、12 が 1 回、種類なしが 1 回。
    fn old_records(profile: &ProfilePaths) {
        let mut store = open_plugin_record_store(profile, &meta_kind(1, None), 100).unwrap();
        for record in [
            play(100, ClearType::Normal, Some(11), ""),
            play(200, ClearType::Hard, Some(11), ""),
            play(50, ClearType::Failed, Some(12), "replay/twelve.toml"),
            play(30, ClearType::Easy, None, ""),
        ] {
            store.db.insert_score(&record).unwrap();
        }
        let mut slot = fixture_replay_slot(0, 50);
        slot.chart_sha256 = [7; 32];
        slot.replay_path = "replay/twelve.toml".into();
        store.db.upsert_replay_slot(&slot).unwrap();
        // 古い DB には、分けた印が無い。
        store.db.conn().execute("DELETE FROM meta WHERE key = ?1", [SPLIT_META_KEY]).unwrap();
    }

    #[test]
    fn an_old_db_is_split_by_gauge_kind_from_its_history_after_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let profile = paths(dir.path());
        old_records(&profile);
        let root = dir.path().join("judges/osu");
        assert_eq!(kind_db_files(&root).unwrap(), vec![], "nothing is split yet");

        let store = open_plugin_record_store(&profile, &meta_kind(1, Some(11)), 200).unwrap();
        assert_eq!(store.paths.score_db, root.join("score.kind-11.db"));
        assert_eq!(store.paths.replay_dir, root.join("replay"), "replays stay shared");
        // 種類 11 だけの記録から、ベストを作り直す。
        assert_eq!(best(&store.db), Some((200, "Hard".into(), 2)));
        assert_eq!(history_count(&store.db), 2);
        // 種類 12 は別の DB（失敗の記録、リプレイのスロット付き）。
        let twelve = ScoreDatabase::open_read_only(&plugin_score_db_path(&root, Some(12))).unwrap();
        assert_eq!(best(&twelve), Some((50, "Failed".into(), 1)));
        assert_eq!(
            twelve.replay_slot(key(), 0).unwrap().unwrap().replay_path,
            "replay/twelve.toml"
        );
        // 元の score.db は変えない（今あるベストは「種類なし」のまま、履歴も全部ある）。
        let main = ScoreDatabase::open_read_only(&root.join("score.db")).unwrap();
        assert_eq!(history_count(&main), 4);
        assert_eq!(best(&main), Some((200, "Hard".into(), 4)));
        assert_eq!(meta_value_of(&main, SPLIT_META_KEY).as_deref(), Some("1"));
        // 分ける前の丸ごとのバックアップがあり、中身は元のまま。
        let backup =
            ScoreDatabase::open_read_only(&root.join("score.before-kind-split.db")).unwrap();
        assert_eq!(history_count(&backup), 4);
        assert_eq!(best(&backup), Some((200, "Hard".into(), 4)));
        assert!(!root.join("score.kind-11.db.tmp").exists());
    }

    fn meta_value_of(db: &ScoreDatabase, key: &str) -> Option<String> {
        read_meta(db.conn(), key).unwrap()
    }

    #[test]
    fn splitting_runs_once_and_leaves_later_records_alone() {
        let dir = tempfile::tempdir().unwrap();
        let profile = paths(dir.path());
        old_records(&profile);
        let root = dir.path().join("judges/osu");
        let mut store = open_plugin_record_store(&profile, &meta_kind(1, Some(11)), 200).unwrap();
        store.db.insert_score(&play(300, ClearType::Max, Some(11), "")).unwrap();
        drop(store);

        // 2 回目：何も作り直さず、バックアップも増やさない。
        let store = open_plugin_record_store(&profile, &meta_kind(1, Some(11)), 300).unwrap();
        assert_eq!(best(&store.db), Some((300, "Max".into(), 3)));
        assert_eq!(history_count(&store.db), 3);
        assert!(!root.join("score.before-kind-split.1.db").exists());
        let main = ScoreDatabase::open_read_only(&root.join("score.db")).unwrap();
        assert_eq!(history_count(&main), 4, "the old records are not touched");

        // 印を消しても、すでにある種類の DB には触らない（バックアップは別名で採る）。
        main_conn(&root).execute("DELETE FROM meta WHERE key = ?1", [SPLIT_META_KEY]).unwrap();
        drop(store);
        let store = open_plugin_record_store(&profile, &meta_kind(1, Some(11)), 400).unwrap();
        assert_eq!(best(&store.db), Some((300, "Max".into(), 3)));
        assert!(root.join("score.before-kind-split.1.db").is_file());
    }

    fn main_conn(root: &Path) -> Connection {
        Connection::open(root.join("score.db")).unwrap()
    }

    #[test]
    fn records_of_different_kinds_do_not_share_bests() {
        let dir = tempfile::tempdir().unwrap();
        let profile = paths(dir.path());
        let mut soft = open_plugin_record_store(&profile, &meta_kind(1, Some(11)), 1).unwrap();
        soft.db.insert_score(&play(100, ClearType::Normal, Some(11), "")).unwrap();
        let mut strict = open_plugin_record_store(&profile, &meta_kind(1, Some(12)), 2).unwrap();
        assert_eq!(best(&strict.db), None, "a kind never played has no best");
        strict.db.insert_score(&play(40, ClearType::Failed, Some(12), "")).unwrap();
        assert_eq!(best(&soft.db), Some((100, "Normal".into(), 1)));
        assert_eq!(best(&strict.db), Some((40, "Failed".into(), 1)));
        // 種類を宣言しないプラグインの記録（score.db）には入らない。
        let plain = open_plugin_record_store(&profile, &meta_kind(1, None), 3).unwrap();
        assert_eq!(best(&plain.db), None);
        // 選曲が読む DB も、種類ごと。
        let view = plugin_score_db_for_view(&profile, "osu", Some(12)).unwrap();
        assert_eq!(view, plugin_score_db_path(&dir.path().join("judges/osu"), Some(12)));
        assert_eq!(
            best(&ScoreDatabase::open_read_only(&view).unwrap()),
            Some((40, "Failed".into(), 1))
        );
    }

    #[test]
    fn a_db_without_kind_plays_is_only_marked_and_not_backed_up() {
        let dir = tempfile::tempdir().unwrap();
        let profile = paths(dir.path());
        let mut store = open_plugin_record_store(&profile, &meta_kind(1, None), 1).unwrap();
        store.db.insert_score(&play(30, ClearType::Easy, None, "")).unwrap();
        drop(store);
        let root = dir.path().join("judges/osu");
        assert_eq!(kind_db_files(&root).unwrap(), vec![]);
        assert!(!root.join("score.before-kind-split.db").exists());
        let main = ScoreDatabase::open_read_only(&root.join("score.db")).unwrap();
        assert_eq!(meta_value_of(&main, SPLIT_META_KEY).as_deref(), Some("1"));
        assert_eq!(best(&main), Some((30, "Easy".into(), 1)));
    }

    #[test]
    fn a_new_rule_revision_archives_every_kind_db_too() {
        let dir = tempfile::tempdir().unwrap();
        let profile = paths(dir.path());
        let mut old = open_plugin_record_store(&profile, &meta_kind(1, Some(11)), 1).unwrap();
        old.db.insert_score(&play(100, ClearType::Normal, Some(11), "")).unwrap();
        drop(old);
        let root = dir.path().join("judges/osu");

        let new = open_plugin_record_store(&profile, &meta_kind(2, Some(11)), 2).unwrap();
        assert!(root.join("score.rev1.db").is_file());
        let archived = ScoreDatabase::open_read_only(&root.join("score.rev1.kind-11.db")).unwrap();
        assert_eq!(best(&archived), Some((100, "Normal".into(), 1)));
        assert_eq!(best(&new.db), None, "the new revision starts empty");
        assert_eq!(kind_db_files(&root).unwrap().len(), 1, "only the new kind DB is left");
    }
}
