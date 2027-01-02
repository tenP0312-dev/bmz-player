use super::*;

use crate::hand_camera::{CameraScene, camera_needed};

impl ResultExitAction {
    /// 結果画面を閉じたあと、必ず次のプレイへ入る操作か。鍵盤を押したまま決める操作は、
    /// 閉じ終わるまで行き先が決まらないので含めない（プレイへ入った時点で開く）。
    fn starts_play(&self) -> bool {
        match self {
            Self::Retry(_) | Self::RetryCourseSameArrange | Self::AdvanceCourse => true,
            Self::Leave | Self::HeldLanes | Self::HeldCourseLanes | Self::FinishCourse => false,
        }
    }
}

/// 画面の状態を、手元カメラの開閉の区別へ直す。
fn camera_scene(
    view: AppViewState,
    viewer_waiting: bool,
    decide_cancelled: bool,
    result_exit: Option<&ResultExitAction>,
) -> CameraScene {
    match view {
        AppViewState::Title | AppViewState::ModeSelect | AppViewState::Select => CameraScene::Idle,
        AppViewState::Decide => CameraScene::Decide { cancelled: decide_cancelled },
        // Viewer は曲が終わると、最後のプレイ画面を出したまま次の指示を待つ。
        AppViewState::Play if viewer_waiting => CameraScene::Idle,
        AppViewState::Play => CameraScene::Play,
        AppViewState::Result => CameraScene::Result {
            starting_play: result_exit.is_some_and(ResultExitAction::starts_play),
        },
    }
}

impl WinitApp {
    /// 手元カメラの開閉。画面と設定に合わせるだけで、デバイスを開く・閉じるのは待たない。
    ///
    /// 描画とは別に呼ぶ。スキンの読み込み待ちで前の画面を出している間や、ウィンドウが隠れて描画が
    /// 止まっている間も、プレイを離れたら閉じるため。
    pub(super) fn sync_hand_camera(&mut self) {
        let exiting = self.integrations.exit_prepared;
        let needed = !exiting
            && camera_needed(camera_scene(
                self.view_state(),
                self.viewer_waiting,
                self.play.pending_decide.as_ref().is_some_and(|decide| decide.cancel),
                self.result.result_exit.as_ref().map(|exit| &exit.action),
            ));
        self.hand_camera.sync(&self.boot.app_config.hand_camera, needed);
    }

    /// プレイ画面への手元カメラの表示と、一時録画。毎フレーム、スナップショット作成時に呼ぶ。
    ///
    /// 描画スレッドは最新フレームを GPU へ上げるだけで、デバイスの待ちはしない。
    pub(super) fn update_hand_camera(&mut self, scene: &mut AppSceneSnapshot, play_view: bool) {
        let config = self.boot.app_config.hand_camera.clone();
        self.update_hand_camera_recording(&config, scene, play_view);
        let AppSceneSnapshot::Play(snapshot) = scene else {
            return;
        };
        if !play_view {
            return;
        }
        let practice_mode =
            self.play.active_play.as_ref().is_some_and(|play| play.running.practice_mode);
        // スキンが `camera` 部品を置いているときは、位置をスキンに任せる。
        let skin_part = self
            .renderer
            .play_skin_document()
            .is_some_and(|document| document.has_camera_part(&document.enabled_options()));
        let Some(texture) = self.hand_camera.apply_to_snapshot(
            snapshot,
            &config,
            practice_mode,
            skin_part,
            Instant::now(),
        ) else {
            return;
        };
        if let Err(error) = self.renderer.upsert_rgba_texture_ref(
            bmz_render::plan::HAND_CAMERA_TEXTURE,
            texture.width,
            texture.height,
            &texture.rgba,
        ) {
            // 映像だけ消してゲームを続ける。ログは1回だけ。
            snapshot.hand_camera = None;
            snapshot.hand_camera_part = None;
            snapshot.hand_camera_bga_stretch = None;
            self.hand_camera.report_upload_error(&error.to_string());
        }
    }

    /// プレイ中の手元の一時録画。録るのは単曲の手動プレイだけで、カメラ無効・録画オフでは何も作らない。
    fn update_hand_camera_recording(
        &mut self,
        config: &crate::config::hand_camera::HandCameraConfig,
        scene: &AppSceneSnapshot,
        play_view: bool,
    ) {
        use crate::hand_camera_recording::{RecordingTick, RecordingView};
        let view = if play_view {
            RecordingView::Play
        } else if matches!(self.view_state(), AppViewState::Result) {
            RecordingView::Result
        } else {
            RecordingView::Other
        };
        let (wanted, ready, chart_time_us) = match scene {
            AppSceneSnapshot::Play(snapshot) if play_view => (
                config.wants_recording() && self.handcam_recording_target(snapshot),
                snapshot.ready_elapsed_time.is_some() || snapshot.seamless_play_entry,
                snapshot.time.0,
            ),
            _ => (false, false, 0),
        };
        self.hand_camera_recording.set_config(config.recorder_config());
        let now = Instant::now();
        let frame = if wanted { self.hand_camera.fresh_frame(now) } else { None };
        let frame = frame.map(|frame| {
            let age_us = now.saturating_duration_since(frame.captured_at).as_micros() as i64;
            (frame, age_us)
        });
        self.hand_camera_recording.update(
            RecordingTick { view, wanted, ready, chart_time_us },
            frame.as_ref().map(|(frame, age)| (frame, *age)),
        );
        self.show_hand_camera_recording_notice();
    }

    /// 録画できなかったことは、プレイの邪魔をしないように結果画面か選曲画面で知らせる。
    fn show_hand_camera_recording_notice(&mut self) {
        if !matches!(self.view_state(), AppViewState::Result | AppViewState::Select) {
            return;
        }
        let Some(notice) = self.hand_camera_recording.take_notice() else {
            return;
        };
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        self.show_left_overlay_toast(text.text(notice.message_key()));
    }

    /// 一時録画の対象か。単曲の手動プレイだけ。
    /// コース・ノンストップミックス・Arena・練習・オート・リプレイ・Viewer は対象外。
    fn handcam_recording_target(&self, snapshot: &bmz_render::snapshot::RenderSnapshot) -> bool {
        if snapshot.autoplay
            || snapshot.replay_playback
            || snapshot.practice_mode
            || snapshot.practice_preview
            || self.viewer_mode
            || self.play.active_course.is_some()
            || self.play.nonstop_trial
        {
            return false;
        }
        #[cfg(feature = "arena")]
        if self.play.arena_play.is_some() {
            return false;
        }
        self.play.active_play.as_ref().is_some_and(|play| {
            !play.running.seek_options.as_ref().is_some_and(|options| options.nonstop.is_some())
        })
    }
}

#[cfg(test)]
#[path = "hand_camera_flow/tests.rs"]
mod tests;
