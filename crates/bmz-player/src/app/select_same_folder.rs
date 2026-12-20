//! LR2 select data of the selected chart: same-folder difficulties for the level bar
//! (number 45..49, option 70..79 / 500..565, bargraph 105..109) and the clear-option
//! history (option 118..149).

use crate::storage::score_db::BestScoreSummary;
use bmz_render::scene::SelectSameFolderDifficulty;

use super::*;

/// A list reload installs the loader's cache. Until then, saving a score updates
/// the cached difficulty lamp and invalidates that chart's clear-option history.
#[derive(Debug, Default)]
pub(super) struct Lr2SelectCache {
    same_folder: HashMap<String, CachedQuery<[SelectSameFolderDifficulty; 5]>>,
    option_history: HashMap<i64, CachedQuery<u32>>,
}

#[derive(Debug)]
struct CachedQuery<T> {
    value: Option<T>,
    queried_at: Instant,
}

impl<T: Copy> CachedQuery<T> {
    fn cached(&self, now: Instant) -> Option<Option<T>> {
        // Busy/unavailable DBs must not be queried and logged every frame.
        (self.value.is_some() || now.duration_since(self.queried_at) < Duration::from_secs(1))
            .then_some(self.value)
    }
}

impl Lr2SelectCache {
    pub(super) fn score_saved(&mut self, chart: &ChartListItem, best: Option<&BestScoreSummary>) {
        self.option_history.remove(&chart.chart_id);
        if let Some(slots) =
            self.same_folder.get_mut(&chart.folder_path).and_then(|cached| cached.value.as_mut())
            && let Some(index) = difficulty_code(&chart.difficulty_name).checked_sub(1)
            && let Some(clear) = best.and_then(|best| ClearType::from_label(&best.clear_type))
        {
            let slot = &mut slots[usize::from(index)];
            slot.clear_index = slot.clear_index.max(clear as i64);
        }
    }

    pub(super) fn folder_difficulties(
        &mut self,
        library: &LibraryDatabase,
        scores: &ScoreDatabase,
        folder: &str,
        ln_policy: LnPolicySetting,
        rule: RuleMode,
    ) -> Option<[SelectSameFolderDifficulty; 5]> {
        if let Some(slots) =
            self.same_folder.get(folder).and_then(|cached| cached.cached(Instant::now()))
        {
            return slots;
        }
        let slots = crate::screens::select_model::same_folder_difficulties(
            library, scores, folder, ln_policy, rule,
        )
        .inspect_err(|error| tracing::warn!(%error, folder, "failed to load same-folder charts"))
        .ok();
        self.same_folder
            .insert(folder.to_owned(), CachedQuery { value: slots, queried_at: Instant::now() });
        slots
    }
}

impl WinitApp {
    /// 選曲画面の成績を読む DB と区分で `f` を呼ぶ。判定プラグインを選んでいるときは、その記録先
    /// （区分は beatoraja で一定）。内蔵ルールでは `score.db` と選んでいるルール。
    pub(super) fn with_select_score_db<R>(
        &self,
        f: impl FnOnce(&crate::storage::score_db::ScoreDatabase, RuleMode) -> R,
    ) -> Option<R> {
        let source = crate::judge_plugins::select_score_source(
            &self.boot.app_paths,
            &self.boot.profile_paths,
            &self.boot.profile_config.play,
        );
        if source.plugin.is_none() {
            return Some(f(&self.boot.score_db, source.rule_mode));
        }
        let mut cache = self.select.plugin_view_db.borrow_mut();
        if cache.as_ref().is_none_or(|(path, _)| *path != source.score_db) {
            let db = crate::storage::score_db::ScoreDatabase::open_read_only(&source.score_db)
                .inspect_err(|error| tracing::warn!(%error, "failed to open judge plugin records"))
                .ok()?;
            *cache = Some((source.score_db, db));
        }
        cache.as_ref().map(|(_, db)| f(db, source.rule_mode))
    }

