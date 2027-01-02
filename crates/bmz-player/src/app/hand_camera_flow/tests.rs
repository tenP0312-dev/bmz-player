//! 画面の移り変わりごとの、手元カメラの開閉と一時録画。実デバイスの代わりに偽の取得元を使う。

use std::sync::atomic::{AtomicU8, AtomicUsize};

use bmz_camera::{CameraFrame, CaptureTimings, FrameSource, Opener};

use super::*;
use crate::config::hand_camera::HandCameraConfig;
use crate::hand_camera::HandCameraRuntime;
use crate::hand_camera_recording::{HandCameraRecording, RecordingTick, RecordingView};

#[derive(Default)]
struct Device {
    /// 開いた回数。映像の画素にも入れ、どの回に開いた映像かを見分ける。
    opens: AtomicU8,
    /// 今開いている数と、同時に開いた数の最大。
    open_now: AtomicUsize,
    most_open: AtomicUsize,
}

struct FakeSource {
    device: Arc<Device>,
    generation: u8,
    close_time: Duration,
}

impl FrameSource for FakeSource {
    fn next_frame(&mut self) -> Result<Option<CameraFrame>, String> {
        std::thread::sleep(Duration::from_millis(5));
        Ok(Some(CameraFrame {
            width: 16,
            height: 16,
            rgba: vec![self.generation; 16 * 16 * 4],
            seq: 0,
            captured_at: Instant::now(),
        }))
    }
}

