//! 手元カメラの表示計算（切り抜き・拡大・位置・反転）。
//!
//! 映像（RGBA テクスチャ）は app 側が `HAND_CAMERA_TEXTURE` へ上げる。ここは
//! 「枠の中のどこを、どう映すか」を決める純粋な計算だけを持つ。

use crate::plan::{Rect, UvRect};

/// 映像そのものを縦・横に伸縮して変える縦横比。切り抜き・拡大・反転とは独立で、
/// 映像全体を一様に伸縮するので、どの順に組み合わせても同じ見た目になる。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum HandCameraAspect {
    /// 元の縦横比のまま。
    #[default]
    Original,
    /// 映像全体を、この縦横比（幅 / 高さ）になるように伸縮する。
    Fixed(f32),
    /// 横・縦の倍率（1.0 が元の大きさ。0.5〜2.0）。横は幅だけ、縦は高さだけに効く。
    Free { x: f32, y: f32 },
}

impl HandCameraAspect {
    /// 映像の大きさに対する伸縮。映像の大きさが分からない（0）ときや値が非数のときは伸縮しない。
    pub fn stretch(self, frame_size: [u32; 2]) -> HandCameraStretch {
        let mut stretch = HandCameraStretch::default();
        match self {
            Self::Original => {}
            Self::Fixed(aspect) => {
                if frame_size[0] != 0 && frame_size[1] != 0 && aspect.is_finite() {
                    let ratio =
                        aspect.clamp(0.2, 5.0) * frame_size[1] as f32 / frame_size[0] as f32;
                    stretch.fit_ratio = ratio.clamp(0.1, 10.0);
                }
            }
            Self::Free { x, y } => {
                if x.is_finite() && y.is_finite() {
                    stretch.scale = [x.clamp(0.5, 2.0), y.clamp(0.5, 2.0)];
                }
            }
        }
        stretch
    }
}

/// 映像の伸縮。2段階に分かれ、どちらか一方だけが 1 以外になる（二重には掛からない）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandCameraStretch {
    /// 4:3 / 16:9 用。収め方を決める前の映像の幅に掛ける（高さに対する横の伸び）。
    pub fit_ratio: f32,
    /// 「自由」用。収め方で配置を決めた後の幅・高さに、それぞれ中心から掛ける。
    pub scale: [f32; 2],
}

impl Default for HandCameraStretch {
    fn default() -> Self {
        Self { fit_ratio: 1.0, scale: [1.0, 1.0] }
    }
}

impl HandCameraStretch {
    /// スキンの `stretch` で配置した後に掛ける幅・高さの倍率。枠いっぱい（0 以下）は元の大きさを
    /// 使わないので、`fit_ratio` もここで横に掛ける。
    pub fn placed_scale(self, skin_stretch: i32) -> [f32; 2] {
        let [x, y] = self.scale;
        if skin_stretch <= 0 { [x * self.fit_ratio, y] } else { [x, y] }
    }
}

/// `rect` の中心を保って、幅と高さに倍率を掛ける。
pub fn scale_about_center(rect: Rect, [x, y]: [f32; 2]) -> Rect {
    let (width, height) = (rect.width * x, rect.height * y);
    Rect {
        x: rect.x + (rect.width - width) / 2.0,
        y: rect.y + (rect.height - height) / 2.0,
        width,
        height,
    }
}

