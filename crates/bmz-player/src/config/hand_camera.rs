//! 手元カメラ（Webカメラ）の本体設定。このPCだけの設定として app config に保存する。
//!
//! 既定は OFF。OFF の間と、ON でもデバイス未選択の間は、カメラの列挙も取得もしない。
//! 範囲外の値は [`HandCameraConfig::normalized`] で丸める。

use serde::{Deserialize, Serialize};

pub const WIDTH_RANGE: (u32, u32) = (160, 1920);
pub const HEIGHT_RANGE: (u32, u32) = (120, 1080);
pub const FPS_RANGE: (u32, u32) = (1, 60);
pub const ZOOM_RANGE: (u32, u32) = (100, 400);
pub const CROP_RANGE: (u32, u32) = (0, 100);
/// 縦横比「自由」の横・縦の倍率（%）。
pub const STRETCH_RANGE: (u32, u32) = (50, 200);
pub const OFFSET_RANGE: (i32, i32) = (-100, 100);
/// 重ね表示の幅（画面に対する%）。
pub const OVERLAY_WIDTH_RANGE: (u32, u32) = (5, 100);

/// 一時録画の幅の上限（これより広い映像は縮めて録る）。最大はカメラの幅の最大と同じで、縮めずに録る。
pub const RECORD_WIDTH_RANGE: (u32, u32) = (160, WIDTH_RANGE.1);
/// 一時録画のJPEG品質（%）。
pub const RECORD_QUALITY_RANGE: (u32, u32) = (30, 95);

/// 一時録画の既定値（幅の上限、JPEG品質）。
const RECORD_DEFAULTS: (u32, u32) = (RECORD_WIDTH_RANGE.1, 90);
/// 前の既定値（[`RECORD_DEFAULTS_REVISION`] が 0 の設定ファイルに書かれている）。
const OLD_RECORD_DEFAULTS: (u32, u32) = (640, 70);
/// 一時録画の既定値の版。上げるときは [`HandCameraConfig::migrate_record_defaults`] も直す。
const RECORD_DEFAULTS_REVISION: u32 = 1;

/// 設定画面に出す、よく使う大きさと FPS。
pub const COMMON_SIZES: [(u32, u32); 5] =
    [(320, 240), (640, 480), (800, 600), (1280, 720), (1920, 1080)];
pub const COMMON_FPS: [u32; 4] = [15, 24, 30, 60];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandCameraDisplayMode {
    /// プレイ画面の上に、位置・大きさ・不透明度を決めて重ねる。
    #[default]
    Overlay,
    /// BGA の代わりに BGA 枠へ映す。カメラが映るまでは通常の BGA。練習モードでは映さない。
    BgaFrame,
}

/// 映像そのものを縦・横に伸縮して変える縦横比。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandCameraAspectMode {
    /// 元の縦横比のまま。
    #[default]
    Original,
    /// 4:3 に伸縮する。
    Ratio4x3,
    /// 16:9 に伸縮する。
    Ratio16x9,
    /// 横・縦の倍率（`stretch_x_percent` / `stretch_y_percent`）で伸縮する。
    Free,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HandCameraConfig {
    pub enabled: bool,
    /// 選んだカメラの名前。開くたびに探し直し、見つからなければ別のカメラにはつながない。
    pub device_name: String,
    /// 取れれば固有ID（Windows は DirectShow の Alternative name、Linux は `/dev/videoN`）。
    pub device_id: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub display: HandCameraDisplayMode,
    /// 映像そのものの縦横比。
    pub aspect: HandCameraAspectMode,
    /// 縦横比が「自由」のときの横・縦の倍率（%）。
    pub stretch_x_percent: u32,
    pub stretch_y_percent: u32,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    /// 拡大率（%）。
    pub zoom_percent: u32,
    /// 切り抜き位置 X / Y（%、50 が中央）。
    pub crop_x_percent: u32,
    pub crop_y_percent: u32,
    /// 表示位置 X / Y（枠に対する%）。
    pub offset_x_percent: i32,
    pub offset_y_percent: i32,
    /// 重ね表示の左上の位置と幅（画面に対する%）。
    pub overlay_x_percent: u32,
    pub overlay_y_percent: u32,
    pub overlay_width_percent: u32,
    /// 重ね表示の不透明度（%）。
    pub overlay_opacity_percent: u32,
    /// プレイ中の手元を一時ファイルへ録る（リザルトで「動画を保存」を選んだときだけ動画に重ねる）。
    /// カメラが有効なときだけ効く。
    pub record_enabled: bool,
    /// 一時録画の幅の上限（px）。
    pub record_max_width: u32,
    /// 一時録画のJPEG品質（%）。
    pub record_quality_percent: u32,
    /// 一時録画の既定値の版。項目が無い設定ファイルは 0（前の既定値で保存された可能性がある）。
    #[serde(default)]
    pub record_defaults_revision: u32,
}

