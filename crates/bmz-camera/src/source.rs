//! avdevice（avfoundation / dshow / v4l2）で実際にカメラを開く。

use std::ffi::{CString, c_int, c_void};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ffmpeg::format::Pixel;
use ffmpeg::software::scaling;
use ffmpeg_next as ffmpeg;

use crate::capture::{CameraFrame, CaptureSettings, CaptureTimings, FrameSource, Opener, StopFlag};
use crate::device::{self, ResolveError};

/// 起動・読み取りの待ちを中断するための状態。FFmpeg の割り込みコールバックが読む。
struct Interrupt {
    stop: Arc<StopFlag>,
    base: Instant,
    /// `base` からの経過ミリ秒。これを過ぎたら中断する。
    deadline_ms: AtomicU64,
}

impl Interrupt {
    fn arm(&self, timeout: Duration) {
        let deadline = self.base.elapsed() + timeout;
        self.deadline_ms.store(deadline.as_millis() as u64, Ordering::Relaxed);
    }

    fn should_abort(&self) -> bool {
        self.stop.is_stopped()
            || self.base.elapsed().as_millis() as u64 > self.deadline_ms.load(Ordering::Relaxed)
    }
}

extern "C" fn interrupt_callback(opaque: *mut c_void) -> c_int {
    // SAFETY: `opaque` は `Source` が保持する `Arc<Interrupt>` を指し、入力を閉じるまで有効。
    let interrupt = unsafe { &*(opaque as *const Interrupt) };
    c_int::from(interrupt.should_abort())
}

struct Source {
    // 宣言順に破棄する。入力を閉じてから割り込み状態を解放する。
    input: ffmpeg::format::context::Input,
    decoder: ffmpeg::decoder::Video,
    stream_index: usize,
    scaler: Option<(scaling::Context, Pixel, u32, u32)>,
    interrupt: Arc<Interrupt>,
    stall_timeout: Duration,
}

/// 実デバイスを開く `Opener`。
pub fn ffmpeg_opener() -> Arc<Opener> {
    Arc::new(open)
}

fn open(
    settings: &CaptureSettings,
    timings: &CaptureTimings,
    stop: &Arc<StopFlag>,
) -> Result<Box<dyn FrameSource>, String> {
    bmz_ffmpeg::ensure_init()?;
    // 開くたびに列挙し直し、保存したカメラを探す（接続順や番号の変化に追従する）。
    // 列挙に失敗しても、保存した名前（と固有ID）があればそのカメラを直接開く。
    let (device, name_is_unique) = match device::list_devices() {
        Ok(devices) => {
            let device =
                device::resolve_device(&devices, &settings.device_name, &settings.device_id)
                    .map_err(|error| match error {
                        ResolveError::NotFound => {
                            format!("保存したカメラ「{}」が見つかりません", settings.device_name)
                        }
                        ResolveError::Ambiguous => {
                            format!(
                                "同じ名前のカメラが複数あり、「{}」を区別できません",
                                settings.device_name
                            )
                        }
                    })?
                    .clone();
            let unique = devices.iter().filter(|d| d.name == device.name).count() == 1;
            (device, unique)
        }
        Err(list_error) => {
            let device = device::device_from_saved(&settings.device_name, &settings.device_id)
                .ok_or(list_error.clone())?;
            tracing::warn!("カメラを列挙できないため、保存した名前で直接開きます: {list_error}");
            (device, true)
        }
    };
    let path = CString::new(device.open_path(name_is_unique)).map_err(|e| e.to_string())?;
    let Some(ffmpeg::Format::Input(format)) = device::find_input_format() else {
        return Err("カメラ入力に対応していません".to_string());
    };

    let interrupt = Arc::new(Interrupt {
        stop: stop.clone(),
        base: Instant::now(),
        deadline_ms: AtomicU64::new(0),
    });
    // 開く条件を順に試す。macOS 以外は1回だけ（指定どおりの大きさと FPS）。
    let mut attempts = open_attempts(settings, cfg!(target_os = "macos"));
    // 前回成功した条件を最初に試す。対応しない条件を毎回試すと、avfoundation が
    // 対応モード一覧を大量にログへ出すため。
    let memo_key =
        (path.to_string_lossy().into_owned(), settings.width, settings.height, settings.fps);
    if let Some(known) = remembered_attempt(&memo_key) {
        attempts.retain(|a| *a != known);
        attempts.insert(0, known);
    }
    let mut last_error = String::new();
    let mut opened = None;
    for (index, attempt) in attempts.iter().enumerate() {
        interrupt.arm(timings.stall_timeout);
        match open_input(&path, &format, attempt, &interrupt) {
            Ok(input) => {
                if index > 0 {
                    tracing::info!(?attempt, "指定と異なる条件でカメラを開きました");
                }
                remember_attempt(memo_key.clone(), attempt.clone());
                opened = Some(input);
                break;
            }
            Err(error) => {
                last_error = error;
                if stop.is_stopped() {
                    break;
                }
            }
        }
    }
    let Some(input) = opened else {
        return Err(if attempts.len() > 1 {
            format!(
                "{last_error}（{}x{}・{}fps を含む {} 通りの条件で試しました）",
                settings.width,
                settings.height,
                settings.fps,
                attempts.len()
            )
        } else {
            last_error
        });
    };

    let stream = input
        .streams()
        .best(ffmpeg::media::Type::Video)
        .ok_or_else(|| "カメラに映像がありません".to_string())?;
    let stream_index = stream.index();
    let decoder = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
        .and_then(|context| context.decoder().video())
        .map_err(|error| format!("カメラの映像形式を扱えません: {error}"))?;
    Ok(Box::new(Source {
        input,
        decoder,
        stream_index,
        scaler: None,
        interrupt,
        stall_timeout: timings.stall_timeout,
    }))
}

