//! 手元カメラのアプリ側の管理。
//!
//! 取得は `bmz-camera` の専用スレッドが行い、ここは「いつ開くか」「最新フレームを
//! どう表示へ渡すか」だけを決める。描画スレッドはデバイスを開かず、最新フレームを
//! GPU へ上げるだけ。gameplay スレッドと音声には関わらない。

use std::sync::Arc;
use std::time::Instant;

use bmz_camera::{CameraCapture, CameraFrame, CaptureStatus, CaptureTimings, Opener};
use bmz_render::hand_camera::{HandCameraOverlay, HandCameraPart, HandCameraView, crop_window};
use bmz_render::plan::HAND_CAMERA_TEXTURE;
use bmz_render::snapshot::{DisplayBgaFrame, RenderSnapshot};

use crate::config::hand_camera::{HandCameraConfig, HandCameraDisplayMode};

/// カメラを開く・閉じる判断と、最新フレームの保持。
pub struct HandCameraRuntime {
    capture: Option<CameraCapture>,
    opener: Arc<Opener>,
    timings: CaptureTimings,
    /// GPU に上げ済みの内容。同じなら再アップロードしない。
    uploaded: Option<UploadedFrame>,
    upload_error_logged: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct UploadedFrame {
    seq: u64,
    /// BGA 枠表示では切り出した内容が表示設定で変わる。重ね表示は `None`。
    baked: Option<BakeKey>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BakeKey {
    view: [u32; 7],
}

impl HandCameraRuntime {
    pub fn new() -> Self {
        Self::with_opener(bmz_camera::ffmpeg_opener(), CaptureTimings::default())
    }

    pub fn with_opener(opener: Arc<Opener>, timings: CaptureTimings) -> Self {
        Self { capture: None, opener, timings, uploaded: None, upload_error_logged: false }
    }

    /// 設定と「今カメラが要る画面か」に合わせて取得の開始・停止・開き直しをする。
    ///
    /// `needed` は選曲・決定・プレイ・結果のとき true（[`camera_screen`]）。OFF・デバイス未選択・
    /// それ以外の画面（タイトル・モード選択）では何も開かず、開いていれば閉じる。
    /// 表示の調整値が変わっても開き直さない（取得設定が変わったときだけ）。
    pub fn sync(&mut self, config: &HandCameraConfig, needed: bool) {
        if !(needed && config.wants_capture()) {
            self.capture = None;
            self.uploaded = None;
            return;
        }
        let settings = config.capture_settings();
        if self.capture.as_ref().is_some_and(|capture| capture.settings() == &settings) {
            return;
        }
        self.uploaded = None;
        self.capture =
            Some(CameraCapture::spawn(settings, self.timings.clone(), self.opener.clone()));
    }

    /// GPU への転送に失敗したとき。映像だけ消し、ログは1回だけ残す。
    pub fn report_upload_error(&mut self, error: &str) {
        self.uploaded = None;
        if !std::mem::replace(&mut self.upload_error_logged, true) {
            tracing::warn!(%error, "手元カメラの映像を転送できません");
        }
    }

    pub fn is_capturing(&self) -> bool {
        self.capture.is_some()
    }

    pub fn status(&self) -> Option<CaptureStatus> {
        self.capture.as_ref().map(CameraCapture::status)
    }

    /// 最後の取得から1秒以内のフレーム。古い映像は出さない。
    pub fn fresh_frame(&self, now: Instant) -> Option<Arc<CameraFrame>> {
        self.capture.as_ref()?.latest_fresh(now)
    }

    /// プレイ画面のスナップショットへ手元カメラの表示を足す。
    ///
    /// `skin_part` はプレイスキンが `camera` 部品を置いているとき true。カメラの位置はスキンに任せ、
    /// 重ね表示・BGA 枠表示とは二重に出さない（映像全体を渡し、切り出しはスキンの部品が決める）。
    ///
    /// 戻り値は GPU へ上げるべきテクスチャ（`None` なら上げ済みか、映すものがない）。
    pub fn apply_to_snapshot(
        &mut self,
        snapshot: &mut RenderSnapshot,
        config: &HandCameraConfig,
        practice_mode: bool,
        skin_part: bool,
        now: Instant,
    ) -> Option<CameraTexture> {
        let frame = self.fresh_frame(now)?;
        let view = FrameRef { width: frame.width, height: frame.height, rgba: &frame.rgba };
        let placement = place_in_snapshot(snapshot, config, practice_mode, skin_part, view)?;
        let key = placement.bake_key();
        self.take_upload(&frame, key, || placement.texture(view))
    }

    fn take_upload(
        &mut self,
        frame: &CameraFrame,
        baked: Option<BakeKey>,
        build: impl FnOnce() -> (Vec<u8>, u32, u32),
    ) -> Option<CameraTexture> {
        let current = UploadedFrame { seq: frame.seq, baked };
        if self.uploaded.as_ref() == Some(&current) {
            return None;
        }
        self.uploaded = Some(current);
        let (rgba, width, height) = build();
        Some(CameraTexture { rgba, width, height })
    }
}

/// 1枚の映像（RGBA8、行詰め）への参照。ライブ表示と動画出力で共有する。
#[derive(Clone, Copy)]
pub struct FrameRef<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}

/// GPU へ上げる内容の決め方。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Placement {
    /// 映像全体をそのまま上げる（重ね表示・スキンの部品）。
    Full,
    /// 表示設定で切り出した範囲を上げる（BGA 枠表示）。
    Baked { key: BakeKey, view: HandCameraView },
}

