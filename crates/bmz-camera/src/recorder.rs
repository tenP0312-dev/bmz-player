//! プレイ中の手元映像の一時録画。
//!
//! 取得スレッドとは別の専用スレッドが、フレームを1枚ずつJPEGにして一時ファイルへ追記する。
//! 圧縮は数本のスレッドで並行に行い、書き込みは1本のスレッドが受け付けた順に行う。
//! 各フレームには呼び出し側が決めた時刻（譜面の開始基準のμs）を付ける。呼び出し側（window
//! スレッド）は [`HandcamRecorder::push`] で渡すだけで、エンコードもディスク書き込みも待たない。
//! エンコードが追いつかず待ち行列が埋まったときは、新しいフレームを落とす（プレイを止めない）。
//!
//! ファイル形式（リトルエンディアン）: 先頭に `BMZHC1\n`、続けて繰り返し
//! `time_us: i64`、`len: u32`、`len` バイトのJPEG。途中で切れた末尾は読み飛ばす。
//!
//! 空き容量の守り（[`SpaceGuard`]）を付けると、書き込みスレッドが間を空けて空きを調べ、残しておく量を
//! 下回ったら書くのをやめる（録れた分は残す）。書き込みに失敗したときはファイルを0バイトにして、
//! 空きをふさいだままにしない。
//!
//! 一時ファイルは作成時に排他ロックを取り、[`RecordingFile`] が持ち続ける。プロセスが落ちると
//! OSがロックを外すので、次の起動の [`cleanup_stale`] は「ロックが取れるファイル」だけを
//! 持ち主のいない残りものとして消す（動いている別のBMZ Playerのファイルは消さない）。

use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ImageBuffer, Rgba};

use crate::capture::CameraFrame;

/// 一時ファイル名の接頭辞。起動時の片付けはこの名前だけを見る。
pub const FILE_PREFIX: &str = ".bmz-handcam-";
const MAGIC: &[u8; 7] = b"BMZHC1\n";
/// 圧縮スレッドの数の上限。
const MAX_ENCODERS: usize = 4;
/// 圧縮スレッドが全部ふさがっているときに、待たせておくフレーム数。
/// 超えたら新しいフレームを落とす。メモリに持つ映像は最大で「圧縮スレッド数 + 3」枚
/// （1920x1080 のRGBAは1枚約8MB）。
const SPARE_FRAMES: usize = 2;

/// プレイの邪魔をしないよう、CPU を2つ残した数にする（1〜[`MAX_ENCODERS`]）。
fn encoder_threads(cpus: usize) -> usize {
    cpus.saturating_sub(2).clamp(1, MAX_ENCODERS)
}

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
        Self { max_width: 1920, quality: 90 }
    }
}

/// 録画中に空きを調べる間隔。
pub const SPACE_CHECK_INTERVAL: Duration = Duration::from_millis(500);

/// 一時ファイルを置く場所の空き（バイト）を返す。分からなければ `None`（録画を続ける）。
pub type FreeSpaceProbe = Arc<dyn Fn(&Path) -> Option<u64> + Send + Sync>;

/// 録画がディスクを使い切らないための守り。
#[derive(Clone)]
pub struct SpaceGuard {
    /// これだけの空きは残す。下回ったら始めない・そこで止める。
    pub reserve_bytes: u64,
    pub probe: FreeSpaceProbe,
    /// 空きを調べる間隔。
    pub interval: Duration,
}

impl std::fmt::Debug for SpaceGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpaceGuard")
            .field("reserve_bytes", &self.reserve_bytes)
            .field("interval", &self.interval)
            .finish_non_exhaustive()
    }
}

/// 録画を途中でやめた理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// 空きが残しておく量を下回った。書けた分は残る。
    LowSpace,
    /// 書き込みに失敗した。ファイルは空にした。
    WriteFailed,
}

const STOPPED_LOW_SPACE: u8 = 1;
const STOPPED_WRITE_FAILED: u8 = 2;

#[derive(Debug, Default)]
struct Counters {
    written: AtomicU64,
    dropped: AtomicU64,
    failed: AtomicU64,
    /// 書くのをやめた理由（0 ならまだ書く）。やめたあとは圧縮もしない。
    stopped: AtomicU8,
    /// 録画を捨てる。待ち行列の残りは圧縮しない。
    discard: AtomicBool,
}

impl Counters {
    fn stop_reason(&self) -> Option<StopReason> {
        match self.stopped.load(Ordering::Relaxed) {
            STOPPED_LOW_SPACE => Some(StopReason::LowSpace),
            STOPPED_WRITE_FAILED => Some(StopReason::WriteFailed),
            _ => None,
        }
    }
}

/// 圧縮スレッドへ渡す仕事。結果は `result` で書き込みスレッドへ返す。
struct Job {
    frame: Arc<CameraFrame>,
    result: SyncSender<Option<Vec<u8>>>,
}

/// 書き込みスレッドが受け付けた順に並べて持つ、書く予定のフレーム。
struct Pending {
    time_us: i64,
    jpeg: Receiver<Option<Vec<u8>>>,
}

