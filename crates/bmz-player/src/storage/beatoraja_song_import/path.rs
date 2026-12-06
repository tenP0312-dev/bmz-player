//! beatoraja の `song.path` を BMZ の曲 root の下の絶対パスへ直す。
//!
//! 文字列だけで処理する（実行 OS に依存せず、Windows の `\` や `C:\` もテストできる）。

use std::path::Path;

use anyhow::{Result, bail};
use bmz_song_resource::{SongPath, archive_extension};

use crate::config::app_config::PathEntry;
use crate::paths::normalize_library_path;

/// beatoraja 側の root の前半 → BMZ 側の root に置き換える指定（`FROM=TO`）。
/// 曲を移した・外付けドライブ・Mac と Windows をまたぐ（`/Volumes/X/bms` → `E:\bms`）場合に使う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathMapping {
    pub from: String,
    pub to: String,
}

impl PathMapping {
    pub fn parse(spec: &str) -> Result<Self> {
        let Some((from, to)) = spec.split_once('=') else {
            bail!("path mapping must look like FROM=TO, got: {spec}");
        };
        Self::new(from, to)
            .map_err(|_| anyhow::anyhow!("path mapping needs both FROM and TO, got: {spec}"))
    }

    /// 画面の入力欄用。`FROM` と `TO` を別々に受け取る（パスに `=` があってもよい）。
    pub fn new(from: &str, to: &str) -> Result<Self> {
        let clean =
            |value: &str| normalize_library_path(value.trim()).trim_end_matches('/').to_string();
        let (from, to) = (clean(from), clean(to));
        if from.is_empty() || to.is_empty() {
            bail!("path mapping needs both FROM and TO");
        }
        Ok(Self { from, to })
    }

    fn apply(&self, path: &str) -> Option<String> {
        let rest = path.get(self.from.len()..)?;
        (same_prefix(path, &self.from) && (rest.is_empty() || rest.starts_with('/')))
            .then(|| format!("{}{rest}", self.to))
    }
}

/// 取り込み先の曲 root（有効なものだけ）。パスは `/` 区切りに直したもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongRoot {
    pub path: String,
    pub recursive: bool,
}

impl SongRoot {
    pub fn from_entries(entries: &[PathEntry]) -> Vec<Self> {
        entries
            .iter()
            .filter(|entry| entry.enabled)
            .map(|entry| Self {
                path: normalize_library_path(&entry.path).trim_end_matches('/').to_string(),
                recursive: entry.recursive,
            })
            .filter(|root| !root.path.is_empty())
            .collect()
    }

    /// 利用者が登録した曲 root に有効なものがあるか。同梱サンプルは自動で足されるので数えない
    /// （`configured_library_roots` の結果で数えると、登録が0件でも常に1件になる）。
    pub fn any_user_registered(config: &crate::config::app_config::AppConfig) -> bool {
        !Self::from_entries(&config.songs.roots).is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedPath {
    /// BMZ の `chart_files.path` と同じ形（`/` 区切りの絶対パス）。`root_index` は渡した曲 root の番号。
    Local { path: String, root_index: usize },
    /// `pack.zip!/entry` や `pack.zip!-dir/entry` の形。第 1 段では取り込まない。
    Archive,
    /// どの BMZ の曲 root の下でもない。
    OutsideRoots,
}

/// `song.path` が書庫の中の譜面を指しているか。
/// BMZ の書庫パスの規則（`bmz-song-resource`：`pack.zip!/entry`）に従う。`!` だけでは決めない。
/// beatoraja 独自の `pack.zip!-dir/entry` も、`!` の前が書庫の拡張子なら書庫とする。
pub fn is_archive_path(raw: &str) -> bool {
    let text = raw.replace('\\', "/");
    if !matches!(SongPath::parse(Path::new(&text)), SongPath::File) {
        return true;
    }
    text.match_indices("!-").any(|(index, _)| archive_extension(&text[..index]).is_some())
}

fn is_absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with('/')
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'/')
}

/// `.` と `..` と空の区切りを取り除く。`..` が root を越えるときは `None`。
fn clean(path: &str) -> Option<String> {
    let (prefix, rest) = if let Some(rest) = path.strip_prefix("//") {
        ("//", rest)
    } else if let Some(rest) = path.strip_prefix('/') {
        ("/", rest)
    } else if path.len() >= 3 && path.as_bytes()[1] == b':' {
        (&path[..3], &path[3..])
    } else {
        ("", path)
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(format!("{prefix}{}", parts.join("/")))
}

fn same_prefix(path: &str, root: &str) -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        path.to_lowercase().starts_with(&root.to_lowercase())
    } else {
        path.starts_with(root)
    }
}

/// `base` は beatoraja を動かしているフォルダ（`/` 区切りに直したもの）。
/// 相対パスは `base` の下とみなす。結果の先頭は、一致した BMZ の曲 root の書き方に揃える。
#[cfg(test)]
pub fn resolve_song_path(base: &str, raw: &str, roots: &[SongRoot]) -> ResolvedPath {
    resolve_song_path_with(base, raw, roots, &[]).0
}

/// `mappings`（長い `from` を優先）で置き換えてから root を探す。戻りの `bool` は置き換えたか。
pub fn resolve_song_path_with(
    base: &str,
    raw: &str,
    roots: &[SongRoot],
    mappings: &[PathMapping],
) -> (ResolvedPath, bool) {
    if is_archive_path(raw) {
        return (ResolvedPath::Archive, false);
    }
    let normalized = normalize_library_path(raw.trim());
    let joined = if is_absolute(&normalized) {
        normalized
    } else {
        format!("{}/{}", base.trim_end_matches('/'), normalized)
    };
    let Some(mut path) = clean(&joined) else {
        return (ResolvedPath::OutsideRoots, false);
    };
    let mut mapped = false;
    let best_mapping = mappings
        .iter()
        .filter_map(|mapping| mapping.apply(&path).map(|result| (mapping.from.len(), result)))
        .max_by_key(|(length, _)| *length);
    if let Some((_, result)) = best_mapping {
        path = result;
        mapped = true;
    }
    let best = roots
        .iter()
        .enumerate()
        .filter(|(_, root)| {
            let under = same_prefix(&path, &root.path)
                && path.len() > root.path.len()
                && path.as_bytes()[root.path.len()] == b'/';
            under && (root.recursive || !path[root.path.len() + 1..].contains('/'))
        })
        .max_by_key(|(_, root)| root.path.len());
    let resolved = match best {
        Some((root_index, root)) => ResolvedPath::Local {
            path: format!("{}{}", root.path, &path[root.path.len()..]),
            root_index,
        },
        None => ResolvedPath::OutsideRoots,
    };
    (resolved, mapped)
}

/// `chart_files.path` の親フォルダ（`charts.folder_path`）。
pub fn parent_folder(path: &str) -> String {
    path.rsplit_once('/').map(|(parent, _)| parent.to_string()).unwrap_or_default()
}