impl<'a> From<&'a CameraFrame> for FrameRef<'a> {
    fn from(frame: &'a CameraFrame) -> Self {
        Self { width: frame.width, height: frame.height, rgba: &frame.rgba }
    }
}

impl Placement {
    pub fn bake_key(&self) -> Option<BakeKey> {
        match self {
            Self::Full => None,
            Self::Baked { key, .. } => Some(*key),
        }
    }

    /// 上げるテクスチャの RGBA と大きさ。
    pub fn texture(&self, frame: FrameRef) -> (Vec<u8>, u32, u32) {
        match self {
            Self::Full => (frame.rgba.to_vec(), frame.width, frame.height),
            Self::Baked { view, .. } => bake_window(frame, view),
        }
    }
}

/// スナップショットへ手元カメラの表示（重ね表示・BGA 枠・スキンの部品）を足す。
/// ライブ表示と動画出力で同じ見た目にするための共通処理。映せないときは `None`。
pub fn place_in_snapshot(
    snapshot: &mut RenderSnapshot,
    config: &HandCameraConfig,
    practice_mode: bool,
    skin_part: bool,
    frame: FrameRef,
) -> Option<Placement> {
    let view = config.view();
    if skin_part {
        snapshot.hand_camera_part = Some(HandCameraPart {
            texture_id: HAND_CAMERA_TEXTURE.0,
            frame_size: [frame.width, frame.height],
            view,
        });
        return Some(Placement::Full);
    }
    match config.display {
        HandCameraDisplayMode::Overlay => {
            snapshot.hand_camera = Some(HandCameraOverlay {
                texture_id: HAND_CAMERA_TEXTURE.0,
                frame_size: [frame.width, frame.height],
                x_percent: config.normalized().overlay_x_percent as f32,
                y_percent: config.normalized().overlay_y_percent as f32,
                width_percent: config.normalized().overlay_width_percent as f32,
                opacity: config.normalized().overlay_opacity_percent as f32 / 100.0,
                view,
            });
            Some(Placement::Full)
        }
        HandCameraDisplayMode::BgaFrame => {
            // 練習モードではBGA枠に練習設定が出るため映さない。
            if practice_mode {
                return None;
            }
            // 映る間だけ BGA を置き換える。映るまでは通常の BGA のまま。
            // 映像の伸縮はテクスチャを作り直さない。4:3 / 16:9 はスキンへ渡す元の大きさ（収め方を
            // 決める縦横比）へ足し、「自由」は配置の後で掛けられるように伸縮そのものを渡す。
            let (width, height) = baked_size(frame, &view);
            let stretch = view.aspect.stretch([frame.width, frame.height]);
            snapshot.bga_base = Some(DisplayBgaFrame::opaque(
                HAND_CAMERA_TEXTURE.0,
                width as f32 * stretch.fit_ratio,
                height as f32,
            ));
            snapshot.hand_camera_bga_stretch = Some(stretch);
            snapshot.bga_layer = None;
            snapshot.bga_layer2 = None;
            snapshot.bga_poor = None;
            Some(Placement::Baked { key: bake_key(&view), view })
        }
    }
}

