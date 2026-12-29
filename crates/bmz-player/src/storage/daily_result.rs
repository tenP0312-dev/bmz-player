//! 終了時に出す「今日のリザルト」の集計（Issue #319）。
//!
//! 1日は端末の時刻で朝5時に区切る（選曲の「1日の統計」の0時区切り・手動リセットとは別）。
//! 対象はこの端末で遊んだ記録だけで、オート・取り込んだ履歴は含めない。
//! 内蔵ルールの `score.db` と、判定プラグインごとの DB（`judges/<id>/`）の両方を読む。
//! 読むだけで、どの DB も変更しない。

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::Result;
use bmz_core::clear::ClearType;
use bmz_gameplay::rule::RuleMode;
use rusqlite::{Connection, OpenFlags, params};

use super::common::hex_to_hash;
use super::judge_plugin_records::JUDGES_DIR;
use crate::paths::ProfilePaths;

/// 1日の区切り（端末の時刻の時）。
pub const DAY_START_HOUR: u32 = 5;
/// 成果の一覧に出す曲の数。
pub const LISTED_CHARTS: usize = 8;

/// 集計する1日。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayWindow {
    pub start_at: i64,
    pub end_at: i64,
    /// 区切りが始まった日（`YYYY-MM-DD`）。
    pub date: String,
}