impl Drop for FakeSource {
    fn drop(&mut self) {
        std::thread::sleep(self.close_time);
        self.device.open_now.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Camera {
    runtime: HandCameraRuntime,
    config: HandCameraConfig,
    device: Arc<Device>,
}

impl Camera {
    fn new() -> Self {
        Self::with_times(Duration::ZERO, Duration::ZERO)
    }

    fn with_times(open_time: Duration, close_time: Duration) -> Self {
        let device = Arc::<Device>::default();
        let opener: Arc<Opener> = {
            let device = device.clone();
            Arc::new(move |_, _, _| {
                let now = device.open_now.fetch_add(1, Ordering::SeqCst) + 1;
                device.most_open.fetch_max(now, Ordering::SeqCst);
                let generation = device.opens.fetch_add(1, Ordering::SeqCst) + 1;
                std::thread::sleep(open_time);
                Ok(Box::new(FakeSource { device: device.clone(), generation, close_time }))
            })
        };
        let timings =
            CaptureTimings { stale_after: Duration::from_secs(5), ..CaptureTimings::default() };
        Self {
            runtime: HandCameraRuntime::with_opener(opener, timings),
            config: HandCameraConfig {
                enabled: true,
                device_name: "Cam".into(),
                ..Default::default()
            },
            device,
        }
    }

    fn show(&mut self, scene: CameraScene) {
        let started = Instant::now();
        self.runtime.sync(&self.config, camera_needed(scene));
        assert!(started.elapsed() < Duration::from_millis(300), "the window thread must not wait");
    }

    fn view(&mut self, view: AppViewState) {
        self.show(camera_scene(view, false, false, None));
    }

    fn result_exit(&mut self, action: ResultExitAction) {
        self.show(camera_scene(AppViewState::Result, false, false, Some(&action)));
    }

    /// 映っている映像が、何回目に開いたものか。
    fn shown(&self) -> Option<u8> {
        self.runtime.fresh_frame(Instant::now()).map(|frame| frame.rgba[0])
    }

    fn wait_frame(&self) -> u8 {
        wait_until(|| self.shown().is_some());
        self.shown().unwrap()
    }

    /// 取得が止まり、デバイスも閉じた。
    fn assert_closed(&self) {
        assert!(!self.runtime.is_capturing());
        assert!(self.shown().is_none());
        wait_until(|| self.device.open_now.load(Ordering::SeqCst) == 0);
    }

    fn opens(&self) -> u8 {
        self.device.opens.load(Ordering::SeqCst)
    }
}

fn wait_until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn opens_at_decide_stays_through_play_and_closes_at_result() {
    let mut camera = Camera::new();
    for view in [AppViewState::Title, AppViewState::ModeSelect, AppViewState::Select] {
        camera.view(view);
        camera.assert_closed();
    }
    assert_eq!(camera.opens(), 0);
    camera.view(AppViewState::Decide);
    assert_eq!(camera.wait_frame(), 1);
    camera.view(AppViewState::Play);
    assert_eq!(camera.shown(), Some(1), "play starts with the picture already there");
    camera.view(AppViewState::Result);
    camera.assert_closed();
    camera.view(AppViewState::Select);
    camera.assert_closed();
    // 次の曲では開き直す。
    camera.view(AppViewState::Decide);
    assert_eq!(camera.wait_frame(), 2);
}

#[test]
fn without_decide_it_opens_on_entering_play_and_never_holds_play_back() {
    let mut camera = Camera::with_times(Duration::from_millis(150), Duration::ZERO);
    camera.view(AppViewState::Select);
    camera.view(AppViewState::Play);
    // まだ開けていない間は、映像なしのまま進む。
    let mut snapshot = bmz_render::snapshot::RenderSnapshot::default();
    let config = camera.config.clone();
    let now = Instant::now();
    assert!(camera.runtime.apply_to_snapshot(&mut snapshot, &config, false, false, now).is_none());
    assert!(snapshot.hand_camera.is_none());
    camera.wait_frame();
    let now = Instant::now();
    assert!(camera.runtime.apply_to_snapshot(&mut snapshot, &config, false, false, now).is_some());
    assert!(snapshot.hand_camera.is_some());
}

#[test]
fn cancelling_decide_closes_even_while_the_device_is_opening() {
    let mut camera = Camera::with_times(Duration::from_millis(100), Duration::ZERO);
    camera.view(AppViewState::Decide);
    wait_until(|| camera.opens() == 1);
    // 取り消しの演出の間（まだ決定画面）から閉じる。
    camera.show(camera_scene(AppViewState::Decide, false, true, None));
    camera.assert_closed();
    camera.view(AppViewState::Select);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(camera.opens(), 1);
}

#[test]
fn consecutive_plays_keep_the_same_capture() {
    let mut camera = Camera::new();
    camera.view(AppViewState::Play);
    camera.wait_frame();
    // すぐやり直し・ノンストップの次の曲は、プレイ画面のまま。フォルダのオート再生も同じ。
    for _ in 0..3 {
        camera.view(AppViewState::Play);
    }
    // プレイから決定画面へ直接入る場合も閉じない。
    camera.view(AppViewState::Decide);
    camera.view(AppViewState::Play);
    assert_eq!(camera.shown(), Some(1));
    assert_eq!(camera.opens(), 1);
}

#[test]
fn course_closes_at_the_stage_result_and_reopens_when_advancing() {
    let mut camera = Camera::new();
    camera.view(AppViewState::Play);
    camera.wait_frame();
    camera.view(AppViewState::Result);
    camera.assert_closed();
    // 次の曲へ進む操作をしたら、結果画面の終了演出の間に開き始める。
    camera.result_exit(ResultExitAction::AdvanceCourse);
    assert_eq!(camera.wait_frame(), 2);
    camera.view(AppViewState::Play);
    assert_eq!(camera.shown(), Some(2));
    camera.view(AppViewState::Result);
    camera.result_exit(ResultExitAction::FinishCourse);
    camera.assert_closed();
}

#[test]
fn only_a_certain_retry_opens_during_the_result_exit() {
    use ResultExitAction::*;
    for action in [Leave, HeldLanes, HeldCourseLanes, FinishCourse] {
        let mut camera = Camera::new();
        camera.result_exit(action);
        camera.assert_closed();
        assert_eq!(camera.opens(), 0);
    }
    for action in [
        Retry(ResultRetryMode::SameArrange),
        Retry(ResultRetryMode::DifferentArrange),
        RetryCourseSameArrange,
    ] {
        let mut camera = Camera::new();
        camera.result_exit(action);
        camera.wait_frame();
    }
}

#[test]
fn reopening_at_once_waits_for_the_old_device_and_never_shows_its_frames() {
    let mut camera = Camera::with_times(Duration::ZERO, Duration::from_millis(500));
    camera.view(AppViewState::Play);
    assert_eq!(camera.wait_frame(), 1);
    camera.view(AppViewState::Result);
    // `show` が閉じ終わりを待たないことも確かめている。
    camera.view(AppViewState::Play);
    assert_eq!(camera.shown(), None, "the previous play's picture must not remain");
    assert_eq!(camera.wait_frame(), 2);
    assert_eq!(camera.device.most_open.load(Ordering::SeqCst), 1);
}

#[test]
fn turning_off_exiting_and_viewer_waiting_close_the_camera() {
    let mut camera = Camera::new();
    camera.view(AppViewState::Play);
    camera.wait_frame();
    camera.config.enabled = false;
    camera.view(AppViewState::Play);
    camera.assert_closed();
    camera.config.enabled = true;
    camera.view(AppViewState::Play);
    camera.wait_frame();
    camera.show(camera_scene(AppViewState::Play, true, false, None));
    camera.assert_closed();
    camera.view(AppViewState::Play);
    camera.wait_frame();
    camera.runtime.close();
    camera.assert_closed();
}

#[test]
fn closing_the_camera_keeps_the_finished_recording() {
    let dir = tempfile::tempdir().unwrap();
    let mut camera = Camera::new();
    let mut recording = HandCameraRecording::new(dir.path().to_path_buf());
    let mut tick = |camera: &Camera, view, chart_time_us| {
        let play = view == RecordingView::Play;
        let frame = camera.runtime.fresh_frame(Instant::now());
        recording.update(
            RecordingTick { view, wanted: play, ready: play, chart_time_us },
            frame.as_ref().map(|frame| (frame, 0)),
        );
    };
    // 映像が来る前に始まったプレイも、来た所から録る。
    camera.view(AppViewState::Play);
    tick(&camera, RecordingView::Play, -1_000_000);
    camera.wait_frame();
    for time in [0, 50_000, 100_000] {
        tick(&camera, RecordingView::Play, time);
        std::thread::sleep(Duration::from_millis(40));
    }
    camera.view(AppViewState::Result);
    camera.assert_closed();
    tick(&camera, RecordingView::Result, 0);
    // 結果画面に居る間も、閉じたまま持ち続ける。
    tick(&camera, RecordingView::Result, 0);
    let kept = recording.take_kept().expect("recording survives closing the camera");
    let index = bmz_camera::RecordingIndex::read(kept.path()).unwrap();
    let times: Vec<_> = index.entries.iter().map(|entry| entry.time_us).collect();
    assert_eq!(times.last(), Some(&100_000), "{times:?}");
    assert!(times.len() >= 3, "{times:?}");
}
