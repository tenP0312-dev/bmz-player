use super::*;
use crate::config::hand_camera::{
    COMMON_FPS, COMMON_SIZES, CROP_RANGE, HandCameraConfig, HandCameraDisplayMode, OFFSET_RANGE,
    OVERLAY_WIDTH_RANGE, ZOOM_RANGE,
};

/// 手元カメラ設定のデバイス選択用キャッシュ。
///
/// 一覧は「カメラ一覧を更新」を押したときだけ、別スレッドで列挙する。
/// 設定画面を開いただけではデバイスにアクセスしない。
#[derive(Default)]
pub(in crate::ui) struct HandCameraPickerState {
    devices: Vec<bmz_camera::CameraDevice>,
    listed: bool,
    error: String,
    receiver: Option<std::sync::mpsc::Receiver<Result<Vec<bmz_camera::CameraDevice>, String>>>,
}

impl HandCameraPickerState {
    fn refresh(&mut self) {
        if self.receiver.is_some() {
            return;
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        self.receiver = Some(receiver);
        self.error.clear();
        std::thread::spawn(move || {
            let _ = sender.send(bmz_camera::list_devices());
        });
    }

    fn poll(&mut self) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        match receiver.try_recv() {
            Ok(result) => {
                self.receiver = None;
                self.listed = true;
                match result {
                    Ok(devices) => self.devices = devices,
                    Err(error) => {
                        self.devices.clear();
                        self.error = error;
                    }
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.receiver = None,
        }
    }
}

pub(super) fn build_hand_camera_section(
    ui: &mut egui::Ui,
    config: &mut AppConfig,
    text: Localizer,
    picker: &mut HandCameraPickerState,
) {
    picker.poll();
    let camera = &mut config.hand_camera;
    SettingsSection::new(SettingsPage::Video, tr!(text, "settings-hand-camera-title"))
        .scope(tr!(text, "settings-scope-app"))
        .id_salt("settings_hand_camera")
        .show(ui, |ui| {
            ui.label(tr!(text, "settings-hand-camera-help"));
            ui.checkbox(&mut camera.enabled, tr!(text, "settings-hand-camera-enabled"));

            ui.horizontal_wrapped(|ui| {
                let selected = if camera.device_name.is_empty() {
                    tr!(text, "common-unspecified")
                } else {
                    camera.device_name.clone()
                };
                egui::ComboBox::new("hand_camera_device", tr!(text, "settings-hand-camera-device"))
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                camera.device_name.is_empty(),
                                tr!(text, "common-unspecified"),
                            )
                            .clicked()
                        {
                            camera.device_name.clear();
                            camera.device_id.clear();
                        }
                        for device in &picker.devices {
                            let selected = camera.device_name == device.name
                                && camera.device_id == device.id.clone().unwrap_or_default();
                            if ui.selectable_label(selected, &device.name).clicked() {
                                camera.device_name = device.name.clone();
                                camera.device_id = device.id.clone().unwrap_or_default();
                            }
                        }
                    });
                let busy = picker.receiver.is_some();
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(tr!(text, "settings-hand-camera-refresh")),
                    )
                    .clicked()
                {
                    picker.refresh();
                }
                if busy {
                    ui.label(tr!(text, "settings-hand-camera-listing"));
                } else if picker.listed && picker.error.is_empty() {
                    ui.label(tr!(text, "common-count", "count" => picker.devices.len()));
                }
            });
            if !picker.error.is_empty() {
                ui.label(
                    tr!(text, "settings-hand-camera-list-error", "error" => picker.error.clone()),
                );
            }
            if camera.enabled && camera.device_name.is_empty() {
                ui.label(tr!(text, "settings-hand-camera-no-device"));
            }

            ui.horizontal_wrapped(|ui| {
                size_combo(ui, camera, text);
                fps_combo(ui, camera, text);
            });
            ui.label(tr!(text, "settings-hand-camera-format-help"));

            egui::ComboBox::new("hand_camera_display", tr!(text, "settings-hand-camera-display"))
                .selected_text(display_mode_label(camera.display, text))
                .show_ui(ui, |ui| {
                    for mode in [HandCameraDisplayMode::Overlay, HandCameraDisplayMode::BgaFrame] {
                        ui.selectable_value(
                            &mut camera.display,
                            mode,
                            display_mode_label(mode, text),
                        );
                    }
                });
            if camera.display == HandCameraDisplayMode::BgaFrame {
                ui.label(tr!(text, "settings-hand-camera-bga-frame-help"));
            } else {
                percent_slider(
                    ui,
                    &mut camera.overlay_x_percent,
                    0..=100,
                    text,
                    "settings-hand-camera-overlay-x",
                );
                percent_slider(
                    ui,
                    &mut camera.overlay_y_percent,
                    0..=100,
                    text,
                    "settings-hand-camera-overlay-y",
                );
                percent_slider(
                    ui,
                    &mut camera.overlay_width_percent,
                    OVERLAY_WIDTH_RANGE.0..=OVERLAY_WIDTH_RANGE.1,
                    text,
                    "settings-hand-camera-overlay-width",
                );
                percent_slider(
                    ui,
                    &mut camera.overlay_opacity_percent,
                    0..=100,
                    text,
                    "settings-hand-camera-overlay-opacity",
                );
            }

