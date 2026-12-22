use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use super::*;

fn frame(seq: u64) -> Arc<CameraFrame> {
    Arc::new(CameraFrame {
        width: 32,
        height: 24,
        rgba: [10, 20, 30, 255].repeat(32 * 24),
        seq,
        captured_at: Instant::now(),
    })
}

fn tick(view: RecordingView, wanted: bool, ready: bool, time_ms: i64) -> RecordingTick {
    RecordingTick { view, wanted, ready, chart_time_us: time_ms * 1000 }
}

fn count(dir: &Path) -> usize {
    std::fs::read_dir(dir).unwrap().count()
}

fn recording(dir: &Path) -> HandCameraRecording {
    HandCameraRecording::new(dir.to_path_buf())
}

#[test]
fn nothing_is_created_when_not_wanted() {
    let dir = tempfile::tempdir().unwrap();
    let mut rec = recording(dir.path());
    let f = frame(1);
    for time in [-3000, 0, 5000] {
        rec.update(tick(RecordingView::Play, false, true, time), Some((&f, 0)));
    }
    rec.update(tick(RecordingView::Result, false, false, 0), None);
    assert!(!rec.is_recording() && !rec.has_kept());
    assert_eq!(count(dir.path()), 0);
}

#[test]
fn nothing_starts_while_loading() {
    let dir = tempfile::tempdir().unwrap();
    let mut rec = recording(dir.path());
    rec.update(tick(RecordingView::Play, true, false, -9000), None);
    assert!(!rec.is_recording());
    assert_eq!(count(dir.path()), 0);
}

#[test]
fn records_from_ready_and_is_kept_on_result_then_dropped_after() {
    let dir = tempfile::tempdir().unwrap();
    let mut rec = recording(dir.path());
    rec.update(tick(RecordingView::Play, true, true, -2000), Some((&frame(1), 0)));
    assert!(rec.is_recording());
    std::thread::sleep(std::time::Duration::from_millis(80));
    rec.update(tick(RecordingView::Play, true, true, 1000), Some((&frame(2), 33_000)));
    rec.update(tick(RecordingView::Result, true, false, 0), None);
    assert!(rec.has_kept());
    let kept = rec.take_kept().unwrap();
    // 時刻は「今の譜面時刻 − 映像の古さ」。
    let index = bmz_camera::RecordingIndex::read(kept.path()).unwrap();
    assert_eq!(index.entries.first().unwrap().time_us, -2_000_000);
    assert_eq!(index.entries.last().unwrap().time_us, 1_000_000 - 33_000);
    // 受け取ったあとは持ち主が消す。
    drop(kept);
    assert_eq!(count(dir.path()), 0);

    // 持ったまま結果画面を出ると捨てる。
    rec.update(tick(RecordingView::Play, true, true, 0), Some((&frame(3), 0)));
    rec.update(tick(RecordingView::Result, true, false, 0), None);
    assert!(rec.has_kept());
    assert_eq!(count(dir.path()), 1);
    rec.update(tick(RecordingView::Other, true, false, 0), None);
    assert!(!rec.has_kept());
    assert_eq!(count(dir.path()), 0);
}

#[test]
fn retry_and_next_play_discard_the_old_recording() {
    let dir = tempfile::tempdir().unwrap();
    let mut rec = recording(dir.path());
    rec.update(tick(RecordingView::Play, true, true, 60_000), Some((&frame(1), 0)));
    assert_eq!(count(dir.path()), 1);
    // 再試行: ロード中（ready なし）を挟む。
    rec.update(tick(RecordingView::Play, true, false, -9000), None);
    assert!(!rec.is_recording());
    assert_eq!(count(dir.path()), 0);
    // 結果画面の録画は、次のプレイに入った時点で捨てる。
    rec.update(tick(RecordingView::Play, true, true, 0), None);
    rec.update(tick(RecordingView::Result, true, false, 0), None);
    assert!(rec.has_kept());
    rec.update(tick(RecordingView::Play, true, false, -9000), None);
    assert!(!rec.has_kept());
    assert_eq!(count(dir.path()), 0);
}

#[test]
fn time_rewinding_restarts_without_a_loading_frame() {
    let dir = tempfile::tempdir().unwrap();
    let mut rec = recording(dir.path());
    rec.update(tick(RecordingView::Play, true, true, 90_000), None);
    rec.update(tick(RecordingView::Play, true, true, -3000), None);
    assert!(rec.is_recording());
    assert_eq!(count(dir.path()), 1, "the old file is removed and a new one started");
}