type AttemptKey = (String, u32, u32, u32);

/// 開けた条件の記憶（プロセス内）。開き直しで失敗する条件を再び試さないために使う。
static OPENED_ATTEMPTS: Mutex<Vec<(AttemptKey, OpenAttempt)>> = Mutex::new(Vec::new());

fn remembered_attempt(key: &AttemptKey) -> Option<OpenAttempt> {
    let list = OPENED_ATTEMPTS.lock().ok()?;
    list.iter().find(|(k, _)| k == key).map(|(_, a)| a.clone())
}

fn remember_attempt(key: AttemptKey, attempt: OpenAttempt) {
    if let Ok(mut list) = OPENED_ATTEMPTS.lock() {
        list.retain(|(k, _)| *k != key);
        list.push((key, attempt));
    }
}

/// カメラを開く1回分の条件。`None` はオプションを渡さない（デバイスの既定に任せる）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenAttempt {
    pub size: Option<(u32, u32)>,
    pub fps: Option<u32>,
    pub pixel_format: Option<&'static str>,
}

/// macOS の avfoundation が受け付ける、デバイス側の形式。`pixel_format` を省くと
/// FFmpeg が既定の yuv420p を要求し、デバイスが対応しないため開けない。
const MACOS_PIXEL_FORMATS: [&str; 2] = ["uyvy422", "nv12"];

/// macOS で、指定が通らなかったときに寄せる大きさ（デバイスの一般的な対応モード）。
const MACOS_FALLBACK_SIZES: [(u32, u32); 7] =
    [(640, 360), (640, 480), (1280, 720), (1920, 1080), (1024, 576), (960, 540), (1280, 960)];

/// 試す順の開く条件を作る。純粋関数。
///
/// macOS 以外は指定どおり1回だけ。macOS は、指定の大きさ・FPS（形式は uyvy422、だめなら nv12）で試し、
/// 次に指定へ近い一般的な大きさ、最後にデバイスの既定の大きさ・FPS で開く。
pub(crate) fn open_attempts(settings: &CaptureSettings, macos: bool) -> Vec<OpenAttempt> {
    let requested = (settings.width, settings.height);
    let fps = Some(settings.fps);
    if !macos {
        return vec![OpenAttempt { size: Some(requested), fps, pixel_format: None }];
    }
    let mut attempts: Vec<OpenAttempt> = MACOS_PIXEL_FORMATS
        .iter()
        .map(|format| OpenAttempt { size: Some(requested), fps, pixel_format: Some(format) })
        .collect();
    let mut nearby: Vec<(u32, u32)> =
        MACOS_FALLBACK_SIZES.iter().copied().filter(|size| *size != requested).collect();
    nearby.sort_by_key(|&(w, h)| size_distance(requested, (w, h)));
    for size in nearby.into_iter().take(3) {
        attempts.push(OpenAttempt {
            size: Some(size),
            fps,
            pixel_format: Some(MACOS_PIXEL_FORMATS[0]),
        });
    }
    attempts.push(OpenAttempt {
        size: None,
        fps: None,
        pixel_format: Some(MACOS_PIXEL_FORMATS[0]),
    });
    attempts.push(OpenAttempt { size: None, fps: None, pixel_format: None });
    attempts
}

/// 大きさの近さ。画素数の比（対数）と、縦横比の差の合計。
fn size_distance(requested: (u32, u32), candidate: (u32, u32)) -> u64 {
    let area = |(w, h): (u32, u32)| (w as f64 * h as f64).max(1.0);
    let aspect = |(w, h): (u32, u32)| w as f64 / (h as f64).max(1.0);
    let area_gap = (area(requested) / area(candidate)).ln().abs();
    let aspect_gap = (aspect(requested) - aspect(candidate)).abs();
    ((area_gap + aspect_gap) * 1_000_000.0) as u64
}