/// 配置済みの映像を中心から `scale` 倍にする。`frame` と元の配置を合わせた範囲からはみ出る所は
/// 切り落とし（uv を詰める）、縮めて空いた所は空けておく。1 倍なら何も変えない。
/// 収め方が元から枠をはみ出していた分は、従来どおり残す（切り抜きはスキンに任せる）。
pub fn scale_placed(frame: Rect, placed: Rect, uv: UvRect, scale: [f32; 2]) -> (Rect, UvRect) {
    if scale == [1.0, 1.0] || placed.width <= 0.0 || placed.height <= 0.0 {
        return (placed, uv);
    }
    let scaled = scale_about_center(placed, scale);
    let x0 = scaled.x.max(frame.x.min(placed.x));
    let y0 = scaled.y.max(frame.y.min(placed.y));
    let x1 = (scaled.x + scaled.width).min((frame.x + frame.width).max(placed.x + placed.width));
    let y1 = (scaled.y + scaled.height).min((frame.y + frame.height).max(placed.y + placed.height));
    if x1 - x0 <= f32::EPSILON || y1 - y0 <= f32::EPSILON {
        return (placed, uv);
    }
    let (u_per, v_per) = (uv.width / scaled.width, uv.height / scaled.height);
    (
        Rect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 },
        UvRect {
            x: uv.x + (x0 - scaled.x) * u_per,
            y: uv.y + (y0 - scaled.y) * v_per,
            width: (x1 - x0) * u_per,
            height: (y1 - y0) * v_per,
        },
    )
}

/// 映す範囲と位置の調整値。意味は Arena oraja の HandCameraView と同じ。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandCameraView {
    /// 映像そのものの縦横比の変更。
    pub aspect: HandCameraAspect,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    /// 拡大率。1.0〜4.0（100〜400%）。
    pub zoom: f32,
    /// 切り抜き位置。0〜1、0.5 が中央。映像全体に対する割合で、反転後の見た目の向き
    /// （X は大きいほど右、Y は大きいほど下）。
    pub crop_x: f32,
    pub crop_y: f32,
    /// 表示位置。枠の幅・高さに対する割合（-1〜1）。X は正で右、Y は正で下。
    pub offset_x: f32,
    pub offset_y: f32,
}

impl Default for HandCameraView {
    fn default() -> Self {
        Self {
            aspect: HandCameraAspect::Original,
            flip_horizontal: false,
            flip_vertical: false,
            zoom: 1.0,
            crop_x: 0.5,
            crop_y: 0.5,
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }
}

/// プレイ画面の上に重ねる手元カメラ。位置・大きさは画面に対する割合（0〜100%）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandCameraOverlay {
    pub texture_id: u32,
    pub frame_size: [u32; 2],
    /// 枠の左上の位置（画面に対する%）。
    pub x_percent: f32,
    pub y_percent: f32,
    /// 枠の幅（画面に対する%）。高さは映像の縦横比から決める。
    pub width_percent: f32,
    pub opacity: f32,
    pub view: HandCameraView,
}

/// スキンの `camera` 部品に渡す映像。位置・大きさ・切り出しはスキンが決め、
/// ここの `view`（拡大・切り抜き位置・表示位置・反転）がその上に足される。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandCameraPart {
    pub texture_id: u32,
    pub frame_size: [u32; 2],
    pub view: HandCameraView,
}

/// スキンの切り出し `base`（映像全体に対する 0〜1 の `[x, y, 幅, 高さ]`）を、映像のピクセルに直す。
/// Arena oraja の `CameraCrop.pixels` と同じ丸め（始点は切り捨て、終点は四捨五入）。
pub fn skin_crop_pixels(base: [f32; 4], frame_size: [u32; 2]) -> [u32; 4] {
    let [fw, fh] = [frame_size[0].max(1), frame_size[1].max(1)];
    let left = ((base[0] * fw as f32) as u32).min(fw - 1);
    let top = ((base[1] * fh as f32) as u32).min(fh - 1);
    let right = (((base[0] + base[2]) * fw as f32).round() as u32).max(left + 1).min(fw);
    let bottom = (((base[1] + base[3]) * fh as f32).round() as u32).max(top + 1).min(fh);
    [left, top, right - left, bottom - top]
}

