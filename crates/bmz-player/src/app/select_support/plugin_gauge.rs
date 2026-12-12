//! プラグインモードの選曲で、ゲージの行を「プラグインが宣言した種類の一覧」にする（Issue #145）。
//! 通常プレイのゲージ選択（`GaugeTypeConfig`）は変えない。

use super::*;

/// プラグインが宣言したゲージの種類。選曲のゲージの行に使う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) struct PluginGaugeKinds {
    pub plugin: String,
    /// `(id, 名前)`。宣言の順。宣言が無い・読み込めないときは空。
    pub kinds: Vec<(u16, String)>,
    /// `kinds` の中の既定の種類の添字。
    pub default: usize,
}

impl PluginGaugeKinds {
    /// 保存してある id から、今使う種類の添字を決める。一覧に無ければ既定。
    pub(in crate::app) fn current_index(&self, saved: Option<u16>) -> usize {
        saved.and_then(|id| self.kinds.iter().position(|(k, _)| *k == id)).unwrap_or(self.default)
    }

    /// `direction`（正 = 次、負 = 前）だけ動かした種類の添字。一覧の端は反対側へ回る。
    pub(in crate::app) fn cycled_index(&self, saved: Option<u16>, direction: i32) -> usize {
        let len = self.kinds.len() as i64;
        let index = self.current_index(saved) as i64;
        (index + i64::from(direction.signum())).rem_euclid(len.max(1)) as usize
    }
}

impl WinitApp {
    /// プラグインモードで、プラグインが 1 つ以上のゲージの種類を宣言しているときの一覧。
    /// それ以外（内蔵ルール・宣言なし・読み込めない）は `None`。読み込みはプラグインごとに 1 回。
    pub(in crate::app) fn plugin_gauge_kinds(&self) -> Option<PluginGaugeKinds> {
        let id = self.boot.profile_config.play.active_judge_plugin.as_deref()?;
        let mut cache = self.select.plugin_gauge_cache.borrow_mut();
        if cache.as_ref().is_none_or(|c| c.plugin != id) {
            *cache = Some(load_plugin_gauge_kinds(&self.boot.app_paths, id));
        }
        cache.as_ref().filter(|c| !c.kinds.is_empty()).cloned()
    }

    /// プラグインモードでゲージの行を動かす。種類の一覧があれば、選んだ種類を保存して `true`。
    /// なければ `false`（呼び出し側が、今までの内蔵ゲージの選択を動かす）。
    pub(in crate::app) fn cycle_plugin_gauge_kind(&mut self, direction: i32) -> bool {
        let Some(kinds) = self.plugin_gauge_kinds() else {
            return false;
        };
        let saved = self.boot.profile_config.play.plugin_gauge_kinds.get(&kinds.plugin).copied();
        let (id, name) = kinds.kinds[kinds.cycled_index(saved, direction)].clone();
        let before = SelectScoreContext::from_profile(&self.boot.profile_config);
        self.boot.profile_config.play.plugin_gauge_kinds.insert(kinds.plugin.clone(), id);
        // 自己ベスト・ランプは種類ごとの記録先なので、選曲の成績を読み直す（Issue #158）。
        self.sync_changed_select_score_context(before);
        tracing::info!(plugin = %kinds.plugin, gauge_kind = id, name = %name, "plugin gauge kind changed");
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
        true
    }

    /// 選曲のゲージの行に出す名前。プラグインモードで一覧があるときだけ `Some`。
    pub(in crate::app) fn plugin_gauge_label(&self) -> Option<String> {
        let kinds = self.plugin_gauge_kinds()?;
        let saved = self.boot.profile_config.play.plugin_gauge_kinds.get(&kinds.plugin).copied();
        Some(kinds.kinds[kinds.current_index(saved)].1.clone())
    }
}

fn load_plugin_gauge_kinds(paths: &crate::paths::AppPaths, id: &str) -> PluginGaugeKinds {
    let empty = PluginGaugeKinds { plugin: id.to_string(), kinds: Vec::new(), default: 0 };
    let dir = crate::judge_plugins::judges_dir(paths);
    let Some(file) = crate::judge_plugins::list_plugin_files(&dir).into_iter().find(|f| f.id == id)
    else {
        return empty;
    };
    match crate::judge_plugins::load_plugin_rule(&file) {
        Ok(rule) => kinds_of(id, rule.profile()),
        Err(error) => {
            tracing::warn!(plugin = %id, %error, "judge plugin gauge kinds are unavailable");
            empty
        }
    }
}

pub(in crate::app) fn kinds_of(
    id: &str,
    profile: &bmz_judge_plugin::RuleProfile,
) -> PluginGaugeKinds {
    PluginGaugeKinds {
        plugin: id.to_string(),
        kinds: profile.gauge_kinds.iter().map(|k| (k.id, k.name.clone())).collect(),
        default: profile.default_gauge_kind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds() -> PluginGaugeKinds {
        PluginGaugeKinds {
            plugin: "osu".into(),
            kinds: vec![(11, "A".into()), (12, "B".into()), (13, "C".into())],
            default: 1,
        }
    }

    #[test]
    fn the_list_comes_from_the_plugin_declaration() {
        let rule = crate::judge_plugins::test_support::gauge_kinds_rule("osu");
        let k = kinds_of("osu", rule.profile());
        assert_eq!(k.kinds, vec![(11, "Soft".to_string()), (12, "Strict".to_string())]);
        assert_eq!(k.default, 0);
        // 宣言が無いプラグインは空（ゲージの行は内蔵ゲージのまま）。
        let plain = crate::judge_plugins::test_support::fixed_window_rule();
        assert!(kinds_of("fixed-window", plain.profile()).kinds.is_empty());
    }

    #[test]
    fn current_kind_is_the_saved_one_or_the_default() {
        let k = kinds();
        assert_eq!(k.current_index(None), 1);
        assert_eq!(k.current_index(Some(13)), 2);
        // 一覧に無い id（プラグインの更新で消えた）は既定に戻る。
        assert_eq!(k.current_index(Some(99)), 1);
    }

    #[test]
    fn cycling_wraps_around_both_ways() {
        let k = kinds();
        assert_eq!(k.cycled_index(Some(13), 1), 0);
        assert_eq!(k.cycled_index(Some(11), -1), 2);
        assert_eq!(k.cycled_index(None, 1), 2);
        assert_eq!(k.cycled_index(None, -3), 0, "only the sign of the direction counts");
        // 保存が消えた id でも、既定から 1 つ動く。
        assert_eq!(k.cycled_index(Some(99), 1), 2);
    }
}
