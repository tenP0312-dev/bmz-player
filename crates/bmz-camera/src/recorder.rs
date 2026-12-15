//! プレイ中の手元映像の一時録画。
//!
//! 取得スレッドとは別の専用スレッドが、フレームを1枚ずつJPEGにして一時ファイルへ追記する。
//! 各フレームには呼び出し側が決めた時刻（譜面の開始基準のμs）を付ける。呼び出し側（window
//! スレッド）は [`HandcamRecorder::push`] で渡すだけで、エンコードもディスク書き込みも待たない。
//! エンコードが追いつかず待ち行列が埋まったときは、新しいフレームを落とす（プレイを止めない）。
//!
//! ファイル形式（リトルエンディアン）: 先頭に `BMZHC1\n`、続けて繰り返し
//! `time_us: i64`、`len: u32`、`len` バイトのJPEG。途中で切れた末尾は読み飛ばす。
//!
//! 一時ファイルは作成時に排他ロックを取り、[`RecordingFile`] が持ち続ける。プロセスが落ちると
//! OSがロックを外すので、次の起動の [`cleanup_stale`] は「ロックが取れるファイル」だけを
//! 持ち主のいない残りものとして消す（動いている別のBMZ Playerのファイルは消さない）。

use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::thread::JoinHandle;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ExtendedColorType, RgbaImage};

use crate::capture::CameraFrame;

/// 一時ファイル名の接頭辞。起動時の片付けはこの名前だけを見る。
pub const FILE_PREFIX: &str = ".bmz-handcam-";
const MAGIC: &[u8; 7] = b"BMZHC1\n";
/// エンコード待ちに積むフレーム数。超えたら新しいフレームを落とす。
const QUEUE_DEPTH: usize = 3;

/// 録画の画質の上限。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecorderConfig {
    /// これより広い映像は縦横比を保って縮める。
    pub max_width: u32,
    /// JPEGの品質（1〜100）。
    pub quality: u8,
}

impl Default for RecorderConfig {
    fn default() -> Self {
        Self { max_width: 640, quality: 70 }
    }
}

#[derive(Debug, Default)]
struct Counters {
    written: AtomicU64,
    dropped: AtomicU64,
    failed: AtomicU64,
}

struct Job {
    frame: Arc<CameraFrame>,
    time_us: i64,
}

/// 録画中のレコーダー。[`finish`](Self::finish) で止めてファイルを受け取る。
/// 受け取らずに捨てると、スレッドを止めてファイルも消す。
pub struct HandcamRecorder {
    sender: Option<SyncSender<Job>>,
    thread: Option<JoinHandle<File>>,
    path: PathBuf,
    counters: Arc<Counters>,
    last_seq: Option<u64>,
}

/// 録画を終えた一時ファイル。持っている間はファイルを残し、捨てると消す。
#[derive(Debug)]
pub struct RecordingFile {
    path: PathBuf,
    /// ロックを持ち続けるために保持する。
    _lock: File,
    frames: u64,
    dropped: u64,
}