/// スキンの切り出しに本体の拡大率・切り抜き位置を足した、映像の範囲（ピクセル `[x, y, 幅, 高さ]`、反転前）。
///
/// Arena oraja の `HandCameraView.source` と同じ。スキンの切り出しを中心から拡大率で縮め、
/// 切り抜き位置（50 が中央）だけ映像全体の中で動かす（スキンの切り抜き位置に加算）。
/// 範囲は映像の端で止まる。反転しているときは、見た目の向きに合わせてずらす向きを逆にする。
pub fn skin_source_window(base: [u32; 4], frame_size: [u32; 2], view: &HandCameraView) -> [u32; 4] {
    let [fw, fh] = [frame_size[0].max(1), frame_size[1].max(1)];
    let zoom = view.zoom.clamp(1.0, 4.0);
    let width = ((base[2] as f32 / zoom).round() as u32).clamp(1, fw);
    let height = ((base[3] as f32 / zoom).round() as u32).clamp(1, fh);
    let shift = |crop: f32, flipped: bool| {
        let shift = crop.clamp(0.0, 1.0) - 0.5;
        if flipped { -shift } else { shift }
    };
    let centre_x = base[0] as f32
        + base[2] as f32 / 2.0
        + fw as f32 * shift(view.crop_x, view.flip_horizontal);
    let centre_y =
        base[1] as f32 + base[3] as f32 / 2.0 + fh as f32 * shift(view.crop_y, view.flip_vertical);
    let place = |centre: f32, size: u32, full: u32| {
        ((centre - size as f32 / 2.0).round().max(0.0) as u32).min(full - size)
    };
    [place(centre_x, width, fw), place(centre_y, height, fh), width, height]
}

/// 枠（正規化された描画領域）とその中の映像範囲。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandCameraLayout {
    pub rect: Rect,
    pub uv: UvRect,
}

/// 映像全体のうち映す範囲（反転前、見た目の向きで 0〜1）の左上と大きさ。
pub fn crop_window(view: &HandCameraView) -> (f32, f32, f32) {
    let size = 1.0 / view.zoom.clamp(1.0, 4.0);
    let place = |crop: f32| (crop.clamp(0.0, 1.0) - 0.5 + 0.5 - size / 2.0).clamp(0.0, 1.0 - size);
    (place(view.crop_x), place(view.crop_y), size)
}

/// 枠 `frame` の中へ、映像の `crop_window` を `offset` ずらして映す。
/// 枠の外へは出さない。枠の外へ全部ずれたときは `None`。
pub fn layout_in_frame(frame: Rect, view: &HandCameraView) -> Option<HandCameraLayout> {
    let (wx, wy, size) = crop_window(view);
    let shifted_x = frame.x + view.offset_x.clamp(-1.0, 1.0) * frame.width;
    let shifted_y = frame.y + view.offset_y.clamp(-1.0, 1.0) * frame.height;
    let x0 = shifted_x.max(frame.x);
    let y0 = shifted_y.max(frame.y);
    let x1 = (shifted_x + frame.width).min(frame.x + frame.width);
    let y1 = (shifted_y + frame.height).min(frame.y + frame.height);
    if x1 - x0 <= f32::EPSILON || y1 - y0 <= f32::EPSILON {
        return None;
    }
    // 見た目の向きでの uv。反転は最後に写す。
    let u0 = wx + (x0 - shifted_x) / frame.width * size;
    let u1 = wx + (x1 - shifted_x) / frame.width * size;
    let v0 = wy + (y0 - shifted_y) / frame.height * size;
    let v1 = wy + (y1 - shifted_y) / frame.height * size;
    let (u0, u1) = if view.flip_horizontal { (1.0 - u0, 1.0 - u1) } else { (u0, u1) };
    let (v0, v1) = if view.flip_vertical { (1.0 - v0, 1.0 - v1) } else { (v0, v1) };
    Some(HandCameraLayout {
        rect: Rect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 },
        uv: UvRect { x: u0, y: v0, width: u1 - u0, height: v1 - v0 },
    })
}