fn open_input(
    path: &CString,
    format: &ffmpeg::format::Input,
    attempt: &OpenAttempt,
    interrupt: &Arc<Interrupt>,
) -> Result<ffmpeg::format::context::Input, String> {
    let mut options = ffmpeg::Dictionary::new();
    if let Some((width, height)) = attempt.size {
        options.set("video_size", &format!("{width}x{height}"));
    }
    if let Some(fps) = attempt.fps {
        options.set("framerate", &fps.to_string());
    }
    if let Some(pixel_format) = attempt.pixel_format {
        options.set("pixel_format", pixel_format);
    }
    // SAFETY: コンテキストは `avformat_open_input` が所有権を引き継ぎ、失敗時は解放される。
    // 割り込み状態は呼び出し側が入力より長く保持する。
    unsafe {
        let mut ps = ffmpeg::ffi::avformat_alloc_context();
        if ps.is_null() {
            return Err("avformat_alloc_context に失敗しました".to_string());
        }
        (*ps).interrupt_callback = ffmpeg::ffi::AVIOInterruptCB {
            callback: Some(interrupt_callback),
            opaque: Arc::as_ptr(interrupt) as *mut c_void,
        };
        let mut raw_options = options.disown();
        let result = ffmpeg::ffi::avformat_open_input(
            &mut ps,
            path.as_ptr(),
            format.as_ptr(),
            &mut raw_options,
        );
        ffmpeg::Dictionary::own(raw_options);
        if result < 0 {
            return Err(format!("カメラを開けません: {}", ffmpeg::Error::from(result)));
        }
        Ok(ffmpeg::format::context::Input::wrap(ps))
    }
}

impl FrameSource for Source {
    fn next_frame(&mut self) -> Result<Option<CameraFrame>, String> {
        self.interrupt.arm(self.stall_timeout);
        let mut packet = ffmpeg::Packet::empty();
        loop {
            let interrupt = &self.interrupt;
            let input = &mut self.input;
            read_retrying_eagain(
                || packet.read(input),
                || interrupt.should_abort(),
                std::thread::sleep,
            )?;
            if packet.stream() != self.stream_index {
                continue;
            }
            self.decoder
                .send_packet(&packet)
                .map_err(|e| format!("デコードに失敗しました: {e}"))?;
            let mut decoded = ffmpeg::frame::Video::empty();
            if self.decoder.receive_frame(&mut decoded).is_ok() {
                return self.convert(&decoded).map(Some);
            }
            return Ok(None);
        }
    }
}

/// EAGAIN のときに読み直すまでの待ち。ビジーループにしない。
const EAGAIN_RETRY_WAIT: Duration = Duration::from_millis(2);

fn is_eagain(error: &ffmpeg::Error) -> bool {
    matches!(error, ffmpeg::Error::Other { errno } if *errno == libc::EAGAIN)
}

/// 1パケット読む。avfoundation はフレーム未到着だと EAGAIN を返すため、
/// 中断・タイムアウト（`should_abort`）になるまで短く待って読み直す。
fn read_retrying_eagain(
    mut read: impl FnMut() -> Result<(), ffmpeg::Error>,
    should_abort: impl Fn() -> bool,
    wait: impl Fn(Duration),
) -> Result<(), String> {
    loop {
        match read() {
            Ok(()) => return Ok(()),
            Err(ffmpeg::Error::Eof) => return Err("カメラの映像が終了しました".to_string()),
            Err(error) if is_eagain(&error) => {
                if should_abort() {
                    return Err("カメラからフレームが届きません（タイムアウト）".to_string());
                }
                wait(EAGAIN_RETRY_WAIT);
            }
            Err(error) => return Err(format!("カメラから読み取れません: {error}")),
        }
    }
}

