//! `songdata.db` / `songinfo.db` を読み取り専用で開いて行を読む。DB には書かない。

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OpenFlags, OptionalExtension};

/// `song` 表で必ず要る列（beatoraja 0.8.x と LR2oraja Endless Dream の形）。
/// `preview` / `length` は 0.7 以前に無い。無ければ古い形として断る。
const SONG_COLUMNS: &[&str] = &[
    "md5",
    "sha256",
    "title",
    "subtitle",
    "genre",
    "artist",
    "subartist",
    "path",
    "stagefile",
    "banner",
    "backbmp",
    "preview",
    "level",
    "difficulty",
    "maxbpm",
    "minbpm",
    "length",
    "mode",
    "judge",
    "feature",
    "content",
    "date",
    "adddate",
    "notes",
];

/// `information` 表で必ず要る列。`lanenotes` は 0.7 以前に無い。
const INFORMATION_COLUMNS: &[&str] = &[
    "sha256",
    "n",
    "ln",
    "s",
    "ls",
    "total",
    "density",
    "peakdensity",
    "enddensity",
    "mainbpm",
    "distribution",
    "speedchange",
    "lanenotes",
];

/// `song` 表の 1 行（beatoraja の値のまま）。
#[derive(Debug, Clone, PartialEq)]
pub struct SongRow {
    pub md5: String,
    pub sha256: String,
    pub title: String,
    pub subtitle: String,
    pub genre: String,
    pub artist: String,
    pub subartist: String,
    pub path: String,
    pub stagefile: String,
    pub banner: String,
    pub backbmp: String,
    pub preview: String,
    pub level: i64,
    pub difficulty: i64,
    pub maxbpm: i64,
    pub minbpm: i64,
    pub length: i64,
    pub mode: i64,
    pub judge: i64,
    pub feature: i64,
    pub content: i64,
    pub date: i64,
    pub adddate: i64,
    pub notes: i64,
}

/// `information` 表の 1 行（beatoraja の値のまま）。
#[derive(Debug, Clone, PartialEq)]
pub struct InformationRow {
    pub sha256: String,
    pub n: i64,
    pub ln: i64,
    pub s: i64,
    pub ls: i64,
    pub total: f64,
    pub density: f64,
    pub peakdensity: f64,
    pub enddensity: f64,
    pub mainbpm: f64,
    pub distribution: String,
    pub speedchange: String,
    pub lanenotes: String,
}

fn open_read_only(path: &Path) -> Result<Connection> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("failed to open beatoraja database: {}", path.display()))
}

fn table_columns(conn: &Connection, table: &str) -> Result<HashSet<String>> {
    debug_assert!(table.bytes().all(|byte| byte.is_ascii_alphabetic()));
    let mut statement = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    Ok(names)
}

fn missing_columns(present: &HashSet<String>, required: &[&str]) -> Vec<String> {
    required.iter().filter(|name| !present.contains(**name)).map(|name| name.to_string()).collect()
}

/// `song` 表を行ごとに渡す。列が足りなければ理由つきで断る。
pub struct SongData {
    conn: Connection,
}

