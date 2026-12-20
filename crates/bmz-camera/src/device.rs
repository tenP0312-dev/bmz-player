//! カメラ一覧の取得と、保存したカメラの照合。

#[cfg(not(target_os = "macos"))]
use std::ffi::CStr;

/// 列挙で得たカメラ1台。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraDevice {
    /// 表示名（OSが返すカメラ名）。
    pub name: String,
    /// 取れれば固有ID（Windows は DirectShow の Alternative name、Linux は `/dev/videoN`、
    /// macOS は AVFoundation の `uniqueID`）。
    pub id: Option<String>,
    /// avdevice に渡せる識別子（macOS は AVFoundation の列挙順の番号、他は id と同じ）。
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
        } else if cfg!(target_os = "macos") {
            macos_open_path(&self.name, &self.raw, name_is_unique)
        } else {
            self.raw.clone()
        }
    }
}

/// avfoundation の入力指定は `映像:音声` で、数字だけなら番号、それ以外は名前として照合される。
/// 名前が一つだけで `:` を含まないときは名前で開き、そうでなければ番号で開く。
pub(crate) fn macos_open_path(name: &str, index: &str, name_is_unique: bool) -> String {
    if name_is_unique && !name.contains(':') && name.parse::<u32>().is_err() {
        name.to_string()
    } else {
        index.to_string()
    }
}

#[cfg(any(target_os = "macos", test))]
/// macOS の AVFoundation の列挙結果1台から `CameraDevice` を作る。
pub(crate) fn make_native_device(index: usize, name: String, unique_id: String) -> CameraDevice {
    let id = if unique_id.is_empty() { None } else { Some(unique_id) };
    CameraDevice { name, id, raw: index.to_string() }
}

/// 列挙に失敗したとき、保存した名前（と固有ID）から直接開くための `CameraDevice`。
/// 一覧にないカメラを開くだけで、別のカメラへ置き換えることはしない。
pub(crate) fn device_from_saved(name: &str, id: &str) -> Option<CameraDevice> {
    if name.is_empty() {
        return None;
    }
    let raw = if cfg!(any(target_os = "macos", target_os = "windows")) {
        // macOS は名前で開く。Windows は固有IDがあればそれ、なければ名前。
        if cfg!(target_os = "windows") && !id.is_empty() { id } else { name }
    } else if id.is_empty() {
        return None;
    } else {
        id
    };
    Some(CameraDevice {
        name: name.to_string(),
        id: if id.is_empty() { None } else { Some(id.to_string()) },
        raw: raw.to_string(),
    })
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
    // FFmpeg の avfoundation は列挙 API を持たない（-38）ため、macOS は AVFoundation で列挙する。
    #[cfg(target_os = "macos")]
    return crate::macos::list_native();
    #[cfg(not(target_os = "macos"))]
    list_devices_ffmpeg()
}

#[cfg(not(target_os = "macos"))]
fn list_devices_ffmpeg() -> Result<Vec<CameraDevice>, String> {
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

#[cfg(not(target_os = "macos"))]
unsafe fn is_video(info: &ffmpeg_next::ffi::AVDeviceInfo) -> bool {
    if info.media_types.is_null() || info.nb_media_types <= 0 {
        return true;
    }
    // SAFETY: `media_types` は `nb_media_types` 個の要素を持つ。
    let types =
        unsafe { std::slice::from_raw_parts(info.media_types, info.nb_media_types as usize) };
    types.contains(&ffmpeg_next::ffi::AVMediaType::AVMEDIA_TYPE_VIDEO)
}

#[cfg(not(target_os = "macos"))]
/// avdevice の列挙結果（macOS 以外）から `CameraDevice` を作る。
pub(crate) fn make_device(raw: String, description: String) -> Option<CameraDevice> {
    let name = if description.is_empty() { raw.clone() } else { description };
    Some(CameraDevice { id: Some(raw.clone()), name, raw })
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

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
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
    fn macos_open_path_prefers_unique_plain_name() {
        assert_eq!(macos_open_path("FaceTime HD Camera", "1", true), "FaceTime HD Camera");
        assert_eq!(macos_open_path("FaceTime HD Camera", "1", false), "1");
        assert_eq!(macos_open_path("Cam: A", "2", true), "2");
        assert_eq!(macos_open_path("0", "2", true), "2");
    }

    #[test]
    fn native_device_keeps_index_and_unique_id() {
        let d = make_native_device(1, "Cam".into(), "uid-1".into());
        assert_eq!((d.name.as_str(), d.id.as_deref(), d.raw.as_str()), ("Cam", Some("uid-1"), "1"));
        assert_eq!(make_native_device(0, "Cam".into(), String::new()).id, None);
    }

    #[test]
    fn saved_device_can_be_opened_without_listing() {
        assert!(device_from_saved("", "x").is_none());
        let d = device_from_saved("Cam", "").map(|d| (d.name, d.id));
        if cfg!(any(target_os = "macos", target_os = "windows")) {
            assert_eq!(d, Some(("Cam".to_string(), None)));
        } else {
            assert_eq!(d, None);
        }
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