impl Source {
    fn convert(&mut self, decoded: &ffmpeg::frame::Video) -> Result<CameraFrame, String> {
        let (width, height, format) = (decoded.width(), decoded.height(), decoded.format());
        if width == 0 || height == 0 {
            return Err("カメラが空のフレームを返しました".to_string());
        }
        let rebuild = !matches!(&self.scaler, Some((_, f, w, h)) if *f == format && *w == width && *h == height);
        if rebuild {
            let scaler = scaling::Context::get(
                format,
                width,
                height,
                Pixel::RGBA,
                width,
                height,
                scaling::Flags::FAST_BILINEAR,
            )
            .map_err(|e| format!("色変換を準備できません: {e}"))?;
            self.scaler = Some((scaler, format, width, height));
        }
        let (scaler, ..) = self.scaler.as_mut().expect("scaler was just built");
        let mut rgba = ffmpeg::frame::Video::empty();
        scaler.run(decoded, &mut rgba).map_err(|e| format!("色変換に失敗しました: {e}"))?;
        let row = width as usize * 4;
        let stride = rgba.stride(0);
        let data = rgba.data(0);
        let mut pixels = Vec::with_capacity(row * height as usize);
        for y in 0..height as usize {
            let start = y * stride;
            pixels.extend_from_slice(
                data.get(start..start + row).ok_or("フレームの大きさが不正です")?,
            );
        }
        Ok(CameraFrame { width, height, rgba: pixels, seq: 0, captured_at: Instant::now() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(width: u32, height: u32, fps: u32) -> CaptureSettings {
        CaptureSettings { device_name: "Cam".into(), device_id: String::new(), width, height, fps }
    }

    #[test]
    fn non_macos_opens_once_with_the_requested_mode() {
        assert_eq!(
            open_attempts(&settings(640, 480, 30), false),
            vec![OpenAttempt { size: Some((640, 480)), fps: Some(30), pixel_format: None }]
        );
    }

    #[test]
    fn macos_never_leaves_pixel_format_to_the_yuv420p_default_first() {
        let attempts = open_attempts(&settings(640, 480, 30), true);
        assert_eq!(attempts[0].size, Some((640, 480)));
        assert_eq!(attempts[0].fps, Some(30));
        assert_eq!(attempts[0].pixel_format, Some("uyvy422"));
        assert_eq!(attempts[1].pixel_format, Some("nv12"));
        assert!(attempts.iter().take(attempts.len() - 1).all(|a| a.pixel_format.is_some()));
    }

    #[test]
    fn macos_falls_back_to_near_sizes_then_device_default() {
        let attempts = open_attempts(&settings(320, 240, 30), true);
        let sizes: Vec<_> = attempts.iter().filter_map(|a| a.size).collect();
        assert_eq!(&sizes[..2], &[(320, 240), (320, 240)]);
        // 4:3 に近い 640x480 が、16:9 の 640x360 より先に試される。
        assert_eq!(sizes[2], (640, 480));
        let last = attempts.last().unwrap();
        assert_eq!((last.size, last.fps, last.pixel_format), (None, None, None));
        // 指定の大きさは、フォールバックで重ねて試さない。
        assert_eq!(sizes.iter().filter(|s| **s == (320, 240)).count(), 2);
    }

    #[test]
    fn macos_fallback_prefers_closer_16_9() {
        let attempts = open_attempts(&settings(1280, 720, 60), true);
        let sizes: Vec<_> = attempts.iter().filter_map(|a| a.size).collect();
        assert_eq!(sizes[2], (1024, 576));
    }

    #[test]
    fn eagain_is_retried_until_a_packet_arrives() {
        let mut calls = 0;
        let waits = std::cell::Cell::new(0);
        let result = read_retrying_eagain(
            || {
                calls += 1;
                if calls < 4 { Err(ffmpeg::Error::Other { errno: libc::EAGAIN }) } else { Ok(()) }
            },
            || false,
            |d| {
                assert_eq!(d, EAGAIN_RETRY_WAIT);
                waits.set(waits.get() + 1);
            },
        );
        assert_eq!(result, Ok(()));
        assert_eq!(waits.get(), 3);
    }

    #[test]
    fn eagain_stops_at_timeout_or_interrupt() {
        let result = read_retrying_eagain(
            || Err(ffmpeg::Error::Other { errno: libc::EAGAIN }),
            || true,
            |_| {},
        );
        assert!(result.unwrap_err().contains("タイムアウト"));
    }

    #[test]
    fn other_read_errors_stay_fatal() {
        let result = read_retrying_eagain(|| Err(ffmpeg::Error::Eof), || false, |_| {});
        assert!(result.unwrap_err().contains("終了"));
        let result = read_retrying_eagain(
            || Err(ffmpeg::Error::Other { errno: libc::EIO }),
            || false,
            |_| {},
        );
        assert!(result.unwrap_err().contains("読み取れません"));
    }

    #[test]
    fn remembered_attempt_round_trips() {
        let key = ("dev".to_string(), 1, 2, 3);
        assert_eq!(remembered_attempt(&key), None);
        let attempt =
            OpenAttempt { size: Some((640, 480)), fps: Some(60), pixel_format: Some("uyvy422") };
        remember_attempt(key.clone(), attempt.clone());
        assert_eq!(remembered_attempt(&key), Some(attempt));
    }

    /// カメラが無い環境でも、開けないだけで落ちない。
    #[test]
    fn opening_a_missing_camera_fails_without_panicking() {
        let settings = CaptureSettings {
            device_name: "BMZ test camera that does not exist".into(),
            device_id: String::new(),
            width: 640,
            height: 480,
            fps: 30,
        };
        let stop = Arc::new(StopFlag::default());
        let result = ffmpeg_opener()(&settings, &CaptureTimings::default(), &stop);
        assert!(result.is_err());
    }
}
