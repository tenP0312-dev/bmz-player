use super::*;

impl WinitApp {
    /// 手元カメラの開閉と、プレイ画面への表示。毎フレーム、スナップショット作成時に呼ぶ。
    ///
    /// カメラを開くのはプレイ画面だけ。タイトル・モード選択・選曲・結果では開かない。
    /// 描画スレッドは最新フレームを GPU へ上げるだけで、デバイスの待ちはしない。
    pub(super) fn update_hand_camera(&mut self, scene: &mut AppSceneSnapshot, play_view: bool) {
        let config = self.boot.app_config.hand_camera.clone();
        let camera_screen = crate::hand_camera::camera_screen(
            matches!(self.view_state(), AppViewState::Select),
            matches!(self.view_state(), AppViewState::Decide),
            play_view,
            matches!(self.view_state(), AppViewState::Result),
        );
        self.hand_camera.sync(&config, camera_screen);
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
            self.hand_camera.report_upload_error(&error.to_string());
        }
    }
}