    /// プレイ中・プレイ開始前の自己ベストやターゲットを読む DB と、その DB での鍵で `f` を呼ぶ。
    /// 判定プラグインで遊ぶときは、そのプラグイン（と使うゲージの種類）の記録先と、区分が一定の
    /// （beatoraja）鍵を使う。内蔵ルールの `score.db` は読まない（別のルールの成績が混ざるため）。
    /// プラグインの記録先を開けないときは、内蔵ルールへ代わりに読まず `None` を返す。
    pub(super) fn with_play_score_db<R>(
        &self,
        plugin: Option<&std::sync::Arc<bmz_gameplay::plugin_rule::PluginRule>>,
        key: crate::storage::score_db::ScoreKey,
        f: impl FnOnce(
            &crate::storage::score_db::ScoreDatabase,
            crate::storage::score_db::ScoreKey,
        ) -> R,
    ) -> Option<R> {
        let source = crate::judge_plugins::play_score_source(
            &self.boot.profile_paths,
            plugin.map(|rule| rule.as_ref()),
            key,
        )
        .inspect_err(
            |error| tracing::warn!(%error, "judge plugin records are unavailable for play"),
        )
        .ok()?;
        let Some((path, key)) = source else {
            return Some(f(&self.boot.score_db, key));
        };
        let mut cache = self.select.plugin_view_db.borrow_mut();
        if cache.as_ref().is_none_or(|(cached, _)| *cached != path) {
            let db = crate::storage::score_db::ScoreDatabase::open_read_only(&path)
                .inspect_err(|error| tracing::warn!(%error, "failed to open judge plugin records"))
                .ok()?;
            *cache = Some((path, db));
        }
        cache.as_ref().map(|(_, db)| f(db, key))
    }

    pub(super) fn selected_same_folder_difficulties(
        &self,
    ) -> Option<[SelectSameFolderDifficulty; 5]> {
        let folder = &self.selected_chart_row()?.chart.as_ref()?.folder_path;
        self.with_select_score_db(|score_db, rule_mode| {
            self.select.lr2_select_cache.borrow_mut().folder_difficulties(
                &self.boot.library_db,
                score_db,
                folder,
                self.boot.profile_config.play.ln_mode_policy,
                rule_mode,
            )
        })
        .flatten()
    }

    /// LR2 clear-option history of the selected chart, cached per chart.
    pub(super) fn selected_lr2_option_history(&self) -> Option<u32> {
        let chart = self.selected_chart_row()?.chart.as_ref()?;
        if let Some(bits) = self
            .select
            .lr2_select_cache
            .borrow()
            .option_history
            .get(&chart.chart_id)
            .and_then(|cached| cached.cached(Instant::now()))
        {
            return bits;
        }
        let bits = self
            .with_select_score_db(|score_db, rule_mode| {
                crate::screens::select_model::lr2_clear_option_history(
                    score_db,
                    chart,
                    self.boot.profile_config.play.ln_mode_policy,
                    rule_mode,
                )
                .inspect_err(|error| tracing::warn!(%error, "failed to load clear option history"))
                .ok()
            })
            .flatten();
        self.select
            .lr2_select_cache
            .borrow_mut()
            .option_history
            .insert(chart.chart_id, CachedQuery { value: bits, queried_at: Instant::now() });
        bits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{best_score_with_replay, select_chart_row};

    #[test]
    fn score_saved_updates_only_the_cached_difficulty_and_played_chart_history() {
        let mut chart = select_chart_row(1).chart.unwrap();
        chart.folder_path = "song".into();
        chart.difficulty_name = "HYPER".into();
        let now = Instant::now();
        let mut cache = Lr2SelectCache::default();
        let mut slots = [SelectSameFolderDifficulty::default(); 5];
        slots[2] = SelectSameFolderDifficulty { charts: 3, level: Some(10), clear_index: 1 };
        for folder in ["song", "other"] {
            cache
                .same_folder
                .insert(folder.into(), CachedQuery { value: Some(slots), queried_at: now });
        }
        for id in [chart.chart_id, 2] {
            cache.option_history.insert(id, CachedQuery { value: Some(1), queried_at: now });
        }
        let mut best = best_score_with_replay(180, "");
        best.clear_type = "Hard".into();
        cache.score_saved(&chart, Some(&best));
        assert!(!cache.option_history.contains_key(&chart.chart_id));
        assert_eq!(cache.option_history[&2].value, Some(1));
        assert_eq!(cache.same_folder["other"].value, Some(slots));
        slots[2].clear_index = ClearType::Hard as i64;
        assert_eq!(cache.same_folder["song"].value, Some(slots));
        best.clear_type = "Easy".into();
        cache.score_saved(&chart, Some(&best));
        assert_eq!(cache.same_folder["song"].value, Some(slots));
        chart.chart_id = 2;
        cache.score_saved(&chart, None);
        assert!(!cache.option_history.contains_key(&chart.chart_id));
        assert_eq!(cache.same_folder["song"].value, Some(slots));
    }

    #[test]
    fn failed_select_queries_retry_after_a_second_without_expiring_successes() {
        let now = Instant::now();
        let failed = CachedQuery::<u32> { value: None, queried_at: now };
        for frame in 0..240 {
            assert_eq!(failed.cached(now + Duration::from_micros(frame * 4_166)), Some(None));
        }
        assert_eq!(failed.cached(now + Duration::from_secs(1)), None);
        let successful = CachedQuery { value: Some(0), queried_at: now };
        assert_eq!(successful.cached(now + Duration::from_secs(60)), Some(Some(0)));
    }
}
