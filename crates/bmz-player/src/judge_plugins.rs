//! 判定プラグイン（`data/judges/<id>.wasm`）の探し方と、設定での選び方。
//!
//! プラグインの読み込み・実行は `bmz-judge-plugin` の仕事。ここは「どのファイルがあるか」
//! と「どれを選んでいるか」だけを扱う（Issue #90）。

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use bmz_gameplay::rule::RuleMode;

use crate::config::profile_config::{JudgeSelection, PlayDefaultsConfig};
use crate::paths::AppPaths;

/// データフォルダの下の、プラグインを置くフォルダ名。
pub const JUDGES_DIR_NAME: &str = "judges";
/// プラグインファイルの拡張子。
pub const PLUGIN_EXTENSION: &str = "wasm";
const PLUGIN_ID_MAX_LEN: usize = 48;

/// `<data_dir>/judges`。
pub fn judges_dir(paths: &AppPaths) -> PathBuf {
    paths.data_dir.join(JUDGES_DIR_NAME)
}

/// プラグイン id の決まり：小文字・数字・`-` だけ、1〜48 文字、先頭と末尾は `-` にしない。
/// パスの一部に使うので、`/` `.` `..` などは通さない。
pub fn validate_plugin_id(id: &str) -> Result<()> {
    if id.is_empty() {
        bail!("judge plugin id must not be empty");
    }
    if id.len() > PLUGIN_ID_MAX_LEN {
        bail!("judge plugin id must be {PLUGIN_ID_MAX_LEN} bytes or less");
    }
    if !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        bail!("judge plugin id may only contain lowercase ASCII letters, digits and '-'");
    }
    if id.starts_with('-') || id.ends_with('-') {
        bail!("judge plugin id must not start or end with '-'");
    }
    Ok(())
}

/// `data/judges/` で見つけたプラグインのファイル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JudgePluginFile {
    pub id: String,
    pub path: PathBuf,
}

/// `dir` の `*.wasm` を id 順に並べて返す。
///
/// id の決まりに合わない名前・フォルダ・読めないものは飛ばす（フォルダが無ければ空）。
pub fn list_plugin_files(dir: &Path) -> Vec<JudgePluginFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<JudgePluginFile> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !entry.file_type().ok()?.is_file() {
                return None;
            }
            if path.extension().and_then(|e| e.to_str()) != Some(PLUGIN_EXTENSION) {
                return None;
            }
            let id = path.file_stem()?.to_str()?.to_string();
            validate_plugin_id(&id).ok()?;
            Some(JudgePluginFile { id, path })
        })
        .collect();
    files.sort_by(|a, b| a.id.cmp(&b.id));
    files
}

/// 今のデータフォルダにあるプラグインの id。見つからなければ空。
pub fn installed_plugin_ids() -> Vec<String> {
    let Ok(paths) = crate::paths::resolve_app_paths() else {
        return Vec::new();
    };
    list_plugin_files(&judges_dir(&paths)).into_iter().map(|f| f.id).collect()
}

/// 設定した判定を、実際に使うものへ解決した結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JudgeChoice {
    Builtin(RuleMode),
    Plugin(JudgePluginFile),
    /// プラグインを選んでいるが、ファイルが無い。プレイは始めない（「プラグインが要ります」）。
    MissingPlugin(String),
}

/// 設定の判定を、`data/judges/` の中身に照らして解決する。
pub fn resolve_judge_choice(play: &PlayDefaultsConfig, dir: &Path) -> JudgeChoice {
    match play.judge_selection() {
        JudgeSelection::Builtin(mode) => JudgeChoice::Builtin(mode),
        JudgeSelection::Plugin(id) => list_plugin_files(dir)
            .into_iter()
            .find(|f| f.id == id)
            .map_or(JudgeChoice::MissingPlugin(id), JudgeChoice::Plugin),
    }
}

