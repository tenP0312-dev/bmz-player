//! カメラ一覧の取得と、保存したカメラの照合。

use std::ffi::CStr;

/// 列挙で得たカメラ1台。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraDevice {
    /// 表示名（OSが返すカメラ名）。
    pub name: String,
    /// 取れれば固有ID（Windows は DirectShow の Alternative name、Linux は `/dev/videoN`）。
    /// macOS の FFmpeg は固有IDを出さないため `None`。
    pub id: Option<String>,
    /// avdevice が返したデバイス識別子そのもの（macOS は番号、他は id と同じ）。
    pub(crate) raw: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveError {
    /// 保存したカメラが一覧にない。別のカメラにはつながない。
    NotFound,
    /// 同じ名前のカメラが複数あり、固有IDでも区別できない。
    Ambiguous,
}

/// 保存したカメラを一覧から探す。固有ID、次に名前で照合する。
///
/// 名前が一つだけのカメラは、USBポートを変えてIDが変わっても名前で見つける。
/// 同名のカメラが複数あるときは固有IDで開き、そのカメラが見つからなければ
/// 同名の別のカメラは使わない。
pub fn resolve_device<'a>(
    devices: &'a [CameraDevice],
    saved_name: &str,
    saved_id: &str,
) -> Result<&'a CameraDevice, ResolveError> {
    if !saved_id.is_empty()
        && let Some(device) = devices.iter().find(|d| d.id.as_deref() == Some(saved_id))
    {
        return Ok(device);
    }
    if saved_name.is_empty() {
        return Err(ResolveError::NotFound);
    }
    let mut same_name = devices.iter().filter(|d| d.name == saved_name);
    match (same_name.next(), same_name.next()) {
        (None, _) => Err(ResolveError::NotFound),
        (Some(device), None) => Ok(device),
        (Some(_), Some(_)) if saved_id.is_empty() => Err(ResolveError::Ambiguous),
        (Some(_), Some(_)) => Err(ResolveError::NotFound),
    }
}

impl CameraDevice {
    /// avdevice に渡す入力名。DirectShow は同名のカメラが複数あるときだけ固有IDで開く。
    pub(crate) fn open_path(&self, name_is_unique: bool) -> String {
        if cfg!(target_os = "windows") {
            let target = if name_is_unique { &self.name } else { &self.raw };
            format!("video={target}")
        } else {
            self.raw.clone()
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) const INDEV_NAME: &str = "avfoundation";
#[cfg(target_os = "windows")]
pub(crate) const INDEV_NAME: &str = "dshow";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) const INDEV_NAME: &str = "v4l2";

pub(crate) fn find_input_format() -> Option<ffmpeg_next::Format> {
    ffmpeg_next::device::input::video()
        .find(|format| format.name().split(',').any(|n| n == INDEV_NAME))
}

/// OSに接続されたカメラを列挙する。デバイスにアクセスするため、描画スレッドでは呼ばない。
pub fn list_devices() -> Result<Vec<CameraDevice>, String> {
    bmz_ffmpeg::ensure_init()?;
    let Some(ffmpeg_next::Format::Input(input)) = find_input_format() else {
        return Err(format!("このFFmpegは {INDEV_NAME} に対応していません"));
    };
    let mut list: *mut ffmpeg_next::ffi::AVDeviceInfoList = std::ptr::null_mut();
    // SAFETY: `input` は有効な AVInputFormat。結果は読み取った後に必ず解放する。
    let count = unsafe {
        ffmpeg_next::ffi::avdevice_list_input_sources(
            input.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut list,
        )
    };
    if count < 0 || list.is_null() {
        return fallback_devices().ok_or_else(|| {
            format!("カメラ一覧を取得できません（{}）", ffmpeg_next::Error::from(count))
        });
    }
    let mut devices = Vec::new();
    // SAFETY: `list` は上で成功した呼び出しの結果で、`nb_devices` 個の有効な要素を持つ。
    unsafe {
        let info_list = &*list;
        for index in 0..info_list.nb_devices.max(0) as usize {
            let info = &**info_list.devices.add(index);
            if info.device_name.is_null() || !is_video(info) {
                continue;
            }
            let raw = CStr::from_ptr(info.device_name).to_string_lossy().into_owned();
            let description = if info.device_description.is_null() {
                String::new()
            } else {
                CStr::from_ptr(info.device_description).to_string_lossy().into_owned()
            };
            if let Some(device) = make_device(raw, description) {
                devices.push(device);
            }
        }
        ffmpeg_next::ffi::avdevice_free_list_devices(&mut list);
    }
    Ok(devices)
}

unsafe fn is_video(info: &ffmpeg_next::ffi::AVDeviceInfo) -> bool {
    if info.media_types.is_null() || info.nb_media_types <= 0 {
        return true;
    }
    // SAFETY: `media_types` は `nb_media_types` 個の要素を持つ。
    let types =
        unsafe { std::slice::from_raw_parts(info.media_types, info.nb_media_types as usize) };
    types.contains(&ffmpeg_next::ffi::AVMediaType::AVMEDIA_TYPE_VIDEO)
}

/// OSごとの識別子の意味に合わせて `CameraDevice` を作る。画面キャプチャ等は除く。
pub(crate) fn make_device(raw: String, description: String) -> Option<CameraDevice> {
    let name = if description.is_empty() { raw.clone() } else { description };
    if cfg!(target_os = "macos") && name.starts_with("Capture screen") {
        return None;
    }
    let id = if cfg!(target_os = "macos") { None } else { Some(raw.clone()) };
    Some(CameraDevice { name, id, raw })
}

#[cfg(target_os = "linux")]
fn fallback_devices() -> Option<Vec<CameraDevice>> {
    let mut paths: Vec<String> = std::fs::read_dir("/dev")
        .ok()?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("video"))
        .map(|name| format!("/dev/{name}"))
        .collect();
    paths.sort();
    Some(paths.into_iter().filter_map(|path| make_device(path.clone(), path)).collect())
}

