//! お知らせの続きの位置。アカウントごとに、プロファイルの下へ保存する。
//!
//! 中身は解釈しない。ファイルの読み書きは背景のスレッドから呼ぶ。

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::{Value, json};

fn path(profile_root: &Path) -> PathBuf {
    profile_root.join("ir_notice_cursor.json")
}

/// `account` の分だけを返す。別のアカウントのものは捨てる。
pub(crate) fn load(profile_root: &Path, account: &str) -> Option<Value> {
    let bytes = std::fs::read(path(profile_root)).ok()?;
    let saved: Value = serde_json::from_slice(&bytes).ok()?;
    if saved.get("account").and_then(Value::as_str) != Some(account) {
        let _ = remove(profile_root);
        return None;
    }
    saved.get("cursor").cloned()
}

pub(crate) fn save(profile_root: &Path, account: &str, cursor: &Value) -> Result<()> {
    let path = path(profile_root);
    let temporary = path.with_extension("json.tmp");
    std::fs::write(
        &temporary,
        serde_json::to_vec(&json!({"account": account, "cursor": cursor}))?,
    )?;
    std::fs::rename(temporary, path)?;
    Ok(())
}

pub(crate) fn remove(profile_root: &Path) -> Result<()> {
    match std::fs::remove_file(path(profile_root)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_belongs_to_one_account() {
        let data = crate::bootstrap::profile_tests::ProfileTestDir::new();
        let boot = data.boot();
        let root = &boot.profile_paths.root_dir;

        assert_eq!(load(root, "a"), None);
        save(root, "a", &json!({"n": 1})).unwrap();
        assert_eq!(load(root, "a"), Some(json!({"n": 1})));
        // 別のアカウントで読むと捨てる。
        assert_eq!(load(root, "b"), None);
        assert_eq!(load(root, "a"), None);
        remove(root).unwrap();
    }
}
