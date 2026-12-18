//! ノンストップミックスの起動。
//!
//! 通常のプレイと同じ経路（preload → READY → Play → Result）へ、`PlayPreloadSource::Nonstop` で入る。
//! ライブラリの譜面IDを持たないので、番兵のID（`NONSTOP_CHART_ID`）で識別する。

use super::*;

/// ノンストップミックスのプレイを表す、ライブラリに存在しない譜面ID。
pub(super) const NONSTOP_CHART_ID: i64 = -162;

impl WinitApp {
    /// セットを通しで遊び始める。`autoplay` ならオートで通し再生する。
    ///
    /// 読み込めない・遊べない理由は、preload の失敗として通常のロードエラーと同じ経路で出る。
    /// Arena の対戦中は始めない。
    pub(super) fn start_nonstop_mix(&mut self, plan: Arc<bmz_nonstop::MixPlan>, autoplay: bool) {
        if self.arena_blocks_normal_start() {
            return;
        }
        let mut options = self.play_start_options();
        // ミックスは通常の単曲プレイだけ。練習・対戦・リプレイの設定は引き継がない。
        options.session_mode = SessionMode::Normal;
        options.autoplay = autoplay || options.autoplay;
        options.score_save_disabled = true;
        options.replay_player = None;
        options.battle_target = None;
        if options.chart_zero_time == TimeUs(0) {
            options.chart_zero_time = self.play_skin_playstart_offset();
        }
        self.play.nonstop_trial = bmz_nonstop::trial::is_trial(&plan);
        self.play.nonstop_set = Some(Arc::clone(&plan));
        self.play.nonstop_autoplay = options.autoplay;
        self.jobs.song_scan.pause.set_paused(true);
        self.request_scene_skin(SkinKind::Decide);
        self.skin.last_play_skin_signature = None;
        self.play.play_media_cache = None;
        let source = PlayPreloadSource::Nonstop {
            library_db_path: self.boot.app_paths.library_db.clone(),
            plan,
        };
        self.spawn_play_preload(NONSTOP_CHART_ID, options.clone(), source);
        self.play.bga_preload.begin_unresolved(NONSTOP_CHART_ID);
        self.begin_preloaded_play_scene(NONSTOP_CHART_ID, options);
    }

    /// 編集画面の試聴・試奏を始める。BMZ メニューを閉じて、切り出したセットを通しプレイと同じ経路で遊ぶ。
    pub(super) fn start_nonstop_trial(&mut self, plan: bmz_nonstop::MixPlan, autoplay: bool) {
        if self.arena_blocks_normal_start() {
            return;
        }
        if let Some(egui) = self.ui.egui.as_mut() {
            egui.close_menu();
        }
        // モード選択の編集の専用画面から始めたときは、画面の状態を離し、終わったらそこへ戻る。
        // 編集中の内容（`nonstop_editor` の状態）はそのまま残す。
        self.play.nonstop_trial_from_front = self.front.stage() == Some(FrontStage::NonstopEditor);
        if self.play.nonstop_trial_from_front {
            self.front.leave();
        }
        tracing::info!(autoplay, tracks = plan.tracks.len(), "starting a nonstop mix trial");
        self.start_nonstop_mix(Arc::new(plan), autoplay);
    }

    /// 保存済みのセット（`nonstopmix/sets/<id>.json`）を読んで始める。
    /// 読めない・形が正しくないセットは、理由を出して始めない。
    pub(super) fn start_saved_nonstop_mix(&mut self, set_id: &str, autoplay: bool) {
        let sets_dir = self.boot.profile_paths.nonstop_mix_sets_dir();
        let loaded = bmz_nonstop::store::set_file_path(&sets_dir, set_id)
            .and_then(|path| bmz_nonstop::store::read_plan(&path));
        let plan = match loaded {
            Ok(plan) => plan,
            Err(error) => {
                tracing::error!(%error, set_id, "nonstop mix set could not be read");
                self.show_play_load_error(&error.to_string());
                return;
            }
        };
        let problems: Vec<String> = plan
            .validate()
            .into_iter()
            .filter(bmz_nonstop::Issue::is_error)
            .map(|issue| issue.to_string())
            .collect();
        if !problems.is_empty() {
            tracing::error!(set_id, ?problems, "nonstop mix set is not valid");
            self.show_play_load_error(&problems.join("\n"));
            return;
        }
        self.start_nonstop_mix(Arc::new(plan), autoplay);
    }

    /// 最後に遊んだのがノンストップミックスなら、同じセットをもう一度始める。
    /// そうでなければ `false`（通常の再挑戦に任せる）。
    pub(super) fn retry_nonstop_mix(&mut self) -> bool {
        if self.play.last_started_chart_id != Some(NONSTOP_CHART_ID) {
            return false;
        }
        if let Some(plan) = self.play.nonstop_set.clone() {
            self.start_nonstop_mix(plan, self.play.nonstop_autoplay);
        }
        true
    }
}
