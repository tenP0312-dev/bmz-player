//! スキン設定ページの見本の枠。見本そのものは `app::skin_preview` が作る。
use bmz_core::lane::KeyMode;

use super::*;

/// 見本を出す画面。スキンのページで選べる画面はすべて出せる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SkinPreviewTarget {
    Select,
    Title,
    ModeSelect,
    Decide,
    Result,
    CourseResult,
    /// `key_mode` は鍵盤数の枠の値。BATTLE は1人分の鍵盤数（5K・7K・24K）。
    Play {
        key_mode: KeyMode,
        battle: bool,
    },
}

impl SkinPreviewTarget {
    fn from_slot(slot: SkinSlot) -> Self {
        let play = |key_mode| Self::Play { key_mode, battle: false };
        let battle = |key_mode| Self::Play { key_mode, battle: true };
        match slot {
            SkinSlot::Select => Self::Select,
            SkinSlot::Title => Self::Title,
            SkinSlot::ModeSelect => Self::ModeSelect,
            SkinSlot::Decide => Self::Decide,
            SkinSlot::Result => Self::Result,
            SkinSlot::CourseResult => Self::CourseResult,
            SkinSlot::Play4 => play(KeyMode::K4),
            SkinSlot::Play5 => play(KeyMode::K5),
            SkinSlot::Play6 => play(KeyMode::K6),
            SkinSlot::Play7 => play(KeyMode::K7),
            SkinSlot::Play8 => play(KeyMode::K8),
            SkinSlot::Play9 => play(KeyMode::K9),
            SkinSlot::Play10 => play(KeyMode::K10),
            SkinSlot::Play14 => play(KeyMode::K14),
            SkinSlot::Play24 => play(KeyMode::K24),
            SkinSlot::Play48 => play(KeyMode::K48),
            SkinSlot::Battle5 => battle(KeyMode::K5),
            SkinSlot::Battle7 => battle(KeyMode::K7),
            SkinSlot::Battle24 => battle(KeyMode::K24),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SkinPreviewStatus {
    /// プレイ中は出さない。
    Playing,
    Loading,
    Ready,
    /// スキンが指定されておらず、BMZ の画面を使う。
    Builtin,
    Failed(String),
}

/// app がこのフレームの前に渡す見本の状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SkinPreviewView {
    pub(crate) target: SkinPreviewTarget,
    pub(crate) status: SkinPreviewStatus,
    /// 表示する画像とそのピクセル数。読み込み中は前の見本のことがある。
    pub(crate) image: Option<(egui::TextureId, [u32; 2])>,
}

fn view_id() -> egui::Id {
    egui::Id::new("skin_preview_view")
}

impl EguiLayer {
    /// スキンのページを開いていれば、選んでいる画面の見本の対象。
    pub(crate) fn skin_preview_target(&self) -> Option<SkinPreviewTarget> {
        if !self.visible || SettingsNavigation::load(&self.ctx).page != SettingsPage::Skin {
            return None;
        }
        Some(SkinPreviewTarget::from_slot(SkinEditorState::load(&self.ctx).slot))
    }

    pub(crate) fn set_skin_preview_view(&self, view: Option<SkinPreviewView>) {
        self.ctx.data_mut(|data| match view {
            Some(view) => {
                data.insert_temp(view_id(), view);
            }
            None => data.remove::<SkinPreviewView>(view_id()),
        });
    }
}

/// 見本の表示切り替えと、見本の枠。
pub(super) fn build_skin_preview(
    ui: &mut egui::Ui,
    hidden: &mut bool,
    slot: SkinSlot,
    text: Localizer,
) {
    let mut show = !*hidden;
    if ui.checkbox(&mut show, tr!(text, "skin-preview-show")).changed() {
        *hidden = !show;
    }
    if !show {
        return;
    }
    let target = SkinPreviewTarget::from_slot(slot);
    let view = ui
        .ctx()
        .data_mut(|data| data.get_temp::<SkinPreviewView>(view_id()))
        // 画面を選び直したフレームは、前の画面の見本が残っている。
        .filter(|view| view.target == target);
    let status = view.as_ref().map_or(SkinPreviewStatus::Loading, |view| view.status.clone());
    match &status {
        SkinPreviewStatus::Playing => {
            ui.weak(tr!(text, "skin-preview-playing"));
            return;
        }
        SkinPreviewStatus::Builtin => {
            ui.weak(tr!(text, "skin-preview-builtin"));
            return;
        }
        SkinPreviewStatus::Failed(error) => {
            ui.colored_label(ui.visuals().error_fg_color, tr!(text, "skin-preview-failed"));
            ui.weak(error);
            return;
        }
        SkinPreviewStatus::Loading => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr!(text, "skin-preview-loading"));
            });
        }
        SkinPreviewStatus::Ready => {}
    }
    if let Some((id, [width, height])) = view.and_then(|view| view.image) {
        // 下の設定項目が隠れないように、高さは残りの半分まで。
        let max =
            egui::vec2(ui.available_width().min(480.0), (ui.available_height() * 0.5).max(90.0));
        let size = egui::vec2(width.max(1) as f32, height.max(1) as f32);
        let scale = (max.x / size.x).min(max.y / size.y);
        ui.add(egui::Image::new(egui::load::SizedTexture::new(id, size * scale)));
    }
}

#[cfg(test)]
mod tests {
    use crate::i18n::{AppLocale, text};

    /// この画面が使うキーを、すべての言語のカタログで解決できる。欠けたキーは
    /// 画面にキー名がそのまま出る。
    #[test]
    fn preview_messages_exist_in_every_catalog() {
        let source = include_str!("preview.rs");
        let keys: std::collections::BTreeSet<_> = source
            .split('"')
            .filter(|part| {
                part.starts_with("skin-preview-")
                    && !part.ends_with('-')
                    && part.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'-')
            })
            .collect();
        assert_eq!(keys.len(), 5, "{keys:?}");
        for locale in AppLocale::SUPPORTED {
            for key in &keys {
                assert_ne!(text(locale, key), *key, "{} {key}", locale.code());
            }
        }
    }
}
