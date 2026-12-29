//! 判定プラグイン（`data/judges/<id>.wasm`）の探し方と、設定での選び方。
//!
//! プラグインの読み込み・実行は `bmz-judge-plugin` の仕事。ここは「どのファイルがあるか」
//! と「どれを選んでいるか」だけを扱う（Issue #90）。

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use bmz_gameplay::rule::RuleMode;

use crate::config::profile_config::{JudgeSelection, PlayDefaultsConfig, ProfileConfig};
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
    /// LN の設定がモードごとに違わないときに使う値。
    pub ln: crate::ln_policy::LnPolicySetting,
    pub modes: crate::config::profile_config::ScoreModes,
    pub plugin: Option<String>,
}

pub fn select_score_source(
    app_paths: &AppPaths,
    profile_paths: &crate::paths::ProfilePaths,
    profile: &ProfileConfig,
) -> SelectScoreSource {
    let play = &profile.play;
    let (ln, modes) = profile.score_modes_with_fallback();
    if let Some(id) = &play.active_judge_plugin {
        let kind = effective_gauge_kind(app_paths, id, play);
        match crate::storage::judge_plugin_records::plugin_score_db_for_view(
            profile_paths,
            id,
            kind,
        ) {
            Ok(score_db) => {
                return SelectScoreSource {
                    score_db,
                    ln,
                    modes: modes.with_rule(RuleMode::Beatoraja),
                    plugin: Some(id.clone()),
                };
            }
            Err(error) => {
                tracing::warn!(plugin = %id, %error, "judge plugin records are unavailable for select");
            }
        }
    }
    SelectScoreSource { score_db: profile_paths.score_db.clone(), ln, modes, plugin: None }
}

/// プレイ中・プレイ開始前の自己ベストやターゲットを読む先。内蔵ルールのプレイなら `None`
/// （内蔵ルールの `score.db` と、渡した鍵のまま）。判定プラグインのプレイなら、そのプラグイン
/// （と使うゲージの種類）の記録先と、区分が一定（beatoraja。記録の保存と同じ）の鍵。
/// 内蔵ルールの記録に代わりに読むことはしない（別の判定ルールの成績が混ざるため）。
pub fn play_score_source(
    profile_paths: &crate::paths::ProfilePaths,
    plugin: Option<&bmz_gameplay::plugin_rule::PluginRule>,
    key: crate::storage::score_db::ScoreKey,
) -> Result<Option<(PathBuf, crate::storage::score_db::ScoreKey)>> {
    let Some(rule) = plugin else {
        return Ok(None);
    };
    let path = crate::storage::judge_plugin_records::plugin_score_db_for_view(
        profile_paths,
        rule.id(),
        rule.selected_gauge_kind().map(|kind| kind.id),
    )?;
    Ok(Some((path, key.with_rule_mode(RuleMode::Beatoraja))))
}

/// プラグインが宣言したゲージの種類（`id` の一覧と既定の `id`）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct DeclaredGaugeKinds {
    ids: Vec<u16>,
    default_id: u16,
}

type KindCacheKey = (PathBuf, u64, Option<std::time::SystemTime>);
static GAUGE_KIND_CACHE: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<KindCacheKey, Option<DeclaredGaugeKinds>>>,
> = std::sync::OnceLock::new();

/// `data/judges/<id>.wasm` の宣言。ファイルの大きさと更新時刻ごとに 1 回だけ読み込む
/// （選曲の成績の読み先を決めるたびに、プラグインを読み込み直さないため）。
/// ファイルが無い・読み込めないときは `None`。
fn declared_gauge_kinds(app_paths: &AppPaths, id: &str) -> Option<DeclaredGaugeKinds> {
    let file = list_plugin_files(&judges_dir(app_paths)).into_iter().find(|f| f.id == id)?;
    let metadata = std::fs::metadata(&file.path).ok()?;
    let key = (file.path.clone(), metadata.len(), metadata.modified().ok());
    let cache = GAUGE_KIND_CACHE.get_or_init(Default::default);
    if let Some(hit) = cache.lock().ok()?.get(&key) {
        return hit.clone();
    }
    let declared = load_plugin_rule(&file).ok().map(|rule| {
        let kinds = &rule.profile().gauge_kinds;
        DeclaredGaugeKinds {
            ids: kinds.iter().map(|k| k.id).collect(),
            default_id: kinds
                .get(rule.profile().default_gauge_kind)
                .or_else(|| kinds.first())
                .map_or(0, |k| k.id),
        }
    });
    cache.lock().ok()?.insert(key, declared.clone());
    declared
}

