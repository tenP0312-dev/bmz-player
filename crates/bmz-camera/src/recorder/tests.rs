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

/// カメラの映像に似せた絵（なだらかな背景、細かい模様、弱いノイズ）。
fn camera_like(width: u32, height: u32, seq: u64) -> Arc<CameraFrame> {
    let mut noise = seq.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            noise ^= noise << 13;
            noise ^= noise >> 7;
            noise ^= noise << 17;
            let grain = (noise % 9) as u32;
            let edge = if ((x + seq as u32 * 4) / 24 + y / 24).is_multiple_of(2) { 40 } else { 0 };
            let r = (x * 160 / width + edge + grain).min(255) as u8;
            let g = (y * 160 / height + edge + grain).min(255) as u8;
            let b = (90 + edge / 2 + grain) as u8;
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    Arc::new(CameraFrame { width, height, rgba, seq, captured_at: Instant::now() })
}

#[cfg(unix)]
fn process_cpu_seconds() -> f64 {
    // SAFETY: getrusage は渡した構造体へ書くだけ。
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        usage
    };
    let seconds = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
    seconds(usage.ru_utime) + seconds(usage.ru_stime)
}

/// 実時間の間隔でフレームを渡し、落ちた数・CPU時間・ファイルの大きさを測る。
///
/// `cargo test -p bmz-camera --release --locked recording_load -- --ignored --nocapture`
#[cfg(unix)]
#[test]
#[ignore = "benchmark"]
fn recording_load() {
    use std::time::Duration;
    const SECONDS: u64 = 10;
    let config = RecorderConfig {
        max_width: std::env::var("BENCH_WIDTH").ok().and_then(|v| v.parse().ok()).unwrap_or(1920),
        quality: std::env::var("BENCH_QUALITY").ok().and_then(|v| v.parse().ok()).unwrap_or(90),
    };
    for (width, height) in [(1280, 720), (1920, 1080)] {
        let frames: Vec<_> = (1..=8).map(|seq| camera_like(width, height, seq)).collect();
        for fps in [30, 60] {
            let dir = tempfile::tempdir().unwrap();
            let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
            let threads = std::env::var("BENCH_THREADS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(|| encoder_threads(cpus));
            let mut recorder = HandcamRecorder::start_with(dir.path(), config, threads).unwrap();
            let cpu = process_cpu_seconds();
            let started = Instant::now();
            let total = SECONDS * fps;
            for i in 0..total {
                let due = Duration::from_micros(i * 1_000_000 / fps);
                std::thread::sleep(due.saturating_sub(started.elapsed()));
                recorder.push(&frames[i as usize % frames.len()], i as i64);
            }
            let recording = recorder.finish().unwrap();
            let cpu = process_cpu_seconds() - cpu;
            // 動画出力は、録ったフレームを1枚ずつ戻して重ねる。
            let index = RecordingIndex::read(recording.path()).unwrap();
            let decoding = Instant::now();
            for entry in index.entries.iter().take(30) {
                index.decode(recording.path(), *entry).unwrap();
            }
            let decode_ms = decoding.elapsed().as_secs_f64() * 1e3 / 30.0;
            let bytes = std::fs::metadata(recording.path()).unwrap().len();
            let per_frame = bytes as f64 / recording.frames().max(1) as f64;
            println!(
                "{config:?} threads {threads} {height}p{fps}: pushed {total}, dropped {}, cpu {:.1}s / {SECONDS}s, \
                 {:.0} KB/frame, 120s = {:.0} MB, decode {decode_ms:.1} ms/frame",
                recording.dropped(),
                cpu,
                per_frame / 1e3,
                per_frame * (fps * 120) as f64 / 1e6,
            );
        }
    }
}

#[test]
fn parallel_encoding_keeps_frames_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder =
        HandcamRecorder::start_with(dir.path(), RecorderConfig::default(), 4).unwrap();
    // 大きい（圧縮が遅い）映像の後に小さい映像を続け、圧縮の終わる順を入れ替える。
    let mut accepted = Vec::new();
    for seq in 1..=24u64 {
        let next =
            if seq % 4 == 1 { camera_like(640, 480, seq) } else { frame(seq, seq as u8 * 10) };
        if recorder.push(&next, seq as i64) {
            accepted.push(seq as i64);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let recording = recorder.finish().unwrap();
    assert_eq!(recording.frames() + recording.dropped(), 24);
    let index = RecordingIndex::read(recording.path()).unwrap();
    assert_eq!(index.entries.iter().map(|e| e.time_us).collect::<Vec<_>>(), accepted);
    // 時刻と中身の組も入れ替わらない。
    for entry in &index.entries {
        let (width, _, rgba) = index.decode(recording.path(), *entry).unwrap();
        if width == 64 {
            assert!(rgba[0].abs_diff(entry.time_us as u8 * 10) < 6);
        } else {
            assert_eq!(entry.time_us % 4, 1);
        }
    }
}

#[test]
fn encoder_threads_leave_cpus_for_the_game_and_are_capped() {
    assert_eq!([1, 2, 4, 8, 64].map(encoder_threads), [1, 1, 2, MAX_ENCODERS, MAX_ENCODERS]);
}