/// 録画中のレコーダー。[`finish`](Self::finish) で止めてファイルを受け取る。
/// 受け取らずに捨てると、スレッドを止めてファイルも消す。
pub struct HandcamRecorder {
    /// 圧縮する仕事。積む数は `order` の上限で決まる。
    jobs: Option<Sender<Job>>,
    /// 書く順番。上限があり、埋まっていればフレームを落とす。
    order: Option<SyncSender<Pending>>,
    encoders: Vec<JoinHandle<()>>,
    writer: Option<JoinHandle<File>>,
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
        let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        Self::start_with(dir, config, encoder_threads(cpus), None)
    }

    /// [`start`](Self::start) に空き容量の守りを付ける。空きは書き込みスレッドが調べるので、
    /// 呼び出し側は待たない。足りないときは1コマも書かない（[`finish`](Self::finish) が `None`）。
    pub fn start_guarded(
        dir: &Path,
        config: RecorderConfig,
        guard: SpaceGuard,
    ) -> std::io::Result<Self> {
        let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        Self::start_with(dir, config, encoder_threads(cpus), Some(guard))
    }

    fn start_with(
        dir: &Path,
        config: RecorderConfig,
        threads: usize,
        guard: Option<SpaceGuard>,
    ) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let path = dir.join(format!("{FILE_PREFIX}{}-{unique:x}.bin", std::process::id()));
        let mut file = OpenOptions::new().read(true).write(true).create_new(true).open(&path)?;
        let result = (|| {
            file.try_lock().map_err(|error| std::io::Error::other(error.to_string()))?;
            file.write_all(MAGIC)?;
            // 途中で失敗したら送り口が捨てられ、起こした分のスレッドは自分で終わる。
            let (order, pending) = sync_channel::<Pending>(threads + SPARE_FRAMES);
            let (jobs, queue) = channel::<Job>();
            let queue = Arc::new(Mutex::new(queue));
            let counters = Arc::new(Counters::default());
            let writer = {
                let counters = counters.clone();
                let file = file.try_clone()?;
                let guard = guard.map(|guard| (guard, dir.to_path_buf()));
                std::thread::Builder::new()
                    .name("bmz-camera-rec".into())
                    .spawn(move || write_loop(file, pending, &counters, guard))?
            };
            let encoders = (0..threads)
                .map(|index| {
                    let queue = queue.clone();
                    let counters = counters.clone();
                    std::thread::Builder::new()
                        .name(format!("bmz-camera-enc{index}"))
                        .spawn(move || encode_loop(&queue, config, &counters))
                })
                .collect::<std::io::Result<Vec<_>>>()?;
            Ok((jobs, order, encoders, writer, counters))
        })();
        match result {
            Ok((jobs, order, encoders, writer, counters)) => Ok(Self {
                jobs: Some(jobs),
                order: Some(order),
                encoders,
                writer: Some(writer),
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
        if self.counters.stop_reason().is_some() {
            return false;
        }
        let (Some(order), Some(jobs)) = (&self.order, &self.jobs) else {
            return false;
        };
        let (result, jpeg) = sync_channel(1);
        match order.try_send(Pending { time_us, jpeg }) {
            // 圧縮スレッドが残っていなければ `result` が捨てられ、書き込み側が失敗に数える。
            Ok(()) => jobs.send(Job { frame: frame.clone(), result }).is_ok(),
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
    pub fn finish(self) -> Option<RecordingFile> {
        self.finish_with_stop().0
    }

    /// [`finish`](Self::finish) に、途中でやめた理由を添える。書き込みに失敗したとき、空きが足りず
    /// 1コマも書けなかったときは、ファイルは返さず消す。
    pub fn finish_with_stop(mut self) -> (Option<RecordingFile>, Option<StopReason>) {
        let lock = self.stop();
        let stopped = self.counters.stop_reason();
        let frames = self.counters.written.load(Ordering::Relaxed);
        let unusable = match stopped {
            Some(StopReason::WriteFailed) => true,
            Some(StopReason::LowSpace) => frames == 0,
            None => false,
        };
        let Some(lock) = lock.filter(|_| !unusable) else {
            return (None, stopped);
        };
        let path = std::mem::take(&mut self.path);
        let dropped = self.dropped();
        if dropped > 0 {
            tracing::warn!(frames, dropped, "手元の一時録画でコマが落ちました");
        }
        (Some(RecordingFile { path, _lock: lock, frames, dropped }), stopped)
    }

    /// 途中で書くのをやめていれば、その理由。待たない。
    pub fn stop_reason(&self) -> Option<StopReason> {
        self.counters.stop_reason()
    }

    /// 送り口を閉じ、全部のスレッドが終わるのを待つ。
    fn stop(&mut self) -> Option<File> {
        drop(self.jobs.take());
        drop(self.order.take());
        for encoder in self.encoders.drain(..) {
            let _ = encoder.join();
        }
        self.writer.take()?.join().ok()
    }
}

impl Drop for HandcamRecorder {
    fn drop(&mut self) {
        self.counters.discard.store(true, Ordering::Relaxed);
        drop(self.stop());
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

fn encode_loop(queue: &Mutex<Receiver<Job>>, config: RecorderConfig, counters: &Counters) {
    loop {
        // 受け取る間だけロックし、圧縮は並行に行う。
        let job = queue.lock().unwrap_or_else(PoisonError::into_inner).recv();
        let Ok(job) = job else {
            return;
        };
        let skip = counters.stop_reason().is_some() || counters.discard.load(Ordering::Relaxed);
        let jpeg = if skip { None } else { encode_jpeg(&job.frame, config) };
        let _ = job.result.send(jpeg);
    }
}

/// 録画の書き込み先。
trait RecordSink: Write {
    /// 中身を捨てて、ふさいでいた空きを返す。
    fn release(&mut self) -> std::io::Result<()>;
}

impl RecordSink for File {
    fn release(&mut self) -> std::io::Result<()> {
        self.set_len(0)
    }
}

/// 受け付けた順に圧縮の終わりを待って書く。ファイルの中は時刻順のまま。
fn write_loop<S: RecordSink>(
    sink: S,
    pending: Receiver<Pending>,
    counters: &Counters,
    guard: Option<(SpaceGuard, PathBuf)>,
) -> S {
    // 書き込みに失敗したら `Err` に空にした書き込み先を持つ。
    let mut state = Ok(BufWriter::new(sink));
    let mut checked_at: Option<Instant> = None;
    for frame in pending {
        let jpeg = frame.jpeg.recv().ok().flatten();
        if counters.stop_reason().is_some() {
            continue;
        }
        let Some(jpeg) = jpeg else {
            counters.failed.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        if let Some((guard, dir)) = &guard
            && checked_at.is_none_or(|at| at.elapsed() >= guard.interval)
        {
            checked_at = Some(Instant::now());
            if let Some(free) = (guard.probe)(dir).filter(|free| *free < guard.reserve_bytes) {
                tracing::warn!(
                    free,
                    reserve = guard.reserve_bytes,
                    "空き容量が少ないので、手元の一時録画をやめます"
                );
                counters.stopped.store(STOPPED_LOW_SPACE, Ordering::Relaxed);
                continue;
            }
        }
        state = match state {
            Ok(mut writer) => {
                let written = writer
                    .write_all(&frame.time_us.to_le_bytes())
                    .and_then(|()| writer.write_all(&(jpeg.len() as u32).to_le_bytes()))
                    .and_then(|()| writer.write_all(&jpeg));
                match written {
                    Ok(()) => {
                        counters.written.fetch_add(1, Ordering::Relaxed);
                        Ok(writer)
                    }
                    Err(error) => {
                        counters.failed.fetch_add(1, Ordering::Relaxed);
                        Err(release_after_failure(writer, &error, counters))
                    }
                }
            }
            released => released,
        };
    }
    match state {
        Ok(mut writer) => match writer.flush() {
            Ok(()) => writer.into_parts().0,
            Err(error) => release_after_failure(writer, &error, counters),
        },
        Err(sink) => sink,
    }
}

/// 書けなくなった録画を空にする。書きかけのバッファは書き出さない。
fn release_after_failure<S: RecordSink>(
    writer: BufWriter<S>,
    error: &std::io::Error,
    counters: &Counters,
) -> S {
    tracing::warn!(%error, "手元の一時録画へ書けません。録画を捨てます");
    counters.stopped.store(STOPPED_WRITE_FAILED, Ordering::Relaxed);
    let (mut sink, _unwritten) = writer.into_parts();
    if let Err(error) = sink.release() {
        tracing::warn!(%error, "手元の一時録画を空にできません");
    }
    sink
}

fn encode_jpeg(frame: &CameraFrame, config: RecorderConfig) -> Option<Vec<u8>> {
    // 映像をコピーせずに読む（1920x1080 は1枚約8MB）。
    let image =
        ImageBuffer::<Rgba<u8>, &[u8]>::from_raw(frame.width, frame.height, frame.rgba.as_slice())?;
    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, config.quality.clamp(1, 100));
    if frame.width > config.max_width.max(2) {
        let width = config.max_width.max(2);
        let height = (u64::from(frame.height) * u64::from(width) / u64::from(frame.width)).max(2);
        let resized = image::imageops::resize(&image, width, height as u32, FilterType::Triangle);
        encoder.encode_image(&Opaque(&resized)).ok()?;
    } else {
        encoder.encode_image(&Opaque(&image)).ok()?;
    }
    Some(out)
}

/// RGBA の映像を、不透明度を捨てた RGB として見せる。
struct Opaque<'a, C: std::ops::Deref<Target = [u8]>>(&'a ImageBuffer<Rgba<u8>, C>);

impl<C: std::ops::Deref<Target = [u8]>> image::GenericImageView for Opaque<'_, C> {
    type Pixel = image::Rgb<u8>;

    fn dimensions(&self) -> (u32, u32) {
        self.0.dimensions()
    }

    fn get_pixel(&self, x: u32, y: u32) -> Self::Pixel {
        let [r, g, b, _] = self.0.get_pixel(x, y).0;
        image::Rgb([r, g, b])
    }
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
