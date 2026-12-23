use super::*;

/// 空きがあれば、保存済み（このプレイのリプレイが入っている）スロットを優先して選ぶ。
/// 戻り値は `(スロット番号 0..4, まだ保存していない)`。
pub(super) fn pick_export_slot(
    saved_here: &[bool; 4],
    occupied: &[bool; 4],
) -> Option<(usize, bool)> {
    if let Some(slot) = saved_here.iter().position(|saved| *saved) {
        return Some((slot, false));
    }
    occupied.iter().position(|taken| !*taken).map(|slot| (slot, true))
}

impl WinitApp {
    /// リザルトの「動画を保存」。このプレイのリプレイを（なければスロットへ保存して）動画出力のキューへ入れる。
    /// プレイ中に手元を録っていれば、その一時ファイルをキューへ渡し、動画へ重ねる。
    /// 渡さなかった一時ファイルは、結果画面を出るときに捨てる。
    pub(super) fn export_result_video(&mut self) {
        if !matches!(self.view_state(), AppViewState::Result)
            || self.result.result_exit.is_some()
            || !self.result_input_ready()
        {
            return;
        }
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        if self.result.finished_course.is_some() {
            self.show_left_overlay_toast(text.text("toast-result-export-video-unsupported"));
            return;
        }
        let Some(finished) = self.result.finished_play.as_ref() else {
            return;
        };
        if finished.result.autoplay || finished.replay_playback {
            self.show_left_overlay_toast(text.text("toast-result-export-video-unsupported"));
            return;
        }
        // 判定プラグインのプレイは、同じ `.wasm` が入っていないと動画で採点できない。始める前に理由を出す。
        if let Some(record) = &finished.plugin_record
            && let Err(message) = crate::judge_plugins::ensure_installed_plugin_matches(
                &crate::judge_plugins::judges_dir(&self.boot.app_paths),
                &record.meta.plugin_id,
                &record.meta.wasm_sha256,
            )
        {
            tracing::warn!(error = %message, "judge plugin replay cannot be exported");
            let mut args = FluentArgs::new();
            args.set("error", message);
            self.show_left_overlay_toast(
                text.format("toast-judge-plugin-replay-unavailable", &args),
            );
            return;
        }
        let key = crate::storage::score_db::ScoreKey::with_options(
            finished.result.chart_sha256,
            finished.ln_policy,
            finished.double_option,
            finished.rule_mode,
        );
        // 判定プラグインのプレイは、プラグインの記録先のスロットを見る（区分は一定）。
        let plugin = finished.plugin_record.as_ref().map(|record| record.meta.clone());
        let slots = match &plugin {
            Some(meta) => crate::storage::judge_plugin_records::open_plugin_record_store(
                &self.boot.profile_paths,
                meta,
                finished.stored.played_at,
            )
            .and_then(|store| {
                store.db.replay_slots_for_chart(
                    key.with_rule_mode(bmz_gameplay::rule::RuleMode::Beatoraja),
                )
            }),
            None => self.boot.score_db.replay_slots_for_chart(key),
        };
        let occupied = match slots {
            Ok(slots) => slots.each_ref().map(Option::is_some),
            Err(error) => {
                tracing::warn!(%error, "could not read replay slots for the result video");
                self.show_left_overlay_toast(text.text("toast-result-export-video-failed"));
                return;
            }
        };
        let saved_here = finished
            .plugin_record
            .as_ref()
            .map_or(&finished.stored, |record| &record.stored)
            .slot_paths
            .each_ref()
            .map(Option::is_some);
        let Some((slot, needs_save)) = pick_export_slot(&saved_here, &occupied) else {
            // 4つとも別のリプレイで埋まっている。上書きはせず、保存するスロットを選んでもらう。
            self.show_left_overlay_toast(text.text("toast-result-export-video-slots-full"));
            return;
        };
        if needs_save && !self.save_finished_play_replay_slot(slot as u8) {
            return;
        }
        let Some(finished) = self.result.finished_play.as_ref() else {
            return;
        };
        let sha256 = finished.result.chart_sha256;
        let title = finished.summary.title.clone();
        // 空きが足りないときは、手元の録画を持ったまま知らせる（空ければやり直せる）。
        let videos = self.boot.app_paths.data_dir.join("videos");
        if let Err(error) = crate::disk_space::ensure_room_for_video(&videos) {
            tracing::warn!(%error, "not queuing the result video");
            self.show_left_overlay_toast(text.text("toast-video-export-disk-full"));
            return;
        }
        // 保存の後に記録を読み直すと「更新なし」になるため、いま出ている値を渡す。
        let result_values = crate::cli::ExportResultValues::from_summary(
            &finished.summary,
            finished.stored.score_history_id > 0,
        );
        let config = self.boot.app_config.hand_camera.clone();
        let hand_camera = self.hand_camera_recording.take_kept().map(|file| (file, config));
        let started = self.ui.video_export.start_result_video(
            sha256,
            title,
            String::new(),
            &self.boot.app_paths,
            &self.boot.profile_config,
            slot as u8 + 1,
            hand_camera,
            plugin.map(|meta| crate::cli::ExportJudgePlugin {
                id: meta.plugin_id,
                gauge_kind: meta.gauge_kind,
            }),
            result_values,
        );
        match started {
            Ok(()) => self.show_left_overlay_toast(text.text("toast-result-export-video-queued")),
            Err(error) => {
                tracing::warn!(%error, "could not queue the result video");
                self.show_left_overlay_toast(format!(
                    "{}\n{error:#}",
                    text.text("toast-result-export-video-failed")
                ));
            }
        }
    }

    pub(super) fn handle_result_export_video_control(&mut self, input: &ResolvedInput) -> bool {
        let control = input.scene();
        // Common E actions retain their priority over scene-specific shortcuts.
        if control.e_action().is_some()
            || !control.has_shortcut(InputActionConfig::SelectExportVideo)
        {
            return false;
        }
        if input.pressed() && !input.repeat() {
            self.export_result_video();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::pick_export_slot;

    #[test]
    fn prefers_the_slot_already_holding_this_play() {
        assert_eq!(
            pick_export_slot(&[false, false, true, false], &[true, true, true, true]),
            Some((2, false))
        );
    }

    #[test]
    fn otherwise_uses_the_first_empty_slot() {
        assert_eq!(pick_export_slot(&[false; 4], &[true, true, false, false]), Some((2, true)));
    }

    #[test]
    fn never_overwrites_when_all_slots_hold_other_replays() {
        assert_eq!(pick_export_slot(&[false; 4], &[true; 4]), None);
    }
}
