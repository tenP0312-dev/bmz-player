//! avdevice（avfoundation / dshow / v4l2）で実際にカメラを開く。

use std::ffi::{CString, c_int, c_void};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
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

    let mut options = ffmpeg::Dictionary::new();
    options.set("video_size", &format!("{}x{}", settings.width, settings.height));
    options.set("framerate", &settings.fps.to_string());

    let interrupt = Arc::new(Interrupt {
        stop: stop.clone(),
        base: Instant::now(),
        deadline_ms: AtomicU64::new(0),
    });
    interrupt.arm(timings.stall_timeout);

    // SAFETY: コンテキストは `avformat_open_input` が所有権を引き継ぎ、失敗時は解放される。
    // 割り込み状態は `Source` が入力より長く保持する。
    let input = unsafe {
        let mut ps = ffmpeg::ffi::avformat_alloc_context();
        if ps.is_null() {
            return Err("avformat_alloc_context に失敗しました".to_string());
        }
        (*ps).interrupt_callback = ffmpeg::ffi::AVIOInterruptCB {
            callback: Some(interrupt_callback),
            opaque: Arc::as_ptr(&interrupt) as *mut c_void,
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
        ffmpeg::format::context::Input::wrap(ps)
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

impl FrameSource for Source {
    fn next_frame(&mut self) -> Result<Option<CameraFrame>, String> {
        self.interrupt.arm(self.stall_timeout);
        let mut packet = ffmpeg::Packet::empty();
        loop {
            match packet.read(&mut self.input) {
                Ok(()) => {}
                Err(ffmpeg::Error::Eof) => return Err("カメラの映像が終了しました".to_string()),
                Err(error) => return Err(format!("カメラから読み取れません: {error}")),
            }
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