/// 重ね表示の枠（正規化キャンバス座標）。画面からはみ出さないよう収める。
/// `canvas_aspect` はキャンバスの幅/高さ。
pub fn overlay_frame(overlay: &HandCameraOverlay, canvas_aspect: f32) -> Option<Rect> {
    let [frame_w, frame_h] = overlay.frame_size;
    if frame_w == 0 || frame_h == 0 || canvas_aspect <= 0.0 || !canvas_aspect.is_finite() {
        return None;
    }
    let width = (overlay.width_percent / 100.0).clamp(0.02, 1.0);
    // 高さは、映像の縦横比（4:3 / 16:9 なら伸縮後）から決める。
    let stretch = overlay.view.aspect.stretch(overlay.frame_size);
    let video_aspect = frame_w as f32 / frame_h as f32 * stretch.fit_ratio;
    let mut height = width / video_aspect * canvas_aspect;
    let mut width = width;
    if height > 1.0 {
        width /= height;
        height = 1.0;
    }
    let x = (overlay.x_percent / 100.0).clamp(0.0, 1.0 - width);
    let y = (overlay.y_percent / 100.0).clamp(0.0, 1.0 - height);
    // 「自由」は、その矩形の中心から幅と高さを別々に変え、画面の中へ収め直す。
    let scaled = scale_about_center(Rect { x, y, width, height }, stretch.scale);
    let (width, height) = (scaled.width.min(1.0), scaled.height.min(1.0));
    Some(Rect {
        x: scaled.x.clamp(0.0, 1.0 - width),
        y: scaled.y.clamp(0.0, 1.0 - height),
        width,
        height,
    })
}