            ui.checkbox(
                &mut camera.flip_horizontal,
                tr!(text, "settings-hand-camera-flip-horizontal"),
            );
            ui.checkbox(&mut camera.flip_vertical, tr!(text, "settings-hand-camera-flip-vertical"));
            percent_slider(
                ui,
                &mut camera.zoom_percent,
                ZOOM_RANGE.0..=ZOOM_RANGE.1,
                text,
                "settings-hand-camera-zoom",
            );
            percent_slider(
                ui,
                &mut camera.crop_x_percent,
                CROP_RANGE.0..=CROP_RANGE.1,
                text,
                "settings-hand-camera-crop-x",
            );
            percent_slider(
                ui,
                &mut camera.crop_y_percent,
                CROP_RANGE.0..=CROP_RANGE.1,
                text,
                "settings-hand-camera-crop-y",
            );
            let offset = |ui: &mut egui::Ui, value: &mut i32, key: &str| {
                ui.add(
                    egui::Slider::new(value, OFFSET_RANGE.0..=OFFSET_RANGE.1)
                        .suffix("%")
                        .text(text.text(key)),
                );
            };
            offset(ui, &mut camera.offset_x_percent, "settings-hand-camera-offset-x");
            offset(ui, &mut camera.offset_y_percent, "settings-hand-camera-offset-y");
            ui.label(tr!(text, "settings-hand-camera-view-help"));
            if ui.button(tr!(text, "settings-hand-camera-reset-view")).clicked() {
                let defaults = HandCameraConfig::default();
                camera.flip_horizontal = defaults.flip_horizontal;
                camera.flip_vertical = defaults.flip_vertical;
                camera.zoom_percent = defaults.zoom_percent;
                camera.crop_x_percent = defaults.crop_x_percent;
                camera.crop_y_percent = defaults.crop_y_percent;
                camera.offset_x_percent = defaults.offset_x_percent;
                camera.offset_y_percent = defaults.offset_y_percent;
            }
            ui.label(tr!(text, "settings-hand-camera-permission-help"));
        });
}

fn percent_slider(
    ui: &mut egui::Ui,
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    text: Localizer,
    key: &str,
) {
    ui.add(egui::Slider::new(value, range).suffix("%").text(text.text(key)));
}

fn display_mode_label(mode: HandCameraDisplayMode, text: Localizer) -> String {
    match mode {
        HandCameraDisplayMode::Overlay => tr!(text, "settings-hand-camera-display-overlay"),
        HandCameraDisplayMode::BgaFrame => tr!(text, "settings-hand-camera-display-bga-frame"),
    }
}

/// よく使う大きさ＋今の値。範囲外の値は設定ファイルの手編集でも入るため、今の値も必ず並べる。
fn size_combo(ui: &mut egui::Ui, camera: &mut HandCameraConfig, text: Localizer) {
    let current = (camera.width, camera.height);
    let mut choices = COMMON_SIZES.to_vec();
    if !choices.contains(&current) {
        choices.push(current);
    }
    egui::ComboBox::new("hand_camera_size", tr!(text, "settings-hand-camera-size"))
        .selected_text(format!("{}×{}", current.0, current.1))
        .show_ui(ui, |ui| {
            for (width, height) in choices {
                if ui
                    .selectable_label(current == (width, height), format!("{width}×{height}"))
                    .clicked()
                {
                    camera.width = width;
                    camera.height = height;
                }
            }
        });
}

fn fps_combo(ui: &mut egui::Ui, camera: &mut HandCameraConfig, text: Localizer) {
    let mut choices = COMMON_FPS.to_vec();
    if !choices.contains(&camera.fps) {
        choices.push(camera.fps);
    }
    egui::ComboBox::new("hand_camera_fps", tr!(text, "settings-hand-camera-fps"))
        .selected_text(camera.fps.to_string())
        .show_ui(ui, |ui| {
            for fps in choices {
                ui.selectable_value(&mut camera.fps, fps, fps.to_string());
            }
        });
}
