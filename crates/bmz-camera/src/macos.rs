//! macOS のカメラ列挙。FFmpeg の avfoundation 入力は列挙 API を持たないため、AVFoundation で行う。
//! キャプチャ自体は FFmpeg の avfoundation で、ここで得た名前または番号を指定して開く。

use objc2_av_foundation::{AVCaptureDevice, AVMediaTypeVideo};

use crate::device::{CameraDevice, make_native_device};

/// 接続中の映像入力デバイスを、FFmpeg の avfoundation と同じ API（`devicesWithMediaType:`）の順で返す。
/// 番号は、この順序が FFmpeg の列挙順と一致することを前提にしている（名前が一つだけなら名前で開く）。
pub(crate) fn list_native() -> Result<Vec<CameraDevice>, String> {
    // SAFETY: AVFoundation の読み取り専用の問い合わせ。引数は有効な定数で、結果は Retained で保持される。
    #[allow(unused_unsafe, deprecated)]
    unsafe {
        let media_type = AVMediaTypeVideo.ok_or("AVFoundation の映像種別を取得できません")?;
        let devices = AVCaptureDevice::devicesWithMediaType(media_type);
        Ok(devices
            .iter()
            .enumerate()
            .map(|(index, device)| {
                make_native_device(
                    index,
                    device.localizedName().to_string(),
                    device.uniqueID().to_string(),
                )
            })
            .collect())
    }
}