#[cfg(not(target_os = "linux"))]
fn fallback_devices() -> Option<Vec<CameraDevice>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str, id: Option<&str>) -> CameraDevice {
        CameraDevice { name: name.into(), id: id.map(Into::into), raw: id.unwrap_or("0").into() }
    }

    #[test]
    fn id_match_wins_over_name() {
        let devices = [device("Cam", Some("a")), device("Cam", Some("b"))];
        assert_eq!(resolve_device(&devices, "Cam", "b").unwrap().id.as_deref(), Some("b"));
    }

    #[test]
    fn unique_name_survives_changed_id_and_order() {
        let devices = [device("Other", Some("x")), device("Cam", Some("new"))];
        assert_eq!(resolve_device(&devices, "Cam", "old").unwrap().name, "Cam");
        let no_id = [device("Other", None), device("Cam", None)];
        assert_eq!(resolve_device(&no_id, "Cam", "").unwrap().name, "Cam");
    }

    #[test]
    fn missing_camera_is_never_replaced_by_another() {
        let devices = [device("Other", Some("x"))];
        assert_eq!(resolve_device(&devices, "Cam", "old"), Err(ResolveError::NotFound));
        assert_eq!(resolve_device(&[], "Cam", ""), Err(ResolveError::NotFound));
        assert_eq!(resolve_device(&devices, "", ""), Err(ResolveError::NotFound));
    }

    #[test]
    fn same_name_cameras_need_the_saved_id() {
        let devices = [device("Cam", Some("a")), device("Cam", Some("b"))];
        assert_eq!(resolve_device(&devices, "Cam", ""), Err(ResolveError::Ambiguous));
        assert_eq!(resolve_device(&devices, "Cam", "gone"), Err(ResolveError::NotFound));
    }

    #[test]
    fn open_path_uses_platform_identifier() {
        let device = CameraDevice { name: "Cam".into(), id: Some("alt".into()), raw: "alt".into() };
        if cfg!(target_os = "windows") {
            assert_eq!(device.open_path(true), "video=Cam");
            assert_eq!(device.open_path(false), "video=alt");
        } else {
            assert_eq!(device.open_path(true), "alt");
        }
    }
}