impl Default for HandCameraRuntime {
    fn default() -> Self {
        Self::new()
    }
}

/// 手元カメラを開いておく画面か。
///
/// 選曲・決定・プレイ・結果のあいだは開いたままにする（曲ごとに開き直すと、プレイの頭で映像が出るまで
/// 間が空くため）。タイトル・モード選択では開かない。映像をGPUへ上げて描くのはプレイ画面だけで、
/// ほかの画面では取得するだけ。
pub fn camera_screen(select: bool, decide: bool, play: bool, result: bool) -> bool {
    select || decide || play || result
}

/// GPU へ上げるテクスチャ内容。
pub struct CameraTexture {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

fn bake_key(view: &HandCameraView) -> BakeKey {
    let q = |value: f32| (value * 1000.0).round() as i64 as u32;
    BakeKey {
        view: [
            u32::from(view.flip_horizontal) | (u32::from(view.flip_vertical) << 1),
            q(view.zoom),
            q(view.crop_x),
            q(view.crop_y),
            q(view.offset_x),
            q(view.offset_y),
            0,
        ],
    }
}

/// BGA 枠表示で切り出す範囲（元映像のピクセル）。
///
/// 枠の大きさと拡大方法はスキンが決めるため、アプリ側では映す範囲だけを切り出す。
/// 表示位置のずれは、映す範囲を逆向きに動かして表す（範囲は映像の端で止まる）。
fn bake_rect(frame_size: [u32; 2], view: &HandCameraView) -> [u32; 4] {
    let (mut wx, mut wy, size) = crop_window(view);
    wx = (wx - view.offset_x.clamp(-1.0, 1.0) * size).clamp(0.0, 1.0 - size);
    wy = (wy - view.offset_y.clamp(-1.0, 1.0) * size).clamp(0.0, 1.0 - size);
    let [fw, fh] = frame_size;
    let w = ((size * fw as f32).round() as u32).clamp(1, fw);
    let h = ((size * fh as f32).round() as u32).clamp(1, fh);
    let x = ((wx * fw as f32).round() as u32).min(fw - w);
    let y = ((wy * fh as f32).round() as u32).min(fh - h);
    [x, y, w, h]
}

fn baked_size(frame: FrameRef, view: &HandCameraView) -> (u32, u32) {
    let [_, _, w, h] = bake_rect([frame.width, frame.height], view);
    (w, h)
}

/// 見た目の向き（反転後）の範囲を切り出した RGBA。
fn bake_window<'a>(frame: impl Into<FrameRef<'a>>, view: &HandCameraView) -> (Vec<u8>, u32, u32) {
    let frame = frame.into();
    let [x, y, w, h] = bake_rect([frame.width, frame.height], view);
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    // 反転は見た目の向きの範囲に対して行う。見た目の範囲は反転前の元映像では鏡像の位置にある。
    let src_x = if view.flip_horizontal { frame.width - x - w } else { x };
    let src_y = if view.flip_vertical { frame.height - y - h } else { y };
    for row in 0..h {
        let source_row = if view.flip_vertical { src_y + (h - 1 - row) } else { src_y + row };
        let start = (source_row as usize * frame.width as usize + src_x as usize) * 4;
        let line = &frame.rgba[start..start + w as usize * 4];
        if view.flip_horizontal {
            out.extend(line.as_chunks::<4>().0.iter().rev().flatten());
        } else {
            out.extend_from_slice(line);
        }
    }
    (out, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    fn config(enabled: bool, device: &str) -> HandCameraConfig {
        HandCameraConfig { enabled, device_name: device.into(), ..Default::default() }
    }

    struct Counting(Arc<AtomicUsize>);
    fn counting_runtime() -> (HandCameraRuntime, Arc<AtomicUsize>) {
        let opens = Arc::new(AtomicUsize::new(0));
        let counter = Counting(opens.clone());
        let opener: Arc<Opener> = Arc::new(move |_, _, _| {
            counter.0.fetch_add(1, Ordering::Relaxed);
            Err("no camera in tests".to_string())
        });
        let timings = CaptureTimings {
            retry_delays: vec![Duration::from_secs(60)],
            ..CaptureTimings::default()
        };
        (HandCameraRuntime::with_opener(opener, timings), opens)
    }

    fn wait_for(opens: &AtomicUsize, count: usize) {
        for _ in 0..200 {
            if opens.load(Ordering::Relaxed) >= count {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("opener was not called {count} times");
    }

    #[test]
    fn off_or_no_device_or_wrong_screen_creates_nothing() {
        let (mut runtime, opens) = counting_runtime();
        runtime.sync(&config(false, "Cam"), true);
        runtime.sync(&config(true, ""), true);
        runtime.sync(&config(true, "Cam"), false);
        assert!(!runtime.is_capturing());
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(opens.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn opens_once_for_play_and_closes_on_leaving_or_turning_off() {
        let (mut runtime, opens) = counting_runtime();
        let on = config(true, "Cam");
        runtime.sync(&on, true);
        runtime.sync(&on, true);
        assert!(runtime.is_capturing());
        wait_for(&opens, 1);
        runtime.sync(&on, false);
        assert!(!runtime.is_capturing());
        runtime.sync(&on, true);
        wait_for(&opens, 2);
        runtime.sync(&config(false, "Cam"), true);
        assert!(!runtime.is_capturing());
    }

    #[test]
    fn display_changes_do_not_reopen_but_capture_changes_do() {
        let (mut runtime, opens) = counting_runtime();
        let base = config(true, "Cam");
        runtime.sync(&base, true);
        wait_for(&opens, 1);
        let tweaked = HandCameraConfig {
            flip_horizontal: true,
            zoom_percent: 250,
            display: HandCameraDisplayMode::BgaFrame,
            ..base.clone()
        };
        runtime.sync(&tweaked, true);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(opens.load(Ordering::Relaxed), 1);
        runtime.sync(&HandCameraConfig { fps: 15, ..base }, true);
        wait_for(&opens, 2);
    }

    #[test]
    fn open_failure_leaves_snapshot_untouched() {
        let (mut runtime, opens) = counting_runtime();
        let on = config(true, "Cam");
        runtime.sync(&on, true);
        wait_for(&opens, 1);
        let mut snapshot = RenderSnapshot::default();
        assert!(
            runtime.apply_to_snapshot(&mut snapshot, &on, false, false, Instant::now()).is_none()
        );
        assert!(snapshot.hand_camera.is_none() && snapshot.bga_base.is_none());
    }

    struct Steady;
    impl bmz_camera::FrameSource for Steady {
        fn next_frame(&mut self) -> Result<Option<CameraFrame>, String> {
            std::thread::sleep(Duration::from_millis(100));
            Ok(Some(CameraFrame {
                width: 4,
                height: 2,
                rgba: vec![9; 32],
                seq: 0,
                captured_at: Instant::now(),
            }))
        }
    }

    fn streaming_runtime(stale_after: Duration) -> HandCameraRuntime {
        let opener: Arc<Opener> = Arc::new(|_, _, _| Ok(Box::new(Steady)));
        let timings = CaptureTimings { stale_after, ..CaptureTimings::default() };
        HandCameraRuntime::with_opener(opener, timings)
    }

    fn wait_for_frame(runtime: &HandCameraRuntime) {
        for _ in 0..300 {
            if runtime.fresh_frame(Instant::now()).is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no frame arrived");
    }

    #[test]
    fn overlay_is_added_and_uploaded_once_per_frame() {
        let mut runtime = streaming_runtime(Duration::from_secs(5));
        let on = config(true, "Cam");
        runtime.sync(&on, true);
        wait_for_frame(&runtime);
        let mut snapshot = RenderSnapshot::default();
        let first = runtime.apply_to_snapshot(&mut snapshot, &on, false, false, Instant::now());
        assert!(first.is_some_and(|t| (t.width, t.height) == (4, 2) && t.rgba.len() == 32));
        let overlay = snapshot.hand_camera.expect("overlay");
        assert_eq!(overlay.frame_size, [4, 2]);
        assert_eq!(overlay.width_percent, 22.0);
        assert!(snapshot.bga_base.is_none());
        // 同じフレームは再アップロードしない。表示の調整が変わっても生フレームは同じ。
        let again = HandCameraConfig { zoom_percent: 200, ..on.clone() };
        let mut next = RenderSnapshot::default();
        assert!(
            runtime.apply_to_snapshot(&mut next, &again, false, false, Instant::now()).is_none()
        );
        assert_eq!(next.hand_camera.expect("overlay").view.zoom, 2.0);
    }

    #[test]
    fn bga_frame_mode_replaces_bga_but_not_in_practice() {
        let mut runtime = streaming_runtime(Duration::from_secs(5));
        let on =
            HandCameraConfig { display: HandCameraDisplayMode::BgaFrame, ..config(true, "Cam") };
        runtime.sync(&on, true);
        wait_for_frame(&runtime);
        let mut practice = RenderSnapshot::default();
        assert!(
            runtime.apply_to_snapshot(&mut practice, &on, true, false, Instant::now()).is_none()
        );
        assert!(practice.bga_base.is_none() && practice.hand_camera.is_none());

        let mut snapshot = RenderSnapshot {
            bga_layer: Some(DisplayBgaFrame::opaque(50_000, 1.0, 1.0)),
            ..Default::default()
        };
        let texture = runtime.apply_to_snapshot(&mut snapshot, &on, false, false, Instant::now());
        assert!(texture.is_some());
        let base = snapshot.bga_base.expect("camera replaces BGA");
        assert_eq!(base.texture_id, HAND_CAMERA_TEXTURE.0);
        assert!(snapshot.bga_layer.is_none() && snapshot.hand_camera.is_none());
        // 表示の調整を変えると、切り出し直して上げ直す。
        let zoomed = HandCameraConfig { zoom_percent: 200, ..on };
        let mut next = RenderSnapshot::default();
        let texture = runtime.apply_to_snapshot(&mut next, &zoomed, false, false, Instant::now());
        assert!(texture.is_some_and(|t| (t.width, t.height) == (2, 1)));
    }

    #[test]
    fn aspect_applies_to_every_display_without_reopening_or_reuploading() {
        use crate::config::hand_camera::HandCameraAspectMode;
        use bmz_render::hand_camera::HandCameraAspect;
        let mut runtime = streaming_runtime(Duration::from_secs(5));
        let bga =
            HandCameraConfig { display: HandCameraDisplayMode::BgaFrame, ..config(true, "Cam") };
        runtime.sync(&bga, true);
        wait_for_frame(&runtime);
        let mut plain = RenderSnapshot::default();
        assert!(
            runtime.apply_to_snapshot(&mut plain, &bga, false, false, Instant::now()).is_some()
        );
        let plain_base = plain.bga_base.unwrap();
        // 縦横比だけ変えても取得は開き直さず、切り出しも変わらないので上げ直さない。
        let wide = HandCameraConfig { aspect: HandCameraAspectMode::Ratio16x9, ..bga.clone() };
        runtime.sync(&wide, true);
        let mut next = RenderSnapshot::default();
        assert!(
            runtime.apply_to_snapshot(&mut next, &wide, false, false, Instant::now()).is_none()
        );
        let base = next.bga_base.unwrap();
        // 4x2 の映像を 16:9 へ伸ばす。高さは同じで、スキンへ渡す元の幅だけ変わる。
        assert_eq!(base.height, plain_base.height);
        assert!((base.width / base.height - 16.0 / 9.0).abs() < 1e-4, "{base:?}");
        // BGA 枠表示では、枠いっぱいに伸ばすスキンでも伸縮が効くよう、伸縮も渡る（4x2 → 16:9 で 16/9 ÷ 2）。
        let stretch = next.hand_camera_bga_stretch.expect("bga stretch");
        assert!((stretch.fit_ratio - 16.0 / 9.0 / 2.0).abs() < 1e-4, "{stretch:?}");
        assert_eq!(stretch.scale, [1.0, 1.0]);
        assert_eq!(plain.hand_camera_bga_stretch, Some(Default::default()));
        // 「自由」は元の大きさを変えず、横と縦の倍率を別々に渡す。
        let free = HandCameraConfig {
            aspect: HandCameraAspectMode::Free,
            stretch_x_percent: 150,
            stretch_y_percent: 75,
            ..bga.clone()
        };
        let mut separate = RenderSnapshot::default();
        runtime.apply_to_snapshot(&mut separate, &free, false, false, Instant::now());
        assert_eq!(separate.bga_base.unwrap().width, plain_base.width);
        assert_eq!(separate.hand_camera_bga_stretch.expect("free").scale, [1.5, 0.75]);
        // 重ね表示とスキンの部品には、同じ縦横比が表示の調整として渡る。
        for (display, skin_part) in
            [(HandCameraDisplayMode::Overlay, false), (HandCameraDisplayMode::BgaFrame, true)]
        {
            let config = HandCameraConfig { display, ..wide.clone() };
            let mut snapshot = RenderSnapshot::default();
            runtime.apply_to_snapshot(&mut snapshot, &config, false, skin_part, Instant::now());
            let view = if skin_part {
                snapshot.hand_camera_part.expect("part").view
            } else {
                snapshot.hand_camera.expect("overlay").view
            };
            assert_eq!(view.aspect, HandCameraAspect::Fixed(16.0 / 9.0));
        }
    }

    /// 設定で縦横比を変えてから、描画計画（重ね表示の矩形）に反映されるまでを通す。
    /// 保存した設定ファイルを読み直した値でも、開き直しなしで次のフレームから変わる。
    #[test]
    fn changing_the_aspect_setting_reshapes_the_drawn_overlay() {
        use crate::config::hand_camera::HandCameraAspectMode;
        use bmz_render::plan::{DrawCommand, DrawPlan};
        use bmz_render::scene::AppSceneSnapshot;
        let mut runtime = streaming_runtime(Duration::from_secs(5));
        let original = config(true, "Cam");
        runtime.sync(&original, true);
        wait_for_frame(&runtime);
        let drawn = |runtime: &mut HandCameraRuntime, config: &HandCameraConfig| {
            runtime.sync(config, true);
            let mut snapshot = RenderSnapshot { screen_size: [1280, 720], ..Default::default() };
            runtime.apply_to_snapshot(&mut snapshot, config, false, false, Instant::now());
            let plan = DrawPlan::from_scene(&AppSceneSnapshot::Play(snapshot));
            plan.commands
                .iter()
                .find_map(|command| match command {
                    DrawCommand::Image { texture, rect, .. } if *texture == HAND_CAMERA_TEXTURE => {
                        Some(*rect)
                    }
                    _ => None,
                })
                .expect("overlay is drawn")
        };
        let before = drawn(&mut runtime, &original);
        for mode in [
            HandCameraAspectMode::Ratio4x3,
            HandCameraAspectMode::Ratio16x9,
            HandCameraAspectMode::Free,
        ] {
            let mut changed = HandCameraConfig { aspect: mode, ..original.clone() };
            changed.stretch_x_percent = 100;
            changed.stretch_y_percent = 200;
            // 設定ファイルへ保存して読み直した値でも同じ。
            let saved = toml::to_string(&changed).unwrap();
            let changed: HandCameraConfig = toml::from_str(&saved).unwrap();
            let after = drawn(&mut runtime, &changed);
            // 4x2（2:1）の映像。幅は設定どおりで、高さだけ伸縮後の縦横比から決まる。
            assert!((after.width - before.width).abs() < 1e-5, "{mode:?} {after:?}");
            assert!((after.height - before.height).abs() > 1e-3, "{mode:?} {after:?} {before:?}");
        }
        assert!(runtime.is_capturing());
    }

    #[test]
    fn skin_part_gets_the_whole_frame_and_replaces_overlay_and_bga_frame() {
        for display in [HandCameraDisplayMode::Overlay, HandCameraDisplayMode::BgaFrame] {
            let mut runtime = streaming_runtime(Duration::from_secs(5));
            let on = HandCameraConfig {
                display,
                zoom_percent: 200,
                flip_horizontal: true,
                ..config(true, "Cam")
            };
            runtime.sync(&on, true);
            wait_for_frame(&runtime);
            let mut snapshot = RenderSnapshot {
                bga_base: Some(DisplayBgaFrame::opaque(50_000, 1.0, 1.0)),
                ..Default::default()
            };
            let texture =
                runtime.apply_to_snapshot(&mut snapshot, &on, false, true, Instant::now());
            // 切り出しはスキンの部品が決めるので、映像全体を上げる（本体の切り出しは焼き込まない）。
            assert!(texture.is_some_and(|t| (t.width, t.height) == (4, 2)), "{display:?}");
            let part = snapshot.hand_camera_part.expect("part");
            assert_eq!(part.frame_size, [4, 2]);
            assert_eq!(part.texture_id, HAND_CAMERA_TEXTURE.0);
            assert!(part.view.flip_horizontal && part.view.zoom == 2.0);
            // 二重に出さない。BGA はそのまま。
            assert!(snapshot.hand_camera.is_none(), "{display:?}");
            assert_eq!(snapshot.bga_base.map(|b| b.texture_id), Some(50_000), "{display:?}");
        }
    }

    #[test]
    fn skin_part_is_shown_in_practice_and_hidden_when_stale() {
        let mut runtime = streaming_runtime(Duration::from_millis(500));
        let on = config(true, "Cam");
        runtime.sync(&on, true);
        wait_for_frame(&runtime);
        let mut snapshot = RenderSnapshot::default();
        assert!(
            runtime.apply_to_snapshot(&mut snapshot, &on, true, true, Instant::now()).is_some()
        );
        assert!(snapshot.hand_camera_part.is_some());
        let mut stale = RenderSnapshot::default();
        let later = Instant::now() + Duration::from_secs(2);
        assert!(runtime.apply_to_snapshot(&mut stale, &on, false, true, later).is_none());
        assert!(stale.hand_camera_part.is_none());
    }

    #[test]
    fn camera_stays_open_from_select_to_result_and_closes_elsewhere() {
        assert!(!camera_screen(false, false, false, false));
        for (select, decide, play, result) in [
            (true, false, false, false),
            (false, true, false, false),
            (false, false, true, false),
            (false, false, false, true),
        ] {
            assert!(camera_screen(select, decide, play, result));
        }
    }

    #[test]
    fn camera_stays_open_while_moving_between_screens_and_closes_off_screen() {
        let mut runtime = streaming_runtime(Duration::from_secs(5));
        let on = config(true, "Cam");
        runtime.sync(&on, camera_screen(true, false, false, false));
        wait_for_frame(&runtime);
        // 選曲 → 決定 → プレイ → 結果 → 選曲: 開き直さない（同じ取得のまま）。
        for screen in [
            (false, true, false, false),
            (false, false, true, false),
            (false, false, false, true),
            (true, false, false, false),
        ] {
            runtime.sync(&on, camera_screen(screen.0, screen.1, screen.2, screen.3));
            assert!(runtime.fresh_frame(Instant::now()).is_some());
        }
        // モード選択へ戻る（どの画面でもない）と閉じる。
        runtime.sync(&on, camera_screen(false, false, false, false));
        assert!(!runtime.is_capturing());
        // OFFなら選曲でも開かない。
        runtime.sync(&config(false, "Cam"), camera_screen(true, false, false, false));
        assert!(!runtime.is_capturing());
    }

    #[test]
    fn stale_frame_is_not_shown() {
        let mut runtime = streaming_runtime(Duration::from_millis(500));
        let on = config(true, "Cam");
        runtime.sync(&on, true);
        wait_for_frame(&runtime);
        let mut snapshot = RenderSnapshot::default();
        let later = Instant::now() + Duration::from_secs(2);
        assert!(runtime.apply_to_snapshot(&mut snapshot, &on, false, false, later).is_none());
        assert!(snapshot.hand_camera.is_none());
    }

    fn frame_4x2() -> CameraFrame {
        // 画素の赤成分に 0..8 を入れる。
        let mut rgba = Vec::new();
        for i in 0..8u8 {
            rgba.extend_from_slice(&[i, 0, 0, 255]);
        }
        CameraFrame { width: 4, height: 2, rgba, seq: 1, captured_at: Instant::now() }
    }

    fn reds(rgba: &[u8]) -> Vec<u8> {
        rgba.as_chunks::<4>().0.iter().map(|p| p[0]).collect()
    }

    #[test]
    fn bake_without_changes_is_the_whole_frame() {
        let (rgba, w, h) = bake_window(&frame_4x2(), &HandCameraView::default());
        assert_eq!((w, h), (4, 2));
        assert_eq!(reds(&rgba), [0, 1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn bake_flips_follow_the_picture() {
        let h = HandCameraView { flip_horizontal: true, ..Default::default() };
        assert_eq!(reds(&bake_window(&frame_4x2(), &h).0), [3, 2, 1, 0, 7, 6, 5, 4]);
        let v = HandCameraView { flip_vertical: true, ..Default::default() };
        assert_eq!(reds(&bake_window(&frame_4x2(), &v).0), [4, 5, 6, 7, 0, 1, 2, 3]);
    }

    #[test]
    fn bake_zoom_crops_and_crop_position_moves_the_window() {
        let zoomed = HandCameraView { zoom: 2.0, crop_x: 0.0, crop_y: 0.0, ..Default::default() };
        let (rgba, w, h) = bake_window(&frame_4x2(), &zoomed);
        assert_eq!((w, h), (2, 1));
        assert_eq!(reds(&rgba), [0, 1]);
        let right = HandCameraView { zoom: 2.0, crop_x: 1.0, crop_y: 1.0, ..Default::default() };
        assert_eq!(reds(&bake_window(&frame_4x2(), &right).0), [6, 7]);
        // 左右反転しても、見た目で右（X が大きい）側を映す。見た目の右は元映像の左。
        let flipped = HandCameraView { flip_horizontal: true, ..right };
        assert_eq!(reds(&bake_window(&frame_4x2(), &flipped).0), [5, 4]);
    }
}