/// 選曲が今使うゲージの種類の `id`（記録の保存と同じ決め方）。保存してある種類がプラグインの
/// 一覧にあればそれ、無ければ既定の種類。種類を宣言しないプラグインは `None`。
/// プラグインを読み込めないときは、保存してある種類をそのまま使う。
pub fn effective_gauge_kind(
    app_paths: &AppPaths,
    id: &str,
    play: &PlayDefaultsConfig,
) -> Option<u16> {
    let saved = play.plugin_gauge_kinds.get(id).copied();
    match declared_gauge_kinds(app_paths, id) {
        Some(declared) if declared.ids.is_empty() => None,
        Some(declared) => {
            Some(saved.filter(|k| declared.ids.contains(k)).unwrap_or(declared.default_id))
        }
        None => saved,
    }
}

/// CLI の `--judge` の値を解釈する。
/// `beatoraja` / `lr2oraja` / `nantoka-mania` / `lr2`（大小文字を区別しない）か `plugin:<id>`。
/// `dx` は `nantoka-mania` の別名。
pub fn parse_judge_selection(value: &str) -> Result<JudgeSelection> {
    let lower = value.to_ascii_lowercase();
    match lower.as_str() {
        "beatoraja" => Ok(JudgeSelection::Builtin(RuleMode::Beatoraja)),
        "lr2oraja" => Ok(JudgeSelection::Builtin(RuleMode::Lr2Oraja)),
        "nantoka-mania" | "nantokamania" | "dx" => {
            Ok(JudgeSelection::Builtin(RuleMode::NantokaMania))
        }
        "lr2" => Ok(JudgeSelection::Builtin(RuleMode::Lr2)),
        _ => match lower.strip_prefix("plugin:") {
            Some(id) => {
                validate_plugin_id(id)?;
                Ok(JudgeSelection::Plugin(id.to_string()))
            }
            None => {
                bail!(
                    "invalid --judge: {value}; expected beatoraja, lr2oraja, nantoka-mania, lr2, plugin:ID"
                )
            }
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

/// 入れてあるプラグインが、記録したときと同じ `.wasm` か（動画出力を始める前の確認）。合わないときは、画面に出す理由を返す。
pub fn ensure_installed_plugin_matches(
    dir: &Path,
    plugin_id: &str,
    wasm_sha256: &str,
) -> Result<(), String> {
    let file = list_plugin_files(dir)
        .into_iter()
        .find(|file| file.id == plugin_id)
        .ok_or_else(|| format!("judge plugin '{plugin_id}' is not installed"))?;
    let installed = std::fs::read(&file.path)
        .map(|bytes| wasm_sha256_hex(&bytes))
        .map_err(|error| format!("judge plugin '{plugin_id}' cannot be read: {error}"))?;
    if installed != wasm_sha256 {
        return Err(format!(
            "judge plugin '{plugin_id}' differs from the one that recorded this play"
        ));
    }
    Ok(())
}

/// プラグインのリプレイを、同じプラグイン・同じ版・同じ `.wasm`、記録したゲージの種類で採点するために読み込む。
/// 内蔵ルールのリプレイは `Ok(None)`。合わないときは、画面に出す理由を返す。
pub fn load_replay_plugin_rule(
    replay: &crate::storage::replay::ReplayFile,
) -> Result<Option<std::sync::Arc<bmz_gameplay::plugin_rule::PluginRule>>, String> {
    let Some(recorded) = &replay.judge_plugin else { return Ok(None) };
    let file = crate::storage::replay::replay_judge_plugin_file(replay)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "judge plugin is missing".to_string())?;
    let rule = load_plugin_rule(&file)?;
    if rule.rule_revision() != recorded.rule_revision {
        return Err(format!(
            "judge plugin '{}' has rule_revision {} but the replay was recorded with {}",
            recorded.plugin_id,
            rule.rule_revision(),
            recorded.rule_revision
        ));
    }
    // 記録したゲージの種類で採点する。種類が無くなったプラグインでは、結果が変わるので止める。
    if let Some(kind) = recorded.gauge_kind {
        rule.set_gauge_kind(Some(kind)).map_err(|error| {
            format!("judge plugin '{}' cannot replay this record: {error}", recorded.plugin_id)
        })?;
    }
    Ok(Some(rule))
}

/// 選曲で選んだゲージの種類（プラグインごとに保存）を、読み込んだプラグインに渡す。
/// 保存が無い・一覧に無い id（プラグインの更新で消えた）は、既定の種類のままにする。
pub fn apply_saved_gauge_kind(
    rule: &bmz_gameplay::plugin_rule::PluginRule,
    play: &PlayDefaultsConfig,
) {
    let Some(&kind) = play.plugin_gauge_kinds.get(rule.id()) else {
        return;
    };
    if let Err(error) = rule.set_gauge_kind(Some(kind)) {
        tracing::warn!(plugin = %rule.id(), %error, "saved gauge kind is not available");
    }
}

/// 「採点するルール」に入れた判定プラグインを、プレイごとに読み込み直す（状態をプレイごとに別にするため）。
///
/// ファイルが無い・読み込めないプラグインも枠は残し、理由を持たせる（その追加ルールだけ止める）。
/// 選んだゲージの種類がプラグインの一覧に無い（プラグインの更新で消えた）ときは、既定の種類にする。
pub fn load_additional_plugins(
    play: &PlayDefaultsConfig,
    dir: &Path,
) -> Vec<crate::screens::play_session::AdditionalPluginSlot> {
    let files = list_plugin_files(dir);
    play.additional_plugin_rules()
        .into_iter()
        .map(|(id, gauge_kind)| {
            let rule = match files.iter().find(|f| f.id == id) {
                None => Err(format!("{id}: missing")),
                Some(file) => load_plugin_rule(file).inspect(|rule| {
                    if let Err(error) = rule.set_gauge_kind(gauge_kind) {
                        tracing::warn!(plugin = %id, %error, "additional rule gauge kind is not available");
                    }
                }),
            };
            if let Err(error) = &rule {
                tracing::warn!(plugin = %id, %error, "additional rule judge plugin is unavailable");
            }
            crate::screens::play_session::AdditionalPluginSlot { id: id.to_owned(), rule }
        })
        .collect()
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

    /// ゲージの種類を 2 つ宣言するプラグイン（id 11 = 既定、id 12 = 0 で失敗する型）。
    pub(crate) fn gauge_kinds_rule(id: &str) -> Arc<PluginRule> {
        plugin_rule_from_wat(id, &gauge_kinds_wat())
    }

    /// `gauge_kinds_rule` の WAT（ファイルに書き出して、`data/judges` に置くテスト用）。
    pub(crate) fn gauge_kinds_wat() -> String {
        let word = |i: usize, v: i32| format!("(call $w (i32.const {i}) (i32.const {v}))");
        let mut words = vec![word(64, 2), word(65, 0)];
        let kinds = [
            [(6, 11), (7, 2), (8, 2000), (9, 0), (10, 10000), (11, 8000), (12, 0), (13, 0)],
            [(6, 12), (7, 3), (8, 10000), (9, 0), (10, 10000), (11, 0), (12, 1), (13, 0)],
        ];
        for (i, kind) in kinds.iter().enumerate() {
            for (j, v) in kind {
                words.push(word(64 + 8 + i * 22 + j, *v));
            }
            for (j, v) in [100, 100, 50, -200, -400, -100].into_iter().enumerate() {
                words.push(word(64 + 8 + i * 22 + 15 + j, v));
            }
        }
        let marker = "(call $w (i32.const 54) (i32.const 56))";
        let names = [(0, "Soft"), (1, "Strict")]
            .map(|(i, n)| format!("(data (i32.const {}) \"{n}\")", 2048 + 256 + (8 + i * 22) * 4));
        let wat = FIXED_WINDOW_WAT.replace(marker, &format!("{marker}\n{}", words.join("\n")));
        wat.replacen(
            "(memory (export \"memory\") 1)",
            &format!("(memory (export \"memory\") 1)\n{}", names.join("\n")),
            1,
        )
    }

    /// 押下の出来事で fuel を使い切る（無限ループする）プラグイン。実行の失敗を作るためのもの。
    pub(crate) fn looping_press_rule(id: &str) -> Arc<PluginRule> {
        let looping = FIXED_WINDOW_WAT.replace(
            "(if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
            "(if (i32.eq (local.get $kind) (i32.const 2)) (then (loop $l (br $l))))\n    (if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
        );
        assert_ne!(looping, FIXED_WINDOW_WAT);
        plugin_rule_from_wat(id, &looping)
    }

    /// どの出来事でも、数えるだけの繰り返しを `iterations` 回してから `fixed_window` と同じに答えるプラグイン
    /// （1 回の呼び出しの fuel を使い切る近くまで使う、重いプラグインの計測用）。
    pub(crate) fn burning_rule(id: &str, iterations: u32) -> Arc<PluginRule> {
        let burn = format!(
            "(local.set $d (i32.const 0)) (block $b (loop $l (br_if $b (i32.ge_u (local.get $d) (i32.const {iterations}))) (local.set $d (i32.add (local.get $d) (i32.const 1))) (br $l)))\n    (if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))"
        );
        let wat = FIXED_WINDOW_WAT.replace(
            "(if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))",
            &burn,
        );
        assert_ne!(wat, FIXED_WINDOW_WAT);
        plugin_rule_from_wat(id, &wat)
    }

    pub(crate) fn fixed_window_rule() -> Arc<PluginRule> {
        plugin_rule_from_wat("fixed-window", FIXED_WINDOW_WAT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::profile_config::{AdditionalRule, ProfileConfig};
    use std::sync::Arc;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn additional_plugins_load_fresh_each_time_and_keep_failures_as_slots() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("osu.wasm"),
            wat::parse_str(test_support::gauge_kinds_wat()).unwrap(),
        )
        .unwrap();
        std::fs::write(dir.path().join("broken.wasm"), b"not wasm").unwrap();
        let mut play = ProfileConfig::new_default("p", "P", 0).play;
        for (id, gauge_kind) in
            [("osu", Some(12)), ("broken", None), ("gone", None), ("osu", None), ("extra", None)]
        {
            play.additional_rules.push(AdditionalRule::Plugin { id: id.into(), gauge_kind });
        }
        // 上限（2）で打ち切り、重複は使わない。読み込めないものも、枠と理由は残る。
        let slots = load_additional_plugins(&play, dir.path());
        assert_eq!(slots.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["osu", "broken"]);
        let osu = slots[0].rule.as_ref().unwrap();
        assert_eq!(osu.selected_gauge_kind().map(|k| k.id), Some(12));
        assert!(slots[1].rule.as_ref().unwrap_err().starts_with("broken:"));
        // 呼ぶたびに別のインスタンス（プレイごとに状態を共有しない）。
        let again = load_additional_plugins(&play, dir.path());
        assert!(!Arc::ptr_eq(osu, again[0].rule.as_ref().unwrap()));
        // ファイルが無い id は missing。
        play.additional_rules =
            vec![AdditionalRule::Plugin { id: "gone".into(), gauge_kind: None }];
        let slots = load_additional_plugins(&play, dir.path());
        assert_eq!(slots[0].rule.as_ref().unwrap_err(), "gone: missing");
        // 一覧に無いゲージの種類は、既定の種類にする。
        play.additional_rules =
            vec![AdditionalRule::Plugin { id: "osu".into(), gauge_kind: Some(99) }];
        let slots = load_additional_plugins(&play, dir.path());
        assert_eq!(slots[0].rule.as_ref().unwrap().selected_gauge_kind().map(|k| k.id), Some(11));
    }

    #[test]
    fn saved_gauge_kind_is_applied_and_unknown_ids_fall_back_to_the_default() {
        use super::test_support::gauge_kinds_rule;
        let mut play = ProfileConfig::new_default("p", "P", 0).play;
        let rule = gauge_kinds_rule("osu");
        // 保存が無ければ既定（先頭）。
        apply_saved_gauge_kind(&rule, &play);
        assert_eq!(rule.selected_gauge_kind().map(|k| k.id), Some(11));
        // 保存した種類を使う。ほかのプラグインの保存は見ない。
        play.plugin_gauge_kinds.insert("other".into(), 11);
        play.plugin_gauge_kinds.insert("osu".into(), 12);
        apply_saved_gauge_kind(&rule, &play);
        assert_eq!(rule.selected_gauge_kind().map(|k| k.id), Some(12));
        // 一覧に無い id は、既定のまま。
        let rule = gauge_kinds_rule("osu");
        play.plugin_gauge_kinds.insert("osu".into(), 99);
        apply_saved_gauge_kind(&rule, &play);
        assert_eq!(rule.selected_gauge_kind().map(|k| k.id), Some(11));
    }

    #[test]
    fn saved_gauge_kinds_round_trip_and_an_empty_map_is_not_written() {
        let mut profile = ProfileConfig::new_default("p", "P", 0);
        let text = toml::to_string(&profile).unwrap();
        assert!(!text.contains("plugin_gauge_kinds"), "{text}");
        profile.play.plugin_gauge_kinds.insert("osu".into(), 12);
        let back: ProfileConfig = toml::from_str(&toml::to_string(&profile).unwrap()).unwrap();
        assert_eq!(back.play.plugin_gauge_kinds.get("osu"), Some(&12));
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

        let app = crate::paths::AppPaths::from_dirs(
            dir.join("res"),
            dir.join("data"),
            dir.join("data/cache"),
            dir.join("data/logs"),
        );
        let builtin = select_score_source(&app, &paths, &profile);
        assert_eq!(builtin.score_db, dir.join("score.db"));
        assert_eq!(builtin.modes, profile.score_modes());
        assert_eq!(builtin.plugin, None);
        assert!(!dir.join("judges").exists(), "a built-in rule creates nothing");

        // 最後に選んだだけでは、成績の読み先は変わらない。
        profile.play.judge_plugin = Some("osu".into());
        assert_eq!(select_score_source(&app, &paths, &profile), builtin);
        profile.play.enter_plugin_mode("osu".into());
        let plugin = select_score_source(&app, &paths, &profile);
        assert_eq!(plugin.score_db, dir.join("judges/osu/score.db"));
        assert_eq!(
            plugin.modes,
            profile.score_modes().with_rule(RuleMode::Beatoraja),
            "same bucket as the saved records"
        );
        assert_eq!(plugin.plugin.as_deref(), Some("osu"));
        // まだ記録が無くても、空の DB を読める。
        let db = crate::storage::score_db::ScoreDatabase::open_read_only(&plugin.score_db).unwrap();
        assert!(db.recent_history(10, 0).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Issue #229: IIDX などのプラグインの成績が、内蔵ルール（LR2oraja など）のプレイの
    /// 自己ベスト・ターゲットに出ない（逆も同じ）。プレイ中の読み先を決める `play_score_source`。
    #[test]
    fn play_reads_only_the_records_of_the_rule_in_use() {
        use crate::storage::score_db::{ScoreDatabase, ScoreKey, fixture_score_record};
        use bmz_core::clear::ClearType;

        let dir = tempfile::tempdir().unwrap();
        let paths = crate::paths::ProfilePaths {
            root_dir: dir.path().to_path_buf(),
            profile_toml: dir.path().join("profile.toml"),
            collection_db: dir.path().join("collection.db"),
            score_db: dir.path().join("score.db"),
            network_db: dir.path().join("network.db"),
            replay_dir: dir.path().join("replay"),
        };
        let chart = [9; 32];
        let key_of = |rule| {
            ScoreKey::new(chart, crate::ln_policy::LnScorePolicy::ForceLn).with_rule_mode(rule)
        };
        let rule = test_support::fixed_window_rule();

        // 内蔵ルールの `score.db`：LR2oraja の自己ベスト 1000。
        crate::storage::migration::migrate_score_db(&paths.score_db).unwrap();
        let mut builtin = ScoreDatabase::open(&paths.score_db).unwrap();
        let mut lr2 = fixture_score_record(1000, ClearType::Hard);
        lr2.chart_sha256 = chart;
        lr2.rule_mode = RuleMode::Lr2Oraja.as_str().into();
        builtin.insert_score(&lr2).unwrap();

        // プラグインの記録先：同じ譜面で 1800。区分は beatoraja で一定。
        let meta = crate::storage::judge_plugin_records::PluginRecordMeta::from_rule(&rule);
        let mut store =
            crate::storage::judge_plugin_records::open_plugin_record_store(&paths, &meta, 1)
                .unwrap();
        let mut iidx = fixture_score_record(1800, ClearType::Normal);
        iidx.chart_sha256 = chart;
        iidx.rule_mode = RuleMode::Beatoraja.as_str().into();
        store.db.insert_score(&iidx).unwrap();
        drop(store);

        let best_ex = |source: Option<(PathBuf, ScoreKey)>, key: ScoreKey| {
            let (path, key) = source.unwrap_or((paths.score_db.clone(), key));
            ScoreDatabase::open_read_only(&path).unwrap().best_ex_score(key).unwrap()
        };

        // LR2oraja のプレイ：プラグインの 1800 は見えない。
        let key = key_of(RuleMode::Lr2Oraja);
        let source = play_score_source(&paths, None, key).unwrap();
        assert!(source.is_none(), "a built-in rule keeps reading score.db");
        assert_eq!(best_ex(source, key), Some(1000));

        // プラグインのプレイ：プロファイルが LR2oraja でも、プラグインの記録だけを見る。
        let source = play_score_source(&paths, Some(&rule), key).unwrap();
        let (path, plugin_key) = source.clone().unwrap();
        assert_eq!(path, dir.path().join("judges/fixed-window/score.db"));
        assert_eq!(plugin_key.rule_mode, RuleMode::Beatoraja);
        assert_eq!(best_ex(source, key), Some(1800));

        // 内蔵ルールの記録が無い曲でも、プラグインのプレイは内蔵ルールの記録へ落ちない。
        let other = ScoreKey::new([1; 32], crate::ln_policy::LnScorePolicy::ForceLn)
            .with_rule_mode(RuleMode::Lr2Oraja);
        builtin
            .insert_score(&{
                let mut r = fixture_score_record(500, ClearType::Easy);
                r.chart_sha256 = [1; 32];
                r.rule_mode = RuleMode::Beatoraja.as_str().into();
                r
            })
            .unwrap();
        let source = play_score_source(&paths, Some(&rule), other).unwrap();
        assert_eq!(best_ex(source, other), None);
    }

    #[test]
    fn select_reads_the_records_of_the_gauge_kind_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let app = crate::paths::AppPaths::from_dirs(
            dir.path().join("res"),
            dir.path().join("data"),
            dir.path().join("data/cache"),
            dir.path().join("data/logs"),
        );
        let profile_root = dir.path().join("profile");
        let paths = crate::paths::ProfilePaths {
            root_dir: profile_root.clone(),
            profile_toml: profile_root.join("profile.toml"),
            collection_db: profile_root.join("collection.db"),
            score_db: profile_root.join("score.db"),
            network_db: profile_root.join("network.db"),
            replay_dir: profile_root.join("replay"),
        };
        std::fs::create_dir_all(judges_dir(&app)).unwrap();
        std::fs::write(
            judges_dir(&app).join("osu.wasm"),
            wat::parse_str(test_support::gauge_kinds_wat()).unwrap(),
        )
        .unwrap();
        std::fs::write(
            judges_dir(&app).join("plain.wasm"),
            wat::parse_str(test_support::FIXED_WINDOW_WAT).unwrap(),
        )
        .unwrap();
        let mut play = ProfileConfig::new_default("p", "P", 0).play;

        // 保存が無い・一覧に無い id は既定の種類、保存した種類はそれ。宣言しないプラグインは種類なし。
        assert_eq!(effective_gauge_kind(&app, "osu", &play), Some(11));
        play.plugin_gauge_kinds.insert("osu".into(), 12);
        assert_eq!(effective_gauge_kind(&app, "osu", &play), Some(12));
        play.plugin_gauge_kinds.insert("osu".into(), 99);
        assert_eq!(effective_gauge_kind(&app, "osu", &play), Some(11));
        assert_eq!(effective_gauge_kind(&app, "plain", &play), None);
        // 読み込めない（ファイルが無い）ときは、保存した種類のまま。
        play.plugin_gauge_kinds.insert("gone".into(), 7);
        assert_eq!(effective_gauge_kind(&app, "gone", &play), Some(7));

        play.plugin_gauge_kinds.insert("osu".into(), 12);
        play.enter_plugin_mode("osu".into());
        let with_play = |play: &PlayDefaultsConfig| {
            let mut profile = ProfileConfig::new_default("p", "P", 0);
            profile.play = play.clone();
            profile
        };
        let strict = select_score_source(&app, &paths, &with_play(&play));
        assert_eq!(strict.score_db, profile_root.join("judges/osu/score.kind-12.db"));
        play.plugin_gauge_kinds.insert("osu".into(), 11);
        let soft = select_score_source(&app, &paths, &with_play(&play));
        assert_eq!(soft.score_db, profile_root.join("judges/osu/score.kind-11.db"));
        play.enter_plugin_mode("plain".into());
        let plain = select_score_source(&app, &paths, &with_play(&play));
        assert_eq!(plain.score_db, profile_root.join("judges/plain/score.db"));
    }

    #[test]
    fn ir_judge_rule_needs_a_plugin_main_judge_and_a_scored_eligible_rule() {
        let mut play = ProfileConfig::new_default("p", "P", 0).play;
        play.additional_rules = vec![RuleMode::Beatoraja.into(), RuleMode::Dx.into()];
        play.ir_judge_rule = Some(RuleMode::Beatoraja);
        // 主判定が内蔵ルールのままなら、裏の判定は無い。
        assert_eq!(play.ir_judge_rule_in_effect(), None);

        play.main_judge_plugin = Some("osu".into());
        assert_eq!(play.main_plugin_id(), Some("osu"));
        assert_eq!(play.ir_judge_rule_in_effect(), Some(RuleMode::Beatoraja));
        assert_eq!(
            play.plugin_main_builtin_rules().collect::<Vec<_>>(),
            vec![RuleMode::Beatoraja, RuleMode::Dx]
        );

        // DX は IR に送れない。採点に入っていないルールも選べない。
        play.ir_judge_rule = Some(RuleMode::Dx);
        assert_eq!(play.ir_judge_rule_in_effect(), None);
        play.ir_judge_rule = Some(RuleMode::Lr2Oraja);
        assert_eq!(play.ir_judge_rule_in_effect(), None);

        // プラグインモードの間は、通常モードの主判定プラグインを使わない。
        play.ir_judge_rule = Some(RuleMode::Beatoraja);
        play.enter_plugin_mode("other".into());
        assert_eq!(play.main_plugin_id(), None);
        assert_eq!(play.ir_judge_rule_in_effect(), None);
    }

    #[test]
    fn selection_round_trips_and_keeps_builtin_rule() {
        let mut play = ProfileConfig::new_default("p", "P", 0).play;
        play.rule_mode = RuleMode::Lr2Oraja;
        play.additional_rules = vec![RuleMode::Beatoraja.into()];
        assert_eq!(play.judge_selection(), JudgeSelection::Builtin(RuleMode::Lr2Oraja));

        play.set_judge_selection(JudgeSelection::Plugin("osu".into()));
        assert_eq!(play.judge_selection(), JudgeSelection::Plugin("osu".into()));
        assert_eq!(play.rule_mode, RuleMode::Lr2Oraja);

        // CLI の選び方は「最後に選んだ」へ記録しない。
        assert_eq!(play.judge_plugin, None);

        play.set_judge_selection(JudgeSelection::Builtin(RuleMode::Dx));
        assert_eq!(play.active_judge_plugin, None);
        assert_eq!(play.rule_mode, RuleMode::Dx);

        // プラグインモード：入ると使い、出ても「最後に選んだ」は残る。
        play.enter_plugin_mode("osu".into());
        assert_eq!(play.judge_selection(), JudgeSelection::Plugin("osu".into()));
        play.leave_plugin_mode();
        assert_eq!(play.judge_selection(), JudgeSelection::Builtin(RuleMode::Dx));
        assert_eq!(play.judge_plugin.as_deref(), Some("osu"));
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
        // `dx` は、ナントカマニアの別名。
        for value in ["nantoka-mania", "NantokaMania", "dx", "DX"] {
            assert_eq!(
                parse_judge_selection(value).unwrap(),
                JudgeSelection::Builtin(RuleMode::NantokaMania),
                "{value}"
            );
        }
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
