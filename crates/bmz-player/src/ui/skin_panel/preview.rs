//! スキン設定ページの見本の枠。見本そのものは `app::skin_preview` が作る。
use super::*;

/// 見本を出せる画面。まだ出せない画面はここに無い（増やすときはここと
/// `app::skin_preview` の仮データを足す）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SkinPreviewTarget {
    Select,
    Title,
    ModeSelect,
    Decide,
    Result,
    CourseResult,
}

impl SkinPreviewTarget {
    fn from_slot(slot: SkinSlot) -> Option<Self> {
        match slot {
            SkinSlot::Select => Some(Self::Select),
            SkinSlot::Title => Some(Self::Title),
            SkinSlot::ModeSelect => Some(Self::ModeSelect),
            SkinSlot::Decide => Some(Self::Decide),
            SkinSlot::Result => Some(Self::Result),
            SkinSlot::CourseResult => Some(Self::CourseResult),
            _ => None,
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
    /// 見本がまだ無い画面なら `Some(None)`。
    pub(crate) fn skin_preview_target(&self) -> Option<Option<SkinPreviewTarget>> {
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
    let Some(target) = SkinPreviewTarget::from_slot(slot) else {
        ui.weak(tr!(text, "skin-preview-not-yet"));
        return;
    };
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
        assert_eq!(keys.len(), 6, "{keys:?}");
        for locale in AppLocale::SUPPORTED {
            for key in &keys {
                assert_ne!(text(locale, key), *key, "{} {key}", locale.code());
            }
        }
    }
}