impl SongData {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = open_read_only(path)?;
        let columns = table_columns(&conn, "song")?;
        if columns.is_empty() {
            bail!(
                "{} に song 表がありません（beatoraja の songdata.db ではないようです）",
                path.display()
            );
        }
        let missing = missing_columns(&columns, SONG_COLUMNS);
        if !missing.is_empty() {
            bail!(
                "{} の song 表は対応していない古い形です（足りない列: {}）。\
                 beatoraja 0.8 以降か LR2oraja Endless Dream で songdata.db を作り直してください",
                path.display(),
                missing.join(", ")
            );
        }
        Ok(Self { conn })
    }

    pub fn row_count(&self) -> Result<u64> {
        Ok(self.conn.query_row("SELECT count(*) FROM song", [], |row| row.get::<_, i64>(0))? as u64)
    }

    /// `path` 順に全行を読む。`visit` が `Err` を返したら止める。
    pub fn for_each_song(&self, mut visit: impl FnMut(SongRow) -> Result<()>) -> Result<()> {
        let mut statement = self.conn.prepare(
            "SELECT md5, sha256, title, subtitle, genre, artist, subartist, path, stagefile,
                    banner, backbmp, preview, level, difficulty, maxbpm, minbpm, length, mode,
                    judge, feature, content, date, adddate, notes
             FROM song ORDER BY path",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            visit(SongRow {
                md5: text(row, 0)?,
                sha256: text(row, 1)?,
                title: text(row, 2)?,
                subtitle: text(row, 3)?,
                genre: text(row, 4)?,
                artist: text(row, 5)?,
                subartist: text(row, 6)?,
                path: text(row, 7)?,
                stagefile: text(row, 8)?,
                banner: text(row, 9)?,
                backbmp: text(row, 10)?,
                preview: text(row, 11)?,
                level: int(row, 12)?,
                difficulty: int(row, 13)?,
                maxbpm: int(row, 14)?,
                minbpm: int(row, 15)?,
                length: int(row, 16)?,
                mode: int(row, 17)?,
                judge: int(row, 18)?,
                feature: int(row, 19)?,
                content: int(row, 20)?,
                date: int(row, 21)?,
                adddate: int(row, 22)?,
                notes: int(row, 23)?,
            })?;
        }
        Ok(())
    }
}

/// `information` 表。無い・列が足りないときは `unavailable_reason` に理由を持つ（取り込みは続ける）。
pub struct SongInformation {
    conn: Option<Connection>,
    pub unavailable_reason: Option<String>,
}

impl SongInformation {
    pub fn missing(reason: impl Into<String>) -> Self {
        Self { conn: None, unavailable_reason: Some(reason.into()) }
    }

    pub fn open(path: &Path) -> Self {
        let result = (|| -> Result<Connection> {
            let conn = open_read_only(path)?;
            let columns = table_columns(&conn, "information")?;
            if columns.is_empty() {
                bail!("information 表がありません");
            }
            let missing = missing_columns(&columns, INFORMATION_COLUMNS);
            if !missing.is_empty() {
                bail!(
                    "information 表は対応していない古い形です（足りない列: {}）",
                    missing.join(", ")
                );
            }
            Ok(conn)
        })();
        match result {
            Ok(conn) => Self { conn: Some(conn), unavailable_reason: None },
            Err(error) => Self::missing(format!("{}: {error:#}", path.display())),
        }
    }

    pub fn is_available(&self) -> bool {
        self.conn.is_some()
    }

    pub fn find(&self, sha256: &str) -> Result<Option<InformationRow>> {
        let Some(conn) = &self.conn else {
            return Ok(None);
        };
        conn.prepare_cached(
            "SELECT sha256, n, ln, s, ls, total, density, peakdensity, enddensity, mainbpm,
                    distribution, speedchange, lanenotes
             FROM information WHERE sha256 = ?1",
        )?
        .query_row([sha256], |row| {
            Ok(InformationRow {
                sha256: text(row, 0)?,
                n: int(row, 1)?,
                ln: int(row, 2)?,
                s: int(row, 3)?,
                ls: int(row, 4)?,
                total: real(row, 5)?,
                density: real(row, 6)?,
                peakdensity: real(row, 7)?,
                enddensity: real(row, 8)?,
                mainbpm: real(row, 9)?,
                distribution: text(row, 10)?,
                speedchange: text(row, 11)?,
                lanenotes: text(row, 12)?,
            })
        })
        .optional()
        .map_err(Into::into)
    }
}

// beatoraja の列は NULL や型の揺れがありうるので、既定値で読む。
fn text(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<String> {
    Ok(row.get::<_, Option<String>>(index).unwrap_or(None).unwrap_or_default())
}

fn int(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<i64> {
    Ok(row.get::<_, Option<i64>>(index).unwrap_or(None).unwrap_or_default())
}

fn real(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<f64> {
    Ok(row.get::<_, Option<f64>>(index).unwrap_or(None).unwrap_or_default())
}