/// 選曲画面が成績を読む先。内蔵ルールなら `score.db` と選んでいるルール、プラグインなら
/// `judges/<id>/score.db` と一定の区分（beatoraja。記録の保存と同じ）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectScoreSource {
    pub score_db: PathBuf,
    pub rule_mode: RuleMode,
    pub plugin: Option<String>,
}

pub fn select_score_source(
    profile_paths: &crate::paths::ProfilePaths,
    play: &PlayDefaultsConfig,
) -> SelectScoreSource {
    if let Some(id) = &play.judge_plugin {
        match crate::storage::judge_plugin_records::plugin_score_db_for_view(profile_paths, id) {
            Ok(score_db) => {
                return SelectScoreSource {
                    score_db,
                    rule_mode: RuleMode::Beatoraja,
                    plugin: Some(id.clone()),
                };
            }
            Err(error) => {
                tracing::warn!(plugin = %id, %error, "judge plugin records are unavailable for select");
            }
        }
    }
    SelectScoreSource {
        score_db: profile_paths.score_db.clone(),
        rule_mode: play.rule_mode,
        plugin: None,
    }
}

/// BMZ メニューの「判定プラグイン」を 1 つ進める・戻す。
/// 並び：なし（内蔵ルール）→ `ids` の順 →（一周して）なし。
/// 選んでいるプラグインが `ids` に無い（ファイルが消えた）ときは、先頭か末尾へ移る。
pub fn cycle_plugin_choice(current: Option<&str>, ids: &[String], forward: bool) -> Option<String> {
    let position = match current {
        None => 0,
        Some(id) => ids.iter().position(|v| v == id).map_or(0, |i| i + 1),
    };
    let len = ids.len() + 1;
    let next = if forward { (position + 1) % len } else { (position + len - 1) % len };
    next.checked_sub(1).map(|i| ids[i].clone())
}

/// BMZ メニューに出す値。`None` は内蔵ルールを使うので「OFF」。
pub fn format_plugin_choice(current: Option<&str>, ids: &[String]) -> String {
    match current {
        None => "OFF".to_string(),
        Some(id) if ids.iter().any(|v| v == id) => id.to_string(),
        Some(id) => format!("{id} (missing)"),
    }
}

/// CLI の `--judge` の値を解釈する。
/// `beatoraja` / `lr2oraja` / `dx`（大小文字を区別しない）か `plugin:<id>`。
pub fn parse_judge_selection(value: &str) -> Result<JudgeSelection> {
    let lower = value.to_ascii_lowercase();
    match lower.as_str() {
        "beatoraja" => Ok(JudgeSelection::Builtin(RuleMode::Beatoraja)),
        "lr2oraja" => Ok(JudgeSelection::Builtin(RuleMode::Lr2Oraja)),
        "dx" => Ok(JudgeSelection::Builtin(RuleMode::Dx)),
        _ => match lower.strip_prefix("plugin:") {
            Some(id) => {
                validate_plugin_id(id)?;
                Ok(JudgeSelection::Plugin(id.to_string()))
            }
            None => bail!("invalid --judge: {value}; expected beatoraja, lr2oraja, dx, plugin:ID"),
        },
    }
}

/// `.wasm` の内容の SHA-256（16 進）。記録・リプレイの印と同じ形。
pub fn wasm_sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// プラグインのファイルを読み込み、検査して使える形にする。
///
/// 失敗しても本体は落ちない。エラーは画面に出す文字列（「プラグインでエラー」）で返す。
pub fn load_plugin_rule(
    file: &JudgePluginFile,
) -> Result<std::sync::Arc<bmz_gameplay::plugin_rule::PluginRule>, String> {
    let limits = bmz_judge_plugin::Limits::default();
    let metadata = std::fs::metadata(&file.path).map_err(|e| format!("{}: {e}", file.id))?;
    if metadata.len() > limits.max_module_bytes as u64 {
        return Err(format!("{}: file is too large", file.id));
    }
    let bytes = std::fs::read(&file.path).map_err(|e| format!("{}: {e}", file.id))?;
    let sha256 = wasm_sha256_hex(&bytes);
    let runtime = bmz_judge_plugin::WasmiRuntime::new(limits);
    bmz_gameplay::plugin_rule::PluginRule::load(&file.id, &bytes, &sha256, &runtime)
        .map_err(|e| format!("{}: {e}", file.id))
}

