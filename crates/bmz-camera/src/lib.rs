//! 手元カメラ（Webカメラ）の取得。
//!
//! 取得は専用スレッドが行い、最新の1フレームだけを保持する。呼び出し側（描画スレッド）は
//! `CameraCapture::latest_fresh` で最新フレームを読み出すだけで、デバイスを開いたり
//! 映像を待ったりしない。gameplay スレッドや音声には関わらない。
//!
//! 取得方式は ffmpeg-next の avdevice（macOS: avfoundation / Windows: dshow /
//! Linux: v4l2）をプロセス内で使う。デバイスの一覧と照合は [`device`]、取得ワーカーは
//! [`capture`]、実デバイスを開く部分は [`source`] にある。

pub mod capture;
pub mod device;
#[cfg(target_os = "macos")]
mod macos;
pub mod recorder;
mod source;

pub use capture::{
    CameraCapture, CameraFrame, CaptureSettings, CaptureStatus, CaptureTimings, DeviceGate,
    FrameSource, Opener, StopFlag,
};
pub use device::{CameraDevice, ResolveError, list_devices, resolve_device};
pub use recorder::{
    FreeSpaceProbe, HandcamRecorder, RecorderConfig, RecordingFile, RecordingIndex,
    SPACE_CHECK_INTERVAL, SpaceGuard, StopReason, cleanup_stale,
};
pub use source::ffmpeg_opener;
