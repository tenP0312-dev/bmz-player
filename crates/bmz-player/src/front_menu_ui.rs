//! タイトル・モード選択の egui 表示。
//!
//! スキンを使わない最小の画面で、背景は renderer が塗る（`AppSceneSnapshot::Front`）。
//! キーボード・コントローラーの操作はアプリ側が行い、ここでは表示と、マウスのクリック・ホバーの報告だけをする。

use egui::{Align2, Color32, Context, FontId, Pos2, Rect, RichText, Sense, Vec2};

/// 1フレーム分の表示内容。文言は呼び出し側で翻訳済み。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontMenuPanel {
    /// true ならモード選択、false ならタイトル。
    pub mode_select: bool,
    pub version: String,
    /// タイトルの「ボタンを押してください」。
    pub press_any: String,
    /// モード選択の見出し。
    pub heading: String,
    pub items: Vec<FrontMenuPanelItem>,
    pub cursor: usize,
    /// 操作の案内。
    pub hint: String,
    /// 直前の操作で入れなかった理由（アリーナにログインしていない等）。
    pub notice: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontMenuPanelItem {
    pub label: String,
    pub description: String,
    /// false なら選べない（「準備中」など）。
    pub available: bool,
    /// 選べないときに右へ出す理由。
    pub status: Option<String>,
}

/// マウス操作の結果。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrontMenuUiOutput {
    /// タイトル画面のクリック。
    pub title_clicked: bool,
    pub clicked: Option<usize>,
    pub hovered: Option<usize>,
}

const ROW_WIDTH: f32 = 620.0;
const ROW_HEIGHT: f32 = 68.0;
const ROW_GAP: f32 = 8.0;
const ACCENT: Color32 = Color32::from_rgb(255, 214, 92);

pub fn build_front_menu_panel(ctx: &Context, panel: &FrontMenuPanel) -> FrontMenuUiOutput {
    let mut output = FrontMenuUiOutput::default();
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::new("bmz_front_menu"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.set_min_size(screen.size());
            if panel.mode_select {
                build_mode_select(ui, screen, panel, &mut output);
            } else {
                build_title(ui, screen, panel, &mut output);
            }
        });
    output
}

fn build_title(
    ui: &mut egui::Ui,
    screen: Rect,
    panel: &FrontMenuPanel,
    out: &mut FrontMenuUiOutput,
) {
    let response = ui.allocate_rect(screen, Sense::click());
    out.title_clicked = response.clicked();
    let painter = ui.painter();
    let center = screen.center();
    painter.text(
        Pos2::new(center.x, center.y - 40.0),
        Align2::CENTER_CENTER,
        "BMZ Player",
        FontId::proportional(78.0),
        Color32::WHITE,
    );
    painter.text(
        Pos2::new(center.x, center.y + 20.0),
        Align2::CENTER_CENTER,
        &panel.version,
        FontId::proportional(18.0),
        Color32::from_gray(170),
    );
    // 「ボタンを押してください」はゆっくり点滅させる。
    let time = ui.input(|input| input.time);
    let alpha = (0.55 + 0.45 * (time * 2.4).sin()) as f32;
    painter.text(
        Pos2::new(center.x, screen.bottom() - screen.height() * 0.2),
        Align2::CENTER_CENTER,
        &panel.press_any,
        FontId::proportional(26.0),
        Color32::WHITE.gamma_multiply(alpha),
    );
    ui.ctx().request_repaint();
}