#[test]
fn quitting_to_select_or_turning_off_discards() {
    let dir = tempfile::tempdir().unwrap();
    let mut rec = recording(dir.path());
    rec.update(tick(RecordingView::Play, true, true, 0), None);
    rec.update(tick(RecordingView::Other, true, true, 0), None);
    assert_eq!(count(dir.path()), 0);
    rec.update(tick(RecordingView::Play, true, true, 0), None);
    // 録画中に設定をOFFにした（または対象外になった）。
    rec.update(tick(RecordingView::Play, false, true, 100), None);
    assert!(!rec.is_recording());
    assert_eq!(count(dir.path()), 0);
}

#[test]
fn dropping_the_manager_removes_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut rec = recording(dir.path());
    rec.update(tick(RecordingView::Play, true, true, 0), None);
    assert_eq!(count(dir.path()), 1);
    drop(rec);
    assert_eq!(count(dir.path()), 0);
}

#[test]
fn unwritable_folder_does_not_stop_play() {
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("file");
    std::fs::write(&blocker, b"x").unwrap();
    let mut rec = recording(&blocker.join("sub"));
    rec.update(tick(RecordingView::Play, true, true, 0), Some((&frame(1), 0)));
    assert!(!rec.is_recording());
    rec.update(tick(RecordingView::Result, true, false, 0), None);
    assert!(!rec.has_kept());
}

fn guarded(dir: &Path, free: &Arc<AtomicU64>) -> HandCameraRecording {
    let free = free.clone();
    recording(dir).with_space_guard(SpaceGuard {
        reserve_bytes: 100,
        probe: Arc::new(move |_| Some(free.load(Ordering::Relaxed))),
        interval: std::time::Duration::ZERO,
    })
}

#[test]
fn low_space_records_nothing_and_tells_after_the_play() {
    let dir = tempfile::tempdir().unwrap();
    let mut rec = guarded(dir.path(), &Arc::new(AtomicU64::new(10)));
    rec.update(tick(RecordingView::Play, true, true, 0), Some((&frame(1), 0)));
    rec.update(tick(RecordingView::Result, true, false, 0), None);
    assert!(!rec.has_kept());
    assert_eq!(count(dir.path()), 0);
    assert_eq!(rec.take_notice(), Some(RecordingNotice::NotStarted));
    assert_eq!(rec.take_notice(), None);
}

#[test]
fn a_full_disk_save_drops_the_recording_and_succeeds_on_retry() {
    let dir = tempfile::tempdir().unwrap();
    let mut rec = guarded(dir.path(), &Arc::new(AtomicU64::new(1000)));
    rec.update(tick(RecordingView::Play, true, true, 0), Some((&frame(1), 0)));
    assert_eq!(count(dir.path()), 1);
    // 録画が場所をふさいでいる間は失敗する保存。
    let saved = save_with_space_retry(
        || match count(dir.path()) {
            0 => Ok("saved"),
            _ => Err(std::io::Error::from(std::io::ErrorKind::StorageFull).into()),
        },
        |error| crate::disk_space::is_disk_full(error) && rec.discard_for_space(),
    );
    assert_eq!(saved.unwrap(), "saved");
    assert_eq!(count(dir.path()), 0);
    // 同じプレイの残り（終了演出）では録り直さない。
    rec.update(tick(RecordingView::Play, true, true, 500), Some((&frame(2), 0)));
    assert!(!rec.is_recording());
    assert_eq!(count(dir.path()), 0);
    rec.update(tick(RecordingView::Result, true, false, 0), None);
    assert_eq!(rec.take_notice(), Some(RecordingNotice::Discarded));
    // 次のプレイは録る。
    rec.update(tick(RecordingView::Play, true, true, 0), Some((&frame(3), 0)));
    assert!(rec.is_recording());
}

#[test]
fn other_save_errors_keep_the_recording() {
    let dir = tempfile::tempdir().unwrap();
    let mut rec = recording(dir.path());
    rec.update(tick(RecordingView::Play, true, true, 0), Some((&frame(1), 0)));
    let saved: anyhow::Result<()> = save_with_space_retry(
        || anyhow::bail!("broken"),
        |error| crate::disk_space::is_disk_full(error) && rec.discard_for_space(),
    );
    assert!(saved.is_err());
    assert!(rec.is_recording());
}
