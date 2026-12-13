//! セットの JSON 読み書き（`profiles/<id>/nonstopmix/sets/<id>.json`）。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::plan::{FORMAT_VERSION, MixPlan, is_valid_id};

/// 読み込む JSON の上限。手書きの誤りや壊れたファイルでメモリを使い切らないため。
pub const MAX_SET_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("set id is not valid: {0:?}")]
    InvalidId(String),
    #[error("set file is too large ({size} bytes, max {max})")]
    TooLarge { size: u64, max: u64 },
    #[error("set file is not valid JSON for a nonstop mix: {0}")]
    Parse(String),
    #[error("set format version {found} is newer than this player supports ({supported})")]
    UnsupportedVersion { found: u64, supported: u32 },
    #[error("set file name {file:?} does not match its id {id:?}")]
    IdMismatch { file: String, id: String },
    #[error("{op} {path}: {source}")]
    Io {
        op: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

pub fn set_file_path(sets_dir: &Path, id: &str) -> Result<PathBuf, StoreError> {
    if !is_valid_id(id) {
        return Err(StoreError::InvalidId(id.to_string()));
    }
    Ok(sets_dir.join(format!("{id}.json")))
}

/// JSON 文字列を読む。構文・版・未知の項目だけを見る。内容の検査は [`MixPlan::validate`]。
pub fn parse_plan(text: &str) -> Result<MixPlan, StoreError> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| StoreError::Parse(e.to_string()))?;
    if let Some(found) = value.get("format_version").and_then(serde_json::Value::as_u64)
        && found > u64::from(FORMAT_VERSION)
    {
        return Err(StoreError::UnsupportedVersion { found, supported: FORMAT_VERSION });
    }
    serde_json::from_value(value).map_err(|e| StoreError::Parse(e.to_string()))
}

pub fn plan_to_json(plan: &MixPlan) -> String {
    let mut text = serde_json::to_string_pretty(plan).expect("a mix plan always serializes");
    text.push('\n');
    text
}

pub fn read_plan(path: &Path) -> Result<MixPlan, StoreError> {
    let io = |op, source| StoreError::Io { op, path: path.to_path_buf(), source };
    let size = fs::metadata(path).map_err(|e| io("stat", e))?.len();
    if size > MAX_SET_FILE_BYTES {
        return Err(StoreError::TooLarge { size, max: MAX_SET_FILE_BYTES });
    }
    let text = fs::read_to_string(path).map_err(|e| io("read", e))?;
    let plan = parse_plan(&text)?;
    // 別の名前へコピーされたファイルを、別のセットとして扱わない
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        && stem != plan.id
    {
        return Err(StoreError::IdMismatch { file: stem.to_string(), id: plan.id });
    }
    Ok(plan)
}

/// 一時ファイルへ書いてから置き換える。途中で止まっても古いセットを壊さない。
pub fn write_plan(sets_dir: &Path, plan: &MixPlan) -> Result<PathBuf, StoreError> {
    let path = set_file_path(sets_dir, &plan.id)?;
    let io = |op, path: &Path, source| StoreError::Io { op, path: path.to_path_buf(), source };
    fs::create_dir_all(sets_dir).map_err(|e| io("create", sets_dir, e))?;
    let tmp = sets_dir.join(format!(".{}.json.tmp", plan.id));
    {
        let mut file = fs::File::create(&tmp).map_err(|e| io("create", &tmp, e))?;
        file.write_all(plan_to_json(plan).as_bytes()).map_err(|e| io("write", &tmp, e))?;
        file.sync_all().map_err(|e| io("sync", &tmp, e))?;
    }
    fs::rename(&tmp, &path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        io("rename", &path, e)
    })?;
    Ok(path)
}

pub fn delete_plan(sets_dir: &Path, id: &str) -> Result<bool, StoreError> {
    let path = set_file_path(sets_dir, id)?;
    match fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(source) => Err(StoreError::Io { op: "delete", path, source }),
    }
}

#[derive(Debug)]
pub struct StoredSet {
    pub id: String,
    pub path: PathBuf,
    /// 読めなかったセットも一覧に残し、理由を出せるようにする。
    pub plan: Result<MixPlan, StoreError>,
}

/// 保存済みセット（新しい順）。ディレクトリが無ければ空。
pub fn list_plans(sets_dir: &Path) -> Result<Vec<StoredSet>, StoreError> {
    let entries = match fs::read_dir(sets_dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(StoreError::Io { op: "list", path: sets_dir.to_path_buf(), source });
        }
    };
    let mut sets = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(stem) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".json"))
            .map(str::to_string)
        else {
            continue;
        };
        if stem.starts_with('.') || !is_valid_id(&stem) || !path.is_file() {
            continue;
        }
        let plan = read_plan(&path);
        sets.push(StoredSet { id: stem, path, plan });
    }
    sets.sort_by(|a, b| {
        let key = |s: &StoredSet| s.plan.as_ref().map_or(i64::MIN, |p| p.updated_at);
        key(b).cmp(&key(a)).then_with(|| a.id.cmp(&b.id))
    });
    Ok(sets)
}

