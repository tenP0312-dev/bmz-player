use std::sync::Arc;
use std::time::Instant;

use super::*;

fn frame(seq: u64, shade: u8) -> Arc<CameraFrame> {
    Arc::new(CameraFrame {
        width: 64,
        height: 48,
        rgba: [shade, shade, shade, 255].repeat(64 * 48),
        seq,
        captured_at: Instant::now(),
    })
}

fn files(dir: &Path) -> usize {
    std::fs::read_dir(dir).unwrap().count()
}

#[test]
fn records_frames_with_times_and_reads_them_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = HandcamRecorder::start(dir.path(), RecorderConfig::default()).unwrap();
    assert!(recorder.push(&frame(1, 20), -500_000));
    // 書き込みの待ち行列を空にしてから次を積む。
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(recorder.push(&frame(2, 200), 1_000_000));
    // 同じ seq は積まない。
    assert!(!recorder.push(&frame(2, 200), 1_010_000));
    let recording = recorder.finish().unwrap();
    assert_eq!(recording.frames(), 2);
    assert_eq!(recording.dropped(), 0);

    let index = RecordingIndex::read(recording.path()).unwrap();
    assert_eq!(index.entries.iter().map(|e| e.time_us).collect::<Vec<_>>(), [-500_000, 1_000_000]);
    let entry = index.entry_at(1_200_000, 500_000).unwrap();
    assert_eq!(entry.time_us, 1_000_000);
    let (width, height, rgba) = index.decode(recording.path(), entry).unwrap();
    assert_eq!((width, height), (64, 48));
    assert!(rgba[0].abs_diff(200) < 12);
}

#[test]
fn entry_at_leaves_gaps_empty() {
    let index = RecordingIndex {
        entries: vec![
            FrameEntry { time_us: 0, offset: 0, len: 0 },
            FrameEntry { time_us: 100_000, offset: 0, len: 0 },
            FrameEntry { time_us: 5_000_000, offset: 0, len: 0 },
        ],
    };
    assert_eq!(index.entry_at(-1, 1_000_000), None);
    assert_eq!(index.entry_at(50_000, 1_000_000).unwrap().time_us, 0);
    assert_eq!(index.entry_at(100_000, 1_000_000).unwrap().time_us, 100_000);
    // 途切れた所（最後のフレームから1秒超）は手元なし。
    assert_eq!(index.entry_at(2_000_000, 1_000_000), None);
    assert_eq!(index.entry_at(5_500_000, 1_000_000).unwrap().time_us, 5_000_000);
}

#[test]
fn downscales_wide_frames() {
    let big = Arc::new(CameraFrame {
        width: 400,
        height: 200,
        rgba: vec![128; 400 * 200 * 4],
        seq: 1,
        captured_at: Instant::now(),
    });
    let dir = tempfile::tempdir().unwrap();
    let mut recorder =
        HandcamRecorder::start(dir.path(), RecorderConfig { max_width: 100, quality: 50 }).unwrap();
    recorder.push(&big, 0);
    let recording = recorder.finish().unwrap();
    let index = RecordingIndex::read(recording.path()).unwrap();
    let (width, height, _) = index.decode(recording.path(), index.entries[0]).unwrap();
    assert_eq!((width, height), (100, 50));
}

#[test]
fn full_queue_drops_frames_without_blocking() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = HandcamRecorder::start(dir.path(), RecorderConfig::default()).unwrap();
    let started = Instant::now();
    let mut accepted = 0;
    for seq in 1..=2000 {
        accepted += u64::from(recorder.push(&frame(seq, 90), seq as i64 * 1000));
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "push must not wait");
    let recording = recorder.finish().unwrap();
    assert_eq!(recording.frames(), accepted);
    assert_eq!(recording.frames() + recording.dropped(), 2000);
}

#[test]
fn dropping_removes_the_file_in_every_state() {
    let dir = tempfile::tempdir().unwrap();
    let recorder = HandcamRecorder::start(dir.path(), RecorderConfig::default()).unwrap();
    assert_eq!(files(dir.path()), 1);
    drop(recorder);
    assert_eq!(files(dir.path()), 0);

    let recorder = HandcamRecorder::start(dir.path(), RecorderConfig::default()).unwrap();
    let recording = recorder.finish().unwrap();
    assert_eq!(files(dir.path()), 1);
    drop(recording);
    assert_eq!(files(dir.path()), 0);
}

#[test]
fn truncated_tail_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = HandcamRecorder::start(dir.path(), RecorderConfig::default()).unwrap();
    recorder.push(&frame(1, 50), 10);
    let recording = recorder.finish().unwrap();
    let mut file = OpenOptions::new().append(true).open(recording.path()).unwrap();
    file.write_all(&[1, 2, 3, 4, 5, 6, 7, 8, 255, 255, 0, 0, 9]).unwrap();
    let index = RecordingIndex::read(recording.path()).unwrap();
    assert_eq!(index.entries.len(), 1);
}

#[test]
fn cleanup_removes_only_unowned_leftovers() {
    let dir = tempfile::tempdir().unwrap();
    // 落ちて残ったもの（ロックなし）。
    std::fs::write(dir.path().join(format!("{FILE_PREFIX}1-a.bin")), b"leftover").unwrap();
    // 無関係なファイルは触らない。
    std::fs::write(dir.path().join("keep.txt"), b"x").unwrap();
    // 録画中・保持中のもの（ロックあり）は消さない。
    let live = HandcamRecorder::start(dir.path(), RecorderConfig::default()).unwrap();
    assert_eq!(cleanup_stale(dir.path()), 1);
    assert!(dir.path().join("keep.txt").exists());
    assert!(live.path().exists());
    let held = live.finish().unwrap();
    assert_eq!(cleanup_stale(dir.path()), 0);
    assert!(held.path().exists());
}