impl HandcamRecorder {
    /// `dir` に一時ファイルを作って録画を始める。ファイルを作れない・スレッドを起こせないときは `Err`。
    pub fn start(dir: &Path, config: RecorderConfig) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let path = dir.join(format!("{FILE_PREFIX}{}-{unique:x}.bin", std::process::id()));
        let mut file = OpenOptions::new().read(true).write(true).create_new(true).open(&path)?;
        let result = (|| {
            file.try_lock().map_err(|error| std::io::Error::other(error.to_string()))?;
            file.write_all(MAGIC)?;
            let (sender, receiver) = sync_channel::<Job>(QUEUE_DEPTH);
            let counters = Arc::new(Counters::default());
            let thread = {
                let counters = counters.clone();
                let file = file.try_clone()?;
                std::thread::Builder::new()
                    .name("bmz-camera-rec".into())
                    .spawn(move || write_loop(file, receiver, config, &counters))?
            };
            Ok((sender, thread, counters))
        })();
        match result {
            Ok((sender, thread, counters)) => Ok(Self {
                sender: Some(sender),
                thread: Some(thread),
                path,
                counters,
                last_seq: None,
            }),
            Err(error) => {
                drop(file);
                let _ = std::fs::remove_file(&path);
                Err(error)
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// フレームを時刻つきで渡す。同じ `seq` は1度だけ受け付け、待ち行列が埋まっていれば落とす。
    /// 戻り値は積めたかどうか。待たない。
    pub fn push(&mut self, frame: &Arc<CameraFrame>, time_us: i64) -> bool {
        if self.last_seq == Some(frame.seq) {
            return false;
        }
        self.last_seq = Some(frame.seq);
        let Some(sender) = &self.sender else {
            return false;
        };
        match sender.try_send(Job { frame: frame.clone(), time_us }) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                self.counters.dropped.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
    }

    /// 落としたフレーム数（待ち行列あふれ・書き込み失敗）。
    pub fn dropped(&self) -> u64 {
        self.counters.dropped.load(Ordering::Relaxed) + self.counters.failed.load(Ordering::Relaxed)
    }

    /// 積んだ分を書き終えて止め、ファイルを返す。書き込みスレッドが落ちていれば `None`（ファイルも消す）。
    pub fn finish(mut self) -> Option<RecordingFile> {
        drop(self.sender.take());
        let lock = self.thread.take()?.join().ok()?;
        let path = std::mem::take(&mut self.path);
        Some(RecordingFile {
            path,
            _lock: lock,
            frames: self.counters.written.load(Ordering::Relaxed),
            dropped: self.dropped(),
        })
    }
}

impl Drop for HandcamRecorder {
    fn drop(&mut self) {
        drop(self.sender.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        if !self.path.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

impl RecordingFile {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 書き込めたフレーム数。
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// 落としたフレーム数。
    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}

impl Drop for RecordingFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn write_loop(
    file: File,
    receiver: std::sync::mpsc::Receiver<Job>,
    config: RecorderConfig,
    counters: &Counters,
) -> File {
    let mut writer = BufWriter::new(file);
    let mut broken = false;
    for job in receiver {
        if broken {
            counters.failed.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        let Some(jpeg) = encode_jpeg(&job.frame, config) else {
            counters.failed.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        let written = writer
            .write_all(&job.time_us.to_le_bytes())
            .and_then(|()| writer.write_all(&(jpeg.len() as u32).to_le_bytes()))
            .and_then(|()| writer.write_all(&jpeg));
        match written {
            Ok(()) => {
                counters.written.fetch_add(1, Ordering::Relaxed);
            }
            Err(error) => {
                tracing::warn!(%error, "手元の一時録画へ書けません。以降のフレームを捨てます");
                broken = true;
                counters.failed.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    let _ = writer.flush();
    writer.into_parts().0
}

fn encode_jpeg(frame: &CameraFrame, config: RecorderConfig) -> Option<Vec<u8>> {
    let image = RgbaImage::from_raw(frame.width, frame.height, frame.rgba.clone())?;
    let image = if frame.width > config.max_width.max(2) {
        let width = config.max_width.max(2);
        let height = (u64::from(frame.height) * u64::from(width) / u64::from(frame.width)).max(2);
        image::imageops::resize(&image, width, height as u32, FilterType::Triangle)
    } else {
        image
    };
    let rgb = image::DynamicImage::ImageRgba8(image).into_rgb8();
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, config.quality.clamp(1, 100))
        .encode(rgb.as_raw(), rgb.width(), rgb.height(), ExtendedColorType::Rgb8)
        .ok()?;
    Some(out)
}

/// 録画ファイルの1フレームの位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameEntry {
    pub time_us: i64,
    offset: u64,
    len: u32,
}

/// 録画ファイルの索引。壊れた・途中で切れた末尾は読み飛ばす。
#[derive(Debug)]
pub struct RecordingIndex {
    pub entries: Vec<FrameEntry>,
}

impl RecordingIndex {
    pub fn read(path: &Path) -> std::io::Result<Self> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let mut magic = [0u8; 7];
        file.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(std::io::Error::other("not a hand camera recording"));
        }
        let mut entries = Vec::new();
        let mut position = MAGIC.len() as u64;
        let mut header = [0u8; 12];
        while position + 12 <= size {
            file.read_exact(&mut header)?;
            let time_us = i64::from_le_bytes(header[..8].try_into().expect("8 bytes"));
            let len = u32::from_le_bytes(header[8..].try_into().expect("4 bytes"));
            let offset = position + 12;
            if offset + u64::from(len) > size {
                break;
            }
            entries.push(FrameEntry { time_us, offset, len });
            position = offset + u64::from(len);
            file.seek(SeekFrom::Start(position))?;
        }
        Ok(Self { entries })
    }

    /// `time_us` 以前で最も新しいフレーム。`max_gap_us` より古ければ `None`（途切れた所は手元なし）。
    pub fn entry_at(&self, time_us: i64, max_gap_us: i64) -> Option<FrameEntry> {
        let next = self.entries.partition_point(|entry| entry.time_us <= time_us);
        let entry = *self.entries.get(next.checked_sub(1)?)?;
        (time_us - entry.time_us <= max_gap_us).then_some(entry)
    }

    /// フレームをRGBAへ復号する。
    pub fn decode(&self, path: &Path, entry: FrameEntry) -> Option<(u32, u32, Vec<u8>)> {
        let mut file = File::open(path).ok()?;
        file.seek(SeekFrom::Start(entry.offset)).ok()?;
        let mut bytes = vec![0u8; entry.len as usize];
        file.read_exact(&mut bytes).ok()?;
        let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg).ok()?;
        let rgba = image.into_rgba8();
        Some((rgba.width(), rgba.height(), rgba.into_raw()))
    }
}

/// 起動時の片付け。`dir` の `.bmz-handcam-*` のうち、ロックが取れる（持ち主がいない）ものを消す。
/// 消した数を返す。
pub fn cleanup_stale(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(FILE_PREFIX) {
            continue;
        }
        let path = entry.path();
        let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) else {
            continue;
        };
        if file.try_lock().is_ok() {
            drop(file);
            if std::fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

#[cfg(test)]
mod tests;