#[cfg(test)]
mod tests {
    use bmz_core::lane::KeyMode;

    use super::*;
    use crate::plan::{MixTrack, TransitionType};

    fn sample(id: &str, updated_at: i64) -> MixPlan {
        let mut plan = MixPlan::new(id, KeyMode::K7);
        plan.name = "夜通しミックス".into();
        plan.updated_at = updated_at;
        for n in 1..=2u8 {
            let mut t = MixTrack::new(format!("{n:02x}").repeat(32));
            t.title = format!("song {n}");
            t.in_ms = 4_000;
            t.out_ms = Some(60_000);
            t.gain_db = -1.5;
            t.random = Some(vec![2, 1]);
            t.path = Some("/songs/a/chart.bms".into());
            plan.tracks.push(t);
        }
        plan.normalize_transitions();
        plan.transitions[0].kind = TransitionType::FadeOut;
        plan.transitions[0].gap_ms = 250;
        plan
    }

    #[test]
    fn json_round_trips() {
        let plan = sample("night", 5);
        let back = parse_plan(&plan_to_json(&plan)).unwrap();
        assert_eq!(back, plan);
    }

    #[test]
    fn a_minimal_hand_written_set_gets_defaults() {
        let text = format!(
            r#"{{"id":"mini","tracks":[{{"sha256":"{a}"}},{{"sha256":"{b}","out_ms":20000}}]}}"#,
            a = "aa".repeat(32),
            b = "bb".repeat(32)
        );
        let plan = parse_plan(&text).unwrap();
        assert_eq!(plan.key_mode, KeyMode::K7);
        assert_eq!(plan.total_scale, 1.0);
        assert!(plan.transitions.is_empty());
        assert_eq!(plan.effective_transitions().len(), 1);
        assert!(plan.validate().is_empty(), "{:?}", plan.validate());
        assert_eq!(plan.tracks[0].out_ms, None);
    }

    #[test]
    fn unknown_fields_and_newer_versions_are_rejected_with_a_reason() {
        let typo = r#"{"id":"a","tracks":[{"sha256":"x","inms":1}]}"#;
        assert!(matches!(parse_plan(typo), Err(StoreError::Parse(m)) if m.contains("inms")));
        let newer = r#"{"format_version":2,"id":"a","tracks":[]}"#;
        assert!(matches!(
            parse_plan(newer),
            Err(StoreError::UnsupportedVersion { found: 2, supported: 1 })
        ));
        assert!(matches!(parse_plan("{"), Err(StoreError::Parse(_))));
    }

    #[test]
    fn write_read_list_delete() {
        let dir = tempfile::tempdir().unwrap();
        let sets = dir.path().join("nonstopmix").join("sets");
        assert!(list_plans(&sets).unwrap().is_empty());

        write_plan(&sets, &sample("old", 1)).unwrap();
        write_plan(&sets, &sample("new", 9)).unwrap();
        std::fs::write(sets.join("broken.json"), "{").unwrap();
        std::fs::write(sets.join("notes.txt"), "x").unwrap();

        let listed = list_plans(&sets).unwrap();
        let ids: Vec<_> = listed.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["new", "old", "broken"]);
        assert!(listed[2].plan.is_err());
        assert!(!sets.join(".new.json.tmp").exists());

        assert_eq!(read_plan(&sets.join("new.json")).unwrap().updated_at, 9);
        assert!(delete_plan(&sets, "new").unwrap());
        assert!(!delete_plan(&sets, "new").unwrap());
    }

    #[test]
    fn ids_cannot_escape_the_sets_directory() {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = sample("x", 0);
        plan.id = "../escape".into();
        assert!(matches!(write_plan(dir.path(), &plan), Err(StoreError::InvalidId(_))));
        assert!(matches!(delete_plan(dir.path(), "a/b"), Err(StoreError::InvalidId(_))));
    }

    #[test]
    fn a_copied_file_is_not_a_second_set() {
        let dir = tempfile::tempdir().unwrap();
        write_plan(dir.path(), &sample("orig", 0)).unwrap();
        std::fs::copy(dir.path().join("orig.json"), dir.path().join("copy.json")).unwrap();
        assert!(matches!(
            read_plan(&dir.path().join("copy.json")),
            Err(StoreError::IdMismatch { .. })
        ));
    }

    #[test]
    fn oversized_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.json");
        std::fs::write(&path, vec![b' '; (MAX_SET_FILE_BYTES + 1) as usize]).unwrap();
        assert!(matches!(read_plan(&path), Err(StoreError::TooLarge { .. })));
    }
}