impl Default for HandCameraConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            device_name: String::new(),
            device_id: String::new(),
            width: 640,
            height: 480,
            fps: 30,
            display: HandCameraDisplayMode::Overlay,
            aspect: HandCameraAspectMode::Original,
            stretch_x_percent: 100,
            stretch_y_percent: 100,
            flip_horizontal: false,
            flip_vertical: false,
            zoom_percent: 100,
            crop_x_percent: 50,
            crop_y_percent: 50,
            offset_x_percent: 0,
            offset_y_percent: 0,
            overlay_x_percent: 76,
            overlay_y_percent: 3,
            overlay_width_percent: 22,
            overlay_opacity_percent: 100,
            record_enabled: true,
            record_max_width: RECORD_DEFAULTS.0,
            record_quality_percent: RECORD_DEFAULTS.1,
            record_defaults_revision: RECORD_DEFAULTS_REVISION,
        }
    }
}

impl HandCameraConfig {
    /// 前の既定値のまま保存された一時録画の設定を、今の既定値へ置き換える（読み込み時に1回）。
    ///
    /// 設定ファイルには全項目が書かれるため、前の既定値と同じ値を自分で選んだ場合は区別できず、
    /// それも置き換える。版を書き込むので、置き換えた後に選び直した値は変えない。
    pub fn migrate_record_defaults(&mut self) {
        if self.record_defaults_revision >= RECORD_DEFAULTS_REVISION {
            return;
        }
        if self.record_max_width == OLD_RECORD_DEFAULTS.0 {
            self.record_max_width = RECORD_DEFAULTS.0;
        }
        if self.record_quality_percent == OLD_RECORD_DEFAULTS.1 {
            self.record_quality_percent = RECORD_DEFAULTS.1;
        }
        self.record_defaults_revision = RECORD_DEFAULTS_REVISION;
    }

    /// すべての値を範囲内へ丸めた設定。
    pub fn normalized(&self) -> Self {
        let clamp = |value: u32, (low, high): (u32, u32)| value.clamp(low, high);
        Self {
            width: clamp(self.width, WIDTH_RANGE),
            height: clamp(self.height, HEIGHT_RANGE),
            fps: clamp(self.fps, FPS_RANGE),
            stretch_x_percent: clamp(self.stretch_x_percent, STRETCH_RANGE),
            stretch_y_percent: clamp(self.stretch_y_percent, STRETCH_RANGE),
            zoom_percent: clamp(self.zoom_percent, ZOOM_RANGE),
            crop_x_percent: clamp(self.crop_x_percent, CROP_RANGE),
            crop_y_percent: clamp(self.crop_y_percent, CROP_RANGE),
            offset_x_percent: self.offset_x_percent.clamp(OFFSET_RANGE.0, OFFSET_RANGE.1),
            offset_y_percent: self.offset_y_percent.clamp(OFFSET_RANGE.0, OFFSET_RANGE.1),
            overlay_x_percent: self.overlay_x_percent.min(100),
            overlay_y_percent: self.overlay_y_percent.min(100),
            overlay_width_percent: clamp(self.overlay_width_percent, OVERLAY_WIDTH_RANGE),
            overlay_opacity_percent: self.overlay_opacity_percent.min(100),
            record_max_width: clamp(self.record_max_width, RECORD_WIDTH_RANGE),
            record_quality_percent: clamp(self.record_quality_percent, RECORD_QUALITY_RANGE),
            ..self.clone()
        }
    }

    /// カメラを開く条件を満たすか。OFF またはデバイス未選択なら開かない。
    pub fn wants_capture(&self) -> bool {
        self.enabled && !self.device_name.trim().is_empty()
    }

    /// プレイ中の一時録画をする設定か。カメラが有効で、録画がONのときだけ。
    pub fn wants_recording(&self) -> bool {
        self.wants_capture() && self.record_enabled
    }

    /// 一時録画の画質。
    pub fn recorder_config(&self) -> bmz_camera::RecorderConfig {
        let config = self.normalized();
        bmz_camera::RecorderConfig {
            max_width: config.record_max_width,
            quality: config.record_quality_percent as u8,
        }
    }

    /// 取得側へ渡す設定。これが変わったときだけカメラを開き直す。
    pub fn capture_settings(&self) -> bmz_camera::CaptureSettings {
        let config = self.normalized();
        bmz_camera::CaptureSettings {
            device_name: config.device_name,
            device_id: config.device_id,
            width: config.width,
            height: config.height,
            fps: config.fps,
        }
    }