/// `now`（UNIX 秒）を含む1日。区切りは端末の時刻の朝5時。
pub fn day_window(now: i64) -> Result<DayWindow> {
    let conn = Connection::open_in_memory()?;
    let shift_back = format!("-{DAY_START_HOUR} hours");
    let shift = format!("+{DAY_START_HOUR} hours");
    // 端末の時刻へ直してから5時間戻した日付が、その「1日」。
    let date: String = conn.query_row(
        "SELECT date(?1, 'unixepoch', 'localtime', ?2)",
        params![now, shift_back],
        |row| row.get(0),
    )?;
    let (start_at, end_at) = conn.query_row(
        "SELECT CAST(strftime('%s', ?1, ?2, 'utc') AS INTEGER),
                CAST(strftime('%s', ?1, '+1 day', ?2, 'utc') AS INTEGER)",
        params![date, shift],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(DayWindow { start_at, end_at, date })
}

/// 記録をどの判定で遊んだか。同じ曲でも、これが違えば別の行にする。
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DailyRule {
    Builtin(&'static str),
    /// 判定プラグイン。ゲージの種類ごとに記録が分かれる。
    Plugin {
        id: String,
        kind: Option<u16>,
    },
}

impl DailyRule {
    pub fn label(&self) -> String {
        match self {
            Self::Builtin(name) => (*name).to_string(),
            Self::Plugin { id, kind: None } => id.clone(),
            Self::Plugin { id, kind: Some(kind) } => format!("{id} #{kind}"),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DailyJudges {
    pub pgreat: u64,
    pub great: u64,
    pub good: u64,
    pub bad: u64,
    /// 見逃しと空 POOR の合計。
    pub poor: u64,
}

/// 1回のプレイ。
#[derive(Debug, Clone)]
struct Play {
    rule: DailyRule,
    chart_sha256: [u8; 32],
    ln_policy: String,
    double_option: String,
    played_at: i64,
    id: i64,
    clear: ClearType,
    ex_score: u32,
    total_notes: u32,
    max_combo: u32,
    judges: DailyJudges,
    fast: u64,
    slow: u64,
    old_clear: Option<ClearType>,
    old_ex: Option<u32>,
    playtime_seconds: Option<u64>,
}

/// その日の1曲分。同じ曲を何度遊んでも1つ。
#[derive(Debug, Clone, PartialEq)]
pub struct DailyChart {
    pub chart_sha256: [u8; 32],
    pub rule: DailyRule,
    /// その日までに記録が無かった曲。
    pub is_new: bool,
    /// ランプを更新した場合の `(更新前, 更新後)`。初めての曲は `更新前` が `NoPlay`。
    pub lamp: Option<(ClearType, ClearType)>,
    /// EXスコアの伸び。初めての曲には出さない。
    pub score_gain: Option<u32>,
    /// この日の最高のスコア率（0〜100）。
    pub rate: f64,
    /// この日の最後までで届いた一番上のランプ。
    pub clear: ClearType,
}

impl DailyChart {
    fn is_updated(&self) -> bool {
        self.is_new || self.lamp.is_some() || self.score_gain.is_some()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DailyMost {
    pub chart_sha256: [u8; 32],
    pub plays: u64,
}

/// 1日の集計。
#[derive(Debug, Clone, PartialEq)]
pub struct DailySummary {
    pub date: String,
    pub play_count: u64,
    pub clear_count: u64,
    /// 時間を記録していないプレイが1つでもあれば `None`（推測しない）。
    pub playtime_seconds: Option<u64>,
    /// 叩いたノーツ数（PGREAT〜BAD）。
    pub notes: u64,
    pub judges: DailyJudges,
    pub fast: u64,
    pub slow: u64,
    /// 成果の一覧（最大 [`LISTED_CHARTS`]）。
    pub charts: Vec<DailyChart>,
    /// 一覧に入りきらなかった行の数。
    pub more: usize,
    /// true なら更新が無く、`charts` はスコア率の上位。
    pub no_updates: bool,
    pub best_rate: Option<DailyChart>,
    pub max_combo: Option<(u32, [u8; 32])>,
    pub most_played: Option<DailyMost>,
}

/// 読む DB。
#[derive(Debug, Clone)]
struct Source {
    path: PathBuf,
    /// 内蔵ルールの `score.db` は `None`。
    plugin: Option<(String, Option<u16>)>,
}

fn sources(paths: &ProfilePaths) -> Vec<Source> {
    let mut sources = vec![Source { path: paths.score_db.clone(), plugin: None }];
    // プラグインで遊んでいる間の `paths.score_db` は変わらない（profile の score.db）。
    let Ok(plugins) = std::fs::read_dir(paths.root_dir.join(JUDGES_DIR)) else {
        return sources;
    };
    let mut plugin_sources = Vec::new();
    for plugin in plugins.flatten() {
        let Some(id) = plugin.file_name().to_str().map(str::to_string) else { continue };
        if crate::judge_plugins::validate_plugin_id(&id).is_err() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(plugin.path()) else { continue };
        for file in files.flatten() {
            let Some(name) = file.file_name().to_str().map(str::to_string) else { continue };
            let Some(kind) = plugin_db_kind(&name) else { continue };
            plugin_sources.push(Source { path: file.path(), plugin: Some((id.clone(), kind)) });
        }
    }
    // 種類ごとの DB を先に読み、分ける前の `score.db` に残る同じ記録を捨てる。
    plugin_sources.sort_by(|a, b| {
        let key = |s: &Source| {
            let (id, kind) = s.plugin.clone().unwrap_or_default();
            (id, kind.is_none(), kind, s.path.clone())
        };
        key(a).cmp(&key(b))
    });
    sources.extend(plugin_sources);
    sources
}

/// プラグインの記録の DB なら、ゲージの種類を返す。`score.db`、`score.kind-<id>.db`、
/// 版が変わって移した `score.rev<N>.db` を読み、分ける前のバックアップは読まない。
fn plugin_db_kind(name: &str) -> Option<Option<u16>> {
    let body = name.strip_prefix("score.")?.strip_suffix("db")?;
    if body.starts_with("before-") {
        return None;
    }
    let kind = body
        .split('.')
        .find_map(|part| part.strip_prefix("kind-"))
        .and_then(|id| id.parse::<u16>().ok());
    Some(kind)
}

fn open_read_only(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(conn)
}

fn columns(conn: &Connection) -> Result<HashSet<String>> {
    let mut statement = conn.prepare("PRAGMA table_info(score_history)")?;
    let names =
        statement.query_map([], |row| row.get::<_, String>(1))?.collect::<rusqlite::Result<_>>()?;
    Ok(names)
}

fn read_plays(source: &Source, window: &DayWindow, plays: &mut Vec<Play>) -> Result<()> {
    let conn = open_read_only(&source.path)?;
    let columns = columns(&conn)?;
    // 古いままの DB（開いていないプラグインの記録）は、無い列を「分からない」として読む。
    if !columns.contains("old_ex_score") || !columns.contains("source_kind") {
        return Ok(());
    }
    let has_details: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master
         WHERE type = 'table' AND name = 'score_history_play_details')",
        [],
        |row| row.get(0),
    )?;
    // 同じプレイを別の判定で採点した行は、数えない（古いままの DB には表が無い）。
    let has_other_rules = conn.prepare("SELECT 1 FROM score_history_other_rules LIMIT 0").is_ok();
    let other_rules = if has_other_rules {
        "AND h.id NOT IN (SELECT score_history_id FROM score_history_other_rules)"
    } else {
        ""
    };
    let (playtime, join, downloaded) = if has_details {
        (
            "d.playtime_seconds",
            "LEFT JOIN score_history_play_details AS d ON d.score_history_id = h.id",
            "AND COALESCE(d.downloaded, 0) = 0",
        )
    } else {
        ("NULL", "", "")
    };
    let mut statement = conn.prepare(&format!(
        "SELECT chart_sha256, ln_policy, double_option, rule_mode, played_at, id, clear_type,
                ex_score, total_notes, max_combo,
                fast_pgreat, slow_pgreat, fast_great, slow_great, fast_good, slow_good,
                fast_bad, slow_bad, fast_poor, slow_poor, fast_empty_poor, slow_empty_poor,
                old_clear_type, old_ex_score, {playtime}, gauge_option
         FROM score_history AS h {join}
         WHERE source_kind = 'Local' AND autoplay = 0 AND played_at >= ?1 AND played_at < ?2
               {downloaded} {other_rules}"
    ))?;
    let mut rows = statement.query(params![window.start_at, window.end_at])?;
    while let Some(row) = rows.next()? {
        let count = |index: usize| row.get::<_, u64>(index);
        let rule = match &source.plugin {
            None => DailyRule::Builtin(
                RuleMode::from_str_opt(&row.get::<_, String>(3)?)
                    .unwrap_or_default()
                    .display_name(),
            ),
            Some((id, kind)) => {
                // 分ける前の `score.db` の行は、残っている `gauge_option` が種類を示す。
                let kind = kind.or_else(|| {
                    row.get::<_, String>(25)
                        .ok()?
                        .strip_prefix(super::judge_plugin_records::GAUGE_KIND_OPTION_PREFIX)?
                        .parse()
                        .ok()
                });
                DailyRule::Plugin { id: id.clone(), kind }
            }
        };
        // EARLY/LATE の内訳は PGREAT を除く。空 POOR は押し損じなので割合に入れない。
        let fast = count(12)? + count(14)? + count(16)? + count(18)?;
        let slow = count(13)? + count(15)? + count(17)? + count(19)?;
        plays.push(Play {
            rule,
            chart_sha256: hex_to_hash::<32>(&row.get::<_, String>(0)?)?,
            ln_policy: row.get(1)?,
            double_option: row.get(2)?,
            played_at: row.get(4)?,
            id: row.get(5)?,
            clear: clear_type(&row.get::<_, String>(6)?),
            ex_score: row.get(7)?,
            total_notes: row.get(8)?,
            max_combo: row.get(9)?,
            judges: DailyJudges {
                pgreat: count(10)? + count(11)?,
                great: count(12)? + count(13)?,
                good: count(14)? + count(15)?,
                bad: count(16)? + count(17)?,
                poor: count(18)? + count(19)? + count(20)? + count(21)?,
            },
            fast,
            slow,
            old_clear: row.get::<_, Option<String>>(22)?.as_deref().map(clear_type),
            old_ex: row.get(23)?,
            playtime_seconds: row.get(24)?,
        });
    }
    Ok(())
}

fn clear_type(value: &str) -> ClearType {
    ClearType::from_label(value).unwrap_or(ClearType::NoPlay)
}

fn is_cleared(clear: ClearType) -> bool {
    !matches!(clear, ClearType::NoPlay | ClearType::Failed)
}

/// `window` の1日を集計する。profile の `score.db` が読めなければエラー。
/// 読めないプラグインの DB は飛ばす。
pub fn load_daily_summary(paths: &ProfilePaths, window: &DayWindow) -> Result<DailySummary> {
    let mut plays = Vec::new();
    let mut seen = HashSet::new();
    for source in sources(paths) {
        let mut read = Vec::new();
        match read_plays(&source, window, &mut read) {
            Ok(()) => {}
            Err(error) if source.plugin.is_some() => {
                tracing::warn!(%error, path = %source.path.display(), "failed to read judge plugin records for the daily result");
                continue;
            }
            Err(error) => return Err(error),
        }
        if source.plugin.is_some() {
            read.retain(|play| {
                seen.insert((
                    play.rule.clone(),
                    play.chart_sha256,
                    play.id,
                    play.played_at,
                    play.ex_score,
                ))
            });
        }
        plays.extend(read);
    }
    plays.sort_by_key(|play| (play.played_at, play.id));
    Ok(summarize(window.date.clone(), &plays))
}

struct ChartDay {
    chart_sha256: [u8; 32],
    rule: DailyRule,
    old_clear: Option<ClearType>,
    old_ex: Option<u32>,
    clear: ClearType,
    ex_score: u32,
    rate: f64,
}

impl ChartDay {
    fn finish(self) -> DailyChart {
        // 更新前が無い = その日の最初のプレイより前に記録が無い。
        let is_new = self.old_clear.is_none();
        let before = self.old_clear.unwrap_or(ClearType::NoPlay);
        let lamp = (self.clear as u8 > before as u8 && is_cleared(self.clear))
            .then_some((before, self.clear));
        let score_gain = self
            .old_ex
            .filter(|_| !is_new)
            .and_then(|old| self.ex_score.checked_sub(old))
            .filter(|gain| *gain > 0);
        DailyChart {
            chart_sha256: self.chart_sha256,
            rule: self.rule,
            is_new,
            lamp,
            score_gain,
            rate: self.rate,
            clear: self.clear,
        }
    }
}

fn summarize(date: String, plays: &[Play]) -> DailySummary {
    let mut judges = DailyJudges::default();
    let (mut fast, mut slow, mut clear_count) = (0, 0, 0);
    let mut playtime = Some(0_u64);
    let mut order = Vec::new();
    let mut days: HashMap<(DailyRule, [u8; 32], &str, &str), ChartDay> = HashMap::new();
    // 曲ごとの回数と、最後に遊んだ順番。
    let mut counts: HashMap<[u8; 32], (u64, usize)> = HashMap::new();
    let mut max_combo: Option<(u32, [u8; 32])> = None;
    for (index, play) in plays.iter().enumerate() {
        judges.pgreat += play.judges.pgreat;
        judges.great += play.judges.great;
        judges.good += play.judges.good;
        judges.bad += play.judges.bad;
        judges.poor += play.judges.poor;
        fast += play.fast;
        slow += play.slow;
        clear_count += u64::from(is_cleared(play.clear));
        playtime = playtime.zip(play.playtime_seconds).map(|(total, seconds)| total + seconds);
        let count = counts.entry(play.chart_sha256).or_default();
        *count = (count.0 + 1, index);
        if max_combo.is_none_or(|(combo, _)| play.max_combo > combo) && play.max_combo > 0 {
            max_combo = Some((play.max_combo, play.chart_sha256));
        }
        let rate = if play.total_notes == 0 {
            0.0
        } else {
            f64::from(play.ex_score) * 50.0 / f64::from(play.total_notes)
        };
        let key = (
            play.rule.clone(),
            play.chart_sha256,
            play.ln_policy.as_str(),
            play.double_option.as_str(),
        );
        let day = days.entry(key.clone()).or_insert_with(|| {
            order.push(key);
            ChartDay {
                chart_sha256: play.chart_sha256,
                rule: play.rule.clone(),
                old_clear: play.old_clear,
                old_ex: play.old_ex,
                clear: play.old_clear.unwrap_or(ClearType::NoPlay),
                ex_score: play.old_ex.unwrap_or(0),
                rate,
            }
        });
        if play.clear as u8 > day.clear as u8 {
            day.clear = play.clear;
        }
        day.ex_score = day.ex_score.max(play.ex_score);
        day.rate = day.rate.max(rate);
    }

    let charts: Vec<DailyChart> =
        order.iter().filter_map(|key| days.remove(key)).map(ChartDay::finish).collect();
    let mut by_rate = charts.clone();
    by_rate.sort_by(|a, b| b.rate.total_cmp(&a.rate));
    let best_rate = by_rate.first().cloned();

    let mut updated: Vec<DailyChart> = charts.into_iter().filter(DailyChart::is_updated).collect();
    // ランプ更新が先（上のランプほど上）、次にスコアの伸びが大きい順。
    updated
        .sort_by_key(|chart| Reverse((chart.lamp.map(|(_, after)| after as u8), chart.score_gain)));
    let no_updates = updated.is_empty() && !by_rate.is_empty();
    let mut listed = if no_updates { by_rate } else { updated };
    let more = listed.len().saturating_sub(LISTED_CHARTS);
    listed.truncate(LISTED_CHARTS);

    let most_played = counts
        .iter()
        .max_by_key(|(_, count)| **count)
        .map(|(sha, (plays, _))| DailyMost { chart_sha256: *sha, plays: *plays });

    DailySummary {
        date,
        play_count: plays.len() as u64,
        clear_count,
        playtime_seconds: playtime,
        notes: judges.pgreat + judges.great + judges.good + judges.bad,
        judges,
        fast,
        slow,
        charts: listed,
        more,
        no_updates,
        best_rate,
        max_combo,
        most_played,
    }
}

#[cfg(test)]
#[path = "daily_result/tests.rs"]
mod tests;