/// 重ね表示の描画コマンド。映すものがなければ `None`。
pub fn overlay_command(
    overlay: &HandCameraOverlay,
    canvas_aspect: f32,
) -> Option<crate::plan::DrawCommand> {
    let frame = overlay_frame(overlay, canvas_aspect)?;
    let layout = layout_in_frame(frame, &overlay.view)?;
    let alpha = overlay.opacity.clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return None;
    }
    Some(crate::plan::DrawCommand::Image {
        rect: layout.rect,
        uv: layout.uv,
        source_size: None,
        texture: crate::plan::HAND_CAMERA_TEXTURE,
        tint: crate::plan::Color::rgba(1.0, 1.0, 1.0, alpha),
        blend: crate::skin::BlendMode::Normal,
        sampling: crate::plan::ImageSampling::Linear,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Rect = Rect { x: 0.2, y: 0.1, width: 0.4, height: 0.3 };

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn default_view_shows_whole_frame() {
        let layout = layout_in_frame(FRAME, &HandCameraView::default()).unwrap();
        let (r, uv) = (layout.rect, layout.uv);
        assert!(close(r.x, FRAME.x) && close(r.y, FRAME.y));
        assert!(close(r.width, FRAME.width) && close(r.height, FRAME.height));
        assert!(close(uv.x, 0.0) && close(uv.y, 0.0));
        assert!(close(uv.width, 1.0) && close(uv.height, 1.0));
    }

    #[test]
    fn crop_position_is_inert_without_zoom() {
        let view = HandCameraView { crop_x: 0.0, crop_y: 1.0, ..Default::default() };
        assert_eq!(crop_window(&view), (0.0, 0.0, 1.0));
    }

    #[test]
    fn zoom_halves_the_window_and_crop_moves_it_within_the_video() {
        let center = HandCameraView { zoom: 2.0, ..Default::default() };
        assert_eq!(crop_window(&center), (0.25, 0.25, 0.5));
        let left_top = HandCameraView { zoom: 2.0, crop_x: 0.0, crop_y: 0.0, ..Default::default() };
        assert_eq!(crop_window(&left_top), (0.0, 0.0, 0.5));
        let right_bottom =
            HandCameraView { zoom: 2.0, crop_x: 1.0, crop_y: 1.0, ..Default::default() };
        assert_eq!(crop_window(&right_bottom), (0.5, 0.5, 0.5));
        let one_percent = HandCameraView { zoom: 2.0, crop_x: 0.51, ..Default::default() };
        assert!(close(crop_window(&one_percent).0, 0.26));
    }

    #[test]
    fn zoom_is_limited_to_400_percent() {
        let view = HandCameraView { zoom: 9.0, ..Default::default() };
        assert_eq!(crop_window(&view).2, 0.25);
        let view = HandCameraView { zoom: 0.1, ..Default::default() };
        assert_eq!(crop_window(&view).2, 1.0);
    }

    #[test]
    fn flip_mirrors_uv_and_both_flips_rotate_180() {
        let h = HandCameraView { flip_horizontal: true, ..Default::default() };
        let uv = layout_in_frame(FRAME, &h).unwrap().uv;
        assert!(close(uv.x, 1.0) && close(uv.width, -1.0), "{uv:?}");
        assert!(close(uv.y, 0.0) && close(uv.height, 1.0), "{uv:?}");
        let both =
            HandCameraView { flip_horizontal: true, flip_vertical: true, ..Default::default() };
        let uv = layout_in_frame(FRAME, &both).unwrap().uv;
        assert!(close(uv.x, 1.0) && close(uv.width, -1.0), "{uv:?}");
        assert!(close(uv.y, 1.0) && close(uv.height, -1.0), "{uv:?}");
    }

    #[test]
    fn crop_x_follows_the_flipped_picture() {
        // 左右反転しても「Xが大きいほど見た目で右」。見た目の右半分は元映像の左半分。
        let view =
            HandCameraView { zoom: 2.0, crop_x: 1.0, flip_horizontal: true, ..Default::default() };
        let uv = layout_in_frame(FRAME, &view).unwrap().uv;
        assert!(close(uv.x, 0.5) && close(uv.width, -0.5), "{uv:?}");
    }

    #[test]
    fn offset_shifts_inside_the_frame_and_never_leaves_it() {
        let view = HandCameraView { offset_x: 0.5, ..Default::default() };
        let layout = layout_in_frame(FRAME, &view).unwrap();
        assert!(close(layout.rect.x, FRAME.x + FRAME.width * 0.5));
        assert!(close(layout.rect.width, FRAME.width * 0.5));
        assert!(close(layout.rect.x + layout.rect.width, FRAME.x + FRAME.width));
        assert!(close(layout.uv.x, 0.0) && close(layout.uv.width, 0.5));
        let view = HandCameraView { offset_y: -0.25, ..Default::default() };
        let layout = layout_in_frame(FRAME, &view).unwrap();
        assert!(close(layout.rect.y, FRAME.y));
        assert!(close(layout.uv.y, 0.25) && close(layout.uv.height, 0.75));
        let gone = HandCameraView { offset_x: 1.0, ..Default::default() };
        assert!(layout_in_frame(FRAME, &gone).is_none());
    }

    fn overlay() -> HandCameraOverlay {
        HandCameraOverlay {
            texture_id: 24,
            frame_size: [640, 480],
            x_percent: 76.0,
            y_percent: 3.0,
            width_percent: 22.0,
            opacity: 1.0,
            view: HandCameraView::default(),
        }
    }

    #[test]
    fn overlay_height_follows_video_and_canvas_aspect() {
        let rect = overlay_frame(&overlay(), 16.0 / 9.0).unwrap();
        assert!(close(rect.width, 0.22));
        assert!(close(rect.height, 0.22 * 0.75 * 16.0 / 9.0));
    }

    #[test]
    fn overlay_stays_on_screen() {
        let mut o = overlay();
        o.x_percent = 100.0;
        o.y_percent = 100.0;
        let rect = overlay_frame(&o, 16.0 / 9.0).unwrap();
        assert!(close(rect.x + rect.width, 1.0) && close(rect.y + rect.height, 1.0));
        o.width_percent = 100.0;
        let rect = overlay_frame(&o, 1.0).unwrap();
        assert!(rect.height <= 1.0 && rect.width <= 1.0);
    }

    #[test]
    fn aspect_stretch_per_mode() {
        let size = [640, 480];
        let fit = |ratio: f32| HandCameraStretch { fit_ratio: ratio, scale: [1.0, 1.0] };
        assert_eq!(HandCameraAspect::Original.stretch(size), fit(1.0));
        // 4:3 の映像を 16:9 へ: 横が 4/3 倍。
        assert!(close(HandCameraAspect::Fixed(16.0 / 9.0).stretch(size).fit_ratio, 4.0 / 3.0));
        assert!(close(HandCameraAspect::Fixed(4.0 / 3.0).stretch(size).fit_ratio, 1.0));
        // 「自由」は横と縦を別々に持ち、収め方には足さない。
        let free = HandCameraAspect::Free { x: 1.5, y: 0.75 }.stretch(size);
        assert_eq!(free, HandCameraStretch { fit_ratio: 1.0, scale: [1.5, 0.75] });
        assert_eq!(free.placed_scale(0), [1.5, 0.75]);
        assert_eq!(free.placed_scale(1), [1.5, 0.75]);
        assert_eq!(fit(1.5).placed_scale(0), [1.5, 1.0]);
        assert_eq!(fit(1.5).placed_scale(1), [1.0, 1.0]);
        // 範囲外は丸める。大きさ不明・非数でも壊れない。
        let clamped = HandCameraAspect::Free { x: 9.0, y: 0.1 }.stretch(size);
        assert_eq!(clamped.scale, [2.0, 0.5]);
        assert_eq!(HandCameraAspect::Fixed(16.0 / 9.0).stretch([0, 0]), fit(1.0));
        assert_eq!(HandCameraAspect::Free { x: f32::NAN, y: 1.0 }.stretch(size), fit(1.0));
    }

    #[test]
    fn free_stretch_changes_overlay_width_and_height_separately() {
        let mut o = overlay();
        (o.x_percent, o.y_percent) = (40.0, 30.0);
        let base = overlay_frame(&o, 16.0 / 9.0).unwrap();
        for (x, y) in [(1.0, 1.0), (1.5, 1.0), (1.0, 1.5), (1.5, 1.5), (0.5, 1.0)] {
            o.view.aspect = HandCameraAspect::Free { x, y };
            let rect = overlay_frame(&o, 16.0 / 9.0).unwrap();
            assert!(close(rect.width, base.width * x), "{x} {y} {rect:?}");
            assert!(close(rect.height, base.height * y), "{x} {y} {rect:?}");
            // 中心は動かない。
            assert!(close(rect.x + rect.width / 2.0, base.x + base.width / 2.0), "{rect:?}");
            assert!(close(rect.y + rect.height / 2.0, base.y + base.height / 2.0), "{rect:?}");
        }
        // 広げても画面の外へは出さない。
        (o.x_percent, o.y_percent, o.width_percent) = (100.0, 0.0, 60.0);
        o.view.aspect = HandCameraAspect::Free { x: 2.0, y: 2.0 };
        let rect = overlay_frame(&o, 16.0 / 9.0).unwrap();
        assert!(close(rect.width, 1.0) && close(rect.height, 1.0), "{rect:?}");
        assert!(close(rect.x, 0.0) && close(rect.y, 0.0), "{rect:?}");
    }

    #[test]
    fn overlay_height_follows_the_stretched_aspect() {
        let mut o = overlay();
        o.view.aspect = HandCameraAspect::Fixed(16.0 / 9.0);
        let rect = overlay_frame(&o, 16.0 / 9.0).unwrap();
        assert!(close(rect.width, 0.22));
        assert!(close(rect.height, 0.22 * 9.0 / 16.0 * 16.0 / 9.0));
        // 縦だけ 2 倍に伸ばすと、高さも 2 倍。
        o.view.aspect = HandCameraAspect::Free { x: 1.0, y: 2.0 };
        let rect = overlay_frame(&o, 16.0 / 9.0).unwrap();
        assert!(close(rect.height, 0.22 * 0.75 * 16.0 / 9.0 * 2.0));
    }

    #[test]
    fn aspect_does_not_change_crop_zoom_or_flip() {
        // 伸縮は映像全体に一様にかかるので、映す範囲（uv）は変わらない。
        let plain =
            HandCameraView { zoom: 2.0, crop_x: 1.0, flip_horizontal: true, ..Default::default() };
        let stretched =
            HandCameraView { aspect: HandCameraAspect::Free { x: 2.0, y: 0.5 }, ..plain };
        assert_eq!(layout_in_frame(FRAME, &plain), layout_in_frame(FRAME, &stretched));
        let size = [640, 480];
        assert_eq!(
            skin_source_window([0, 0, 640, 480], size, &plain),
            skin_source_window([0, 0, 640, 480], size, &stretched)
        );
    }

    #[test]
    fn invisible_or_empty_overlay_draws_nothing() {
        let mut o = overlay();
        o.opacity = 0.0;
        assert!(overlay_command(&o, 1.6).is_none());
        let mut o = overlay();
        o.frame_size = [0, 0];
        assert!(overlay_command(&o, 1.6).is_none());
        assert!(overlay_command(&overlay(), 0.0).is_none());
        assert!(overlay_command(&overlay(), 1.6).is_some());
    }

    #[test]
    fn skin_crop_pixels_round_like_arena_oraja() {
        assert_eq!(skin_crop_pixels([0.0, 0.0, 1.0, 1.0], [640, 480]), [0, 0, 640, 480]);
        assert_eq!(skin_crop_pixels([0.25, 0.25, 0.5, 0.5], [640, 480]), [160, 120, 320, 240]);
        // 始点は切り捨て、終点は四捨五入。最低1画素。
        assert_eq!(skin_crop_pixels([0.3, 0.0, 0.0001, 1.0], [10, 10]), [3, 0, 1, 10]);
    }

    #[test]
    fn skin_window_zooms_around_the_crop_centre_and_stops_at_the_edges() {
        let size = [640, 480];
        let base = [0, 0, 640, 480];
        let view = HandCameraView::default();
        assert_eq!(skin_source_window(base, size, &view), [0, 0, 640, 480]);
        // 切り抜き位置 50 でスキンの位置、200% で幅・高さが半分で中央。
        let zoomed = HandCameraView { zoom: 2.0, ..view };
        assert_eq!(skin_source_window(base, size, &zoomed), [160, 120, 320, 240]);
        // 1あたり映像全体の1%。右端で止まる。
        let right = HandCameraView { zoom: 2.0, crop_x: 1.0, crop_y: 0.0, ..view };
        assert_eq!(skin_source_window(base, size, &right), [320, 0, 320, 240]);
        // 100% でもスキンの切り出しが小さければ動かせる（スキンの位置に加算）。
        let strip = [0, 192, 640, 96];
        let moved = HandCameraView { crop_y: 0.6, ..view };
        assert_eq!(skin_source_window(strip, size, &moved), [0, 240, 640, 96]);
        let top = HandCameraView { crop_y: 0.0, ..view };
        assert_eq!(skin_source_window(strip, size, &top), [0, 0, 640, 96]);
    }

    #[test]
    fn skin_window_moves_with_the_picture_when_flipped() {
        let size = [640, 480];
        let base = [0, 0, 640, 480];
        let view =
            HandCameraView { zoom: 2.0, crop_x: 1.0, crop_y: 0.5, ..HandCameraView::default() };
        // 反転すると、見た目の右＝元映像の左になる。
        let mirrored = HandCameraView { flip_horizontal: true, ..view };
        assert_eq!(skin_source_window(base, size, &mirrored)[0], 0);
        assert_eq!(skin_source_window(base, size, &view)[0], 320);
    }
}