    /// 表示の調整値。カメラを開き直さずに次のフレームから反映する。
    pub fn view(&self) -> bmz_render::hand_camera::HandCameraView {
        let config = self.normalized();
        use bmz_render::hand_camera::HandCameraAspect;
        let aspect = match config.aspect {
            HandCameraAspectMode::Original => HandCameraAspect::Original,
            HandCameraAspectMode::Ratio4x3 => HandCameraAspect::Fixed(4.0 / 3.0),
            HandCameraAspectMode::Ratio16x9 => HandCameraAspect::Fixed(16.0 / 9.0),
            HandCameraAspectMode::Free => HandCameraAspect::Free {
                x: config.stretch_x_percent as f32 / 100.0,
                y: config.stretch_y_percent as f32 / 100.0,
            },
        };
        bmz_render::hand_camera::HandCameraView {
            aspect,
            flip_horizontal: config.flip_horizontal,
            flip_vertical: config.flip_vertical,
            zoom: config.zoom_percent as f32 / 100.0,
            crop_x: config.crop_x_percent as f32 / 100.0,
            crop_y: config.crop_y_percent as f32 / 100.0,
            offset_x: config.offset_x_percent as f32 / 100.0,
            offset_y: config.offset_y_percent as f32 / 100.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_off_and_does_not_want_capture() {
        let config = HandCameraConfig::default();
        assert!(!config.enabled);
        assert!(!config.wants_capture());
        assert_eq!(config.normalized(), config);
    }

    #[test]
    fn aspect_defaults_to_original_and_old_files_still_load() {
        use bmz_render::hand_camera::HandCameraAspect;
        // 縦横比の項目が無い古い設定ファイル。
        let old: HandCameraConfig = toml::from_str("enabled = true\nzoom_percent = 150\n").unwrap();
        assert_eq!(old.aspect, HandCameraAspectMode::Original);
        assert_eq!((old.stretch_x_percent, old.stretch_y_percent), (100, 100));
        assert_eq!(old.view().aspect, HandCameraAspect::Original);
        let toml = toml::to_string(&HandCameraConfig {
            aspect: HandCameraAspectMode::Ratio16x9,
            ..Default::default()
        })
        .unwrap();
        assert!(toml.contains("aspect = \"ratio16x9\""), "{toml}");
        let back: HandCameraConfig = toml::from_str(&toml).unwrap();
        assert_eq!(back.aspect, HandCameraAspectMode::Ratio16x9);
    }

    #[test]
    fn aspect_modes_and_free_stretch_map_to_the_view() {
        use bmz_render::hand_camera::HandCameraAspect;
        let mut config =
            HandCameraConfig { aspect: HandCameraAspectMode::Ratio4x3, ..Default::default() };
        assert_eq!(config.view().aspect, HandCameraAspect::Fixed(4.0 / 3.0));
        config.aspect = HandCameraAspectMode::Free;
        config.stretch_x_percent = 150;
        config.stretch_y_percent = 1;
        // 範囲外は丸める（50〜200%）。
        assert_eq!(config.view().aspect, HandCameraAspect::Free { x: 1.5, y: 0.5 });
        config.stretch_x_percent = 9999;
        assert_eq!(config.normalized().stretch_x_percent, 200);
    }

    #[test]
    fn enabled_without_device_does_not_want_capture() {
        let config = HandCameraConfig { enabled: true, ..Default::default() };
        assert!(!config.wants_capture());
        let config = HandCameraConfig { device_name: "  ".into(), ..config };
        assert!(!config.wants_capture());
        let config = HandCameraConfig { device_name: "Cam".into(), ..config };
        assert!(config.wants_capture());
        let off = HandCameraConfig { enabled: false, ..config };
        assert!(!off.wants_capture());
    }

    #[test]
    fn values_are_rounded_into_their_ranges() {
        let wild = HandCameraConfig {
            width: 99_999,
            height: 1,
            fps: 0,
            zoom_percent: 1000,
            crop_x_percent: 500,
            crop_y_percent: 101,
            offset_x_percent: -500,
            offset_y_percent: 500,
            overlay_x_percent: 300,
            overlay_y_percent: 101,
            overlay_width_percent: 0,
            overlay_opacity_percent: 400,
            ..Default::default()
        }
        .normalized();
        assert_eq!((wild.width, wild.height, wild.fps), (1920, 120, 1));
        assert_eq!((wild.zoom_percent, wild.crop_x_percent, wild.crop_y_percent), (400, 100, 100));
        assert_eq!((wild.offset_x_percent, wild.offset_y_percent), (-100, 100));
        assert_eq!((wild.overlay_x_percent, wild.overlay_y_percent), (100, 100));
        assert_eq!((wild.overlay_width_percent, wild.overlay_opacity_percent), (5, 100));
        let low = HandCameraConfig { width: 0, height: 5000, fps: 999, ..Default::default() }
            .normalized();
        assert_eq!((low.width, low.height, low.fps), (160, 1080, 60));
    }

    #[test]
    fn recording_needs_an_enabled_camera_and_defaults_on() {
        let config = HandCameraConfig::default();
        assert!(config.record_enabled);
        assert!(!config.wants_recording());
        let on = HandCameraConfig { enabled: true, device_name: "Cam".into(), ..config };
        assert!(on.wants_recording());
        assert!(!HandCameraConfig { record_enabled: false, ..on.clone() }.wants_recording());
        assert!(!HandCameraConfig { enabled: false, ..on }.wants_recording());
    }

    #[test]
    fn recording_values_are_rounded() {
        let wild = HandCameraConfig {
            record_max_width: 99_999,
            record_quality_percent: 1,
            ..Default::default()
        }
        .normalized();
        assert_eq!((wild.record_max_width, wild.record_quality_percent), (1920, 30));
        let config = HandCameraConfig { record_quality_percent: 500, ..Default::default() };
        assert_eq!(config.recorder_config().quality, 95);
    }

    #[test]
    fn recording_defaults_match_the_camera_and_the_recorder() {
        let config = HandCameraConfig::default();
        assert_eq!(config.recorder_config(), bmz_camera::RecorderConfig::default());
        assert_eq!((config.record_max_width, config.record_quality_percent), (1920, 90));
    }

    #[test]
    fn saved_old_recording_defaults_move_to_the_new_ones() {
        let load = |text: &str| {
            let mut config: HandCameraConfig = toml::from_str(text).unwrap();
            config.migrate_record_defaults();
            (config.record_max_width, config.record_quality_percent)
        };
        // 版の無いファイルで前の既定値のままなら、新しい既定値にする。
        assert_eq!(load("record_max_width = 640\nrecord_quality_percent = 70\n"), (1920, 90));
        // 自分で変えた値は変えない（項目ごと）。
        assert_eq!(load("record_max_width = 1280\nrecord_quality_percent = 95\n"), (1280, 95));
        assert_eq!(load("record_max_width = 800\nrecord_quality_percent = 70\n"), (800, 90));
        // 項目が無ければ新しい既定値。
        assert_eq!(load("enabled = true\n"), (1920, 90));
        // 版があるファイルは、前の既定値と同じでも自分で選んだ値として残す。
        let chosen = HandCameraConfig {
            record_max_width: 640,
            record_quality_percent: 70,
            ..Default::default()
        };
        assert_eq!(load(&toml::to_string(&chosen).unwrap()), (640, 70));
    }

    #[test]
    fn missing_and_unknown_fields_fall_back_to_defaults() {
        let parsed: HandCameraConfig =
            toml::from_str("enabled = true\nzoom_percent = 250\n").unwrap();
        assert!(parsed.enabled);
        assert_eq!(parsed.zoom_percent, 250);
        assert_eq!(parsed.width, 640);
        assert_eq!(parsed.display, HandCameraDisplayMode::Overlay);
        let parsed: HandCameraConfig = toml::from_str("display = \"bga_frame\"").unwrap();
        assert_eq!(parsed.display, HandCameraDisplayMode::BgaFrame);
    }

    #[test]
    fn view_and_capture_settings_use_rounded_values() {
        let config = HandCameraConfig {
            device_name: "Cam".into(),
            width: 5,
            zoom_percent: 9999,
            offset_x_percent: -20,
            flip_horizontal: true,
            ..Default::default()
        };
        assert_eq!(config.capture_settings().width, 160);
        let view = config.view();
        assert_eq!(view.zoom, 4.0);
        assert_eq!(view.offset_x, -0.2);
        assert!(view.flip_horizontal && !view.flip_vertical);
    }

    #[test]
    fn display_changes_do_not_change_capture_settings() {
        let base =
            HandCameraConfig { enabled: true, device_name: "Cam".into(), ..Default::default() };
        let tweaked = HandCameraConfig {
            flip_horizontal: true,
            zoom_percent: 300,
            crop_x_percent: 10,
            offset_y_percent: 30,
            overlay_opacity_percent: 40,
            display: HandCameraDisplayMode::BgaFrame,
            ..base.clone()
        };
        assert_eq!(base.capture_settings(), tweaked.capture_settings());
    }
}