/// テスト用：`fixed_window.wat`（決まった幅で判定するだけの小さいプラグイン）。
#[cfg(test)]
pub(crate) mod test_support {
    use std::sync::Arc;

    use bmz_gameplay::plugin_rule::PluginRule;

    pub(crate) const FIXED_WINDOW_WAT: &str =
        include_str!("../../bmz-judge-plugin/tests/plugins/fixed_window.wat");

    pub(crate) fn plugin_rule_from_wat(id: &str, wat: &str) -> Arc<PluginRule> {
        let wasm = wat::parse_str(wat).unwrap();
        let runtime = bmz_judge_plugin::WasmiRuntime::new(bmz_judge_plugin::Limits::default());
        PluginRule::load(id, &wasm, "test-sha256", &runtime).unwrap()
    }

    pub(crate) fn fixed_window_rule() -> Arc<PluginRule> {
        plugin_rule_from_wat("fixed-window", FIXED_WINDOW_WAT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::profile_config::ProfileConfig;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn plugin_id_accepts_only_path_safe_names() {
        for ok in ["osu", "iidx-like", "a1", "0"] {
            assert!(validate_plugin_id(ok).is_ok(), "{ok}");
        }
        for bad in ["", "Osu", "a_b", "a.b", "../x", "a/b", "-a", "a-", "日本", &"a".repeat(49)] {
            assert!(validate_plugin_id(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn list_plugin_files_keeps_valid_wasm_files_sorted() {
        let dir = std::env::temp_dir().join(format!("bmz-judges-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder.wasm")).unwrap();
        for name in ["zeta.wasm", "alpha.wasm", "Bad.wasm", "note.txt", "a_b.wasm"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let listed: Vec<String> = list_plugin_files(&dir).into_iter().map(|f| f.id).collect();
        assert_eq!(listed, ids(&["alpha", "zeta"]));
        assert!(list_plugin_files(&dir.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cycle_walks_off_then_plugins_and_wraps() {
        let list = ids(&["a", "b"]);
        assert_eq!(cycle_plugin_choice(None, &list, true).as_deref(), Some("a"));
        assert_eq!(cycle_plugin_choice(Some("a"), &list, true).as_deref(), Some("b"));
        assert_eq!(cycle_plugin_choice(Some("b"), &list, true), None);
        assert_eq!(cycle_plugin_choice(None, &list, false).as_deref(), Some("b"));
        assert_eq!(cycle_plugin_choice(Some("a"), &list, false), None);
        assert_eq!(cycle_plugin_choice(None, &[], true), None);
        assert_eq!(cycle_plugin_choice(None, &[], false), None);
        // 消えたプラグインを選んでいるときは「なし」から数え直す。
        assert_eq!(cycle_plugin_choice(Some("gone"), &list, true).as_deref(), Some("a"));
    }

    #[test]
    fn select_reads_the_selected_judge_records() {
        let dir = std::env::temp_dir().join(format!("bmz-select-source-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = crate::paths::ProfilePaths {
            root_dir: dir.clone(),
            profile_toml: dir.join("profile.toml"),
            collection_db: dir.join("collection.db"),
            score_db: dir.join("score.db"),
            network_db: dir.join("network.db"),
            replay_dir: dir.join("replay"),
        };
        let mut profile = ProfileConfig::new_default("p", "P", 0);
        profile.play.rule_mode = RuleMode::Lr2Oraja;

        let builtin = select_score_source(&paths, &profile.play);
        assert_eq!(builtin.score_db, dir.join("score.db"));
        assert_eq!((builtin.rule_mode, builtin.plugin), (RuleMode::Lr2Oraja, None));
        assert!(!dir.join("judges").exists(), "a built-in rule creates nothing");

        profile.play.judge_plugin = Some("osu".into());
        let plugin = select_score_source(&paths, &profile.play);
        assert_eq!(plugin.score_db, dir.join("judges/osu/score.db"));
        assert_eq!(plugin.rule_mode, RuleMode::Beatoraja, "same bucket as the saved records");
        assert_eq!(plugin.plugin.as_deref(), Some("osu"));
        // まだ記録が無くても、空の DB を読める。
        let db = crate::storage::score_db::ScoreDatabase::open_read_only(&plugin.score_db).unwrap();
        assert!(db.recent_history(10, 0).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn format_marks_missing_plugin() {
        let list = ids(&["a"]);
        assert_eq!(format_plugin_choice(None, &list), "OFF");
        assert_eq!(format_plugin_choice(Some("a"), &list), "a");
        assert_eq!(format_plugin_choice(Some("gone"), &list), "gone (missing)");
    }

    #[test]
    fn selection_round_trips_and_keeps_builtin_rule() {
        let mut play = ProfileConfig::new_default("p", "P", 0).play;
        play.rule_mode = RuleMode::Lr2Oraja;
        play.additional_rules = vec![RuleMode::Beatoraja];
        assert_eq!(play.judge_selection(), JudgeSelection::Builtin(RuleMode::Lr2Oraja));

        play.set_judge_selection(JudgeSelection::Plugin("osu".into()));
        assert_eq!(play.judge_selection(), JudgeSelection::Plugin("osu".into()));
        assert_eq!(play.rule_mode, RuleMode::Lr2Oraja);

        play.set_judge_selection(JudgeSelection::Builtin(RuleMode::Dx));
        assert_eq!(play.judge_plugin, None);
        assert_eq!(play.rule_mode, RuleMode::Dx);
    }

    #[test]
    fn resolve_reports_missing_plugin() {
        let dir = std::env::temp_dir().join(format!("bmz-judges-resolve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("osu.wasm"), b"x").unwrap();
        let mut play = ProfileConfig::new_default("p", "P", 0).play;
        assert_eq!(resolve_judge_choice(&play, &dir), JudgeChoice::Builtin(RuleMode::Beatoraja));
        play.set_judge_selection(JudgeSelection::Plugin("osu".into()));
        assert!(
            matches!(resolve_judge_choice(&play, &dir), JudgeChoice::Plugin(f) if f.id == "osu")
        );
        play.set_judge_selection(JudgeSelection::Plugin("gone".into()));
        assert_eq!(resolve_judge_choice(&play, &dir), JudgeChoice::MissingPlugin("gone".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn judge_option_parses_builtin_and_plugin_values() {
        assert_eq!(
            parse_judge_selection("LR2oraja").unwrap(),
            JudgeSelection::Builtin(RuleMode::Lr2Oraja)
        );
        assert_eq!(parse_judge_selection("dx").unwrap(), JudgeSelection::Builtin(RuleMode::Dx));
        assert_eq!(
            parse_judge_selection("plugin:osu").unwrap(),
            JudgeSelection::Plugin("osu".into())
        );
        assert!(parse_judge_selection("plugin:../x").is_err());
        assert!(parse_judge_selection("plugin:").is_err());
        assert!(parse_judge_selection("osu").is_err());
    }

    #[test]
    fn profile_toml_omits_plugin_when_unset_and_reads_old_files() {
        let play = ProfileConfig::new_default("p", "P", 0).play;
        assert!(!toml::to_string(&play).unwrap().contains("judge_plugin"));
        let mut with_plugin = play.clone();
        with_plugin.judge_plugin = Some("osu".into());
        let text = toml::to_string(&with_plugin).unwrap();
        assert!(text.contains(r#"judge_plugin = "osu""#));
        let back: PlayDefaultsConfig = toml::from_str(&text).unwrap();
        assert_eq!(back.judge_plugin.as_deref(), Some("osu"));
    }
}