fn build_mode_select(
    ui: &mut egui::Ui,
    screen: Rect,
    panel: &FrontMenuPanel,
    out: &mut FrontMenuUiOutput,
) {
    let count = panel.items.len() as f32;
    let list_height = count * ROW_HEIGHT + (count - 1.0).max(0.0) * ROW_GAP;
    let total_height = 70.0 + list_height + 50.0;
    let top = (screen.center().y - total_height / 2.0).max(screen.top() + 8.0);
    let left = screen.center().x - ROW_WIDTH / 2.0;

    ui.painter().text(
        Pos2::new(screen.center().x, top + 20.0),
        Align2::CENTER_CENTER,
        &panel.heading,
        FontId::proportional(34.0),
        Color32::WHITE,
    );
    for (index, item) in panel.items.iter().enumerate() {
        let y = top + 70.0 + index as f32 * (ROW_HEIGHT + ROW_GAP);
        let rect = Rect::from_min_size(Pos2::new(left, y), Vec2::new(ROW_WIDTH, ROW_HEIGHT));
        let sense = if item.available { Sense::click() } else { Sense::hover() };
        let response = ui.allocate_rect(rect, sense);
        if item.available {
            if response.hovered() && ui.input(|input| input.pointer.delta() != Vec2::ZERO) {
                out.hovered = Some(index);
            }
            if response.clicked() {
                out.clicked = Some(index);
            }
        }
        let selected = item.available && index == panel.cursor;
        let painter = ui.painter();
        let (fill, label_color, desc_color) = if selected {
            (Color32::from_rgba_unmultiplied(255, 214, 92, 40), ACCENT, Color32::from_gray(210))
        } else if item.available {
            (
                Color32::from_rgba_unmultiplied(20, 26, 44, 220),
                Color32::WHITE,
                Color32::from_gray(150),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(20, 26, 44, 120),
                Color32::from_gray(100),
                Color32::from_gray(90),
            )
        };
        painter.rect_filled(rect, 8.0, fill);
        if selected {
            painter.rect_stroke(
                rect,
                8.0,
                egui::Stroke::new(2.0_f32, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        let marker = if selected { "▶" } else { "" };
        painter.text(
            Pos2::new(rect.left() + 18.0, rect.top() + 10.0),
            Align2::LEFT_TOP,
            format!("{marker} {}", item.label).trim_start(),
            FontId::proportional(26.0),
            label_color,
        );
        painter.text(
            Pos2::new(rect.left() + 38.0, rect.top() + 42.0),
            Align2::LEFT_TOP,
            &item.description,
            FontId::proportional(15.0),
            desc_color,
        );
        if let Some(status) = item.status.as_deref() {
            painter.text(
                Pos2::new(rect.right() - 18.0, rect.center().y),
                Align2::RIGHT_CENTER,
                status,
                FontId::proportional(17.0),
                Color32::from_gray(130),
            );
        }
    }
    if let Some(notice) = panel.notice.as_deref() {
        ui.painter().text(
            Pos2::new(screen.center().x, top + 70.0 + list_height + 58.0),
            Align2::CENTER_CENTER,
            notice,
            FontId::proportional(16.0),
            Color32::from_rgb(255, 150, 120),
        );
    }
    ui.painter().text(
        Pos2::new(screen.center().x, top + 70.0 + list_height + 34.0),
        Align2::CENTER_CENTER,
        RichText::new(&panel.hint).text(),
        FontId::proportional(14.0),
        Color32::from_gray(140),
    );
}

/// プラグインモードで遊んでいる間、選曲画面の隅に出す小さな表示。
pub fn build_plugin_mode_badge(ctx: &Context, text: &str) {
    egui::Area::new(egui::Id::new("bmz_plugin_mode_badge"))
        .order(egui::Order::Foreground)
        .anchor(Align2::RIGHT_TOP, Vec2::new(-12.0, 10.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(20, 26, 44, 210))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.label(RichText::new(text).color(ACCENT).size(15.0));
                });
        });
}

/// モード選択で偶数鍵を長押ししている間の進み具合。押し切るとBMZ Playerを終了する。
#[derive(Debug, Clone, PartialEq)]
pub struct FrontExitHoldPanel {
    /// 0.0〜1.0。
    pub progress: f32,
    pub label: String,
}

pub fn build_front_exit_hold(ctx: &Context, panel: &FrontExitHoldPanel) {
    egui::Area::new(egui::Id::new("bmz_front_exit_hold"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -40.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(20, 26, 44, 230))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(16, 10))
                .show(ui, |ui| {
                    ui.set_min_width(320.0);
                    ui.label(RichText::new(&panel.label).color(ACCENT).size(16.0));
                    ui.add(
                        egui::ProgressBar::new(panel.progress.clamp(0.0, 1.0))
                            .desired_height(10.0)
                            .fill(ACCENT),
                    );
                });
        });
    ctx.request_repaint();
}
