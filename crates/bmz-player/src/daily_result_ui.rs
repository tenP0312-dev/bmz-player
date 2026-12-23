//! 終了時に出す「今日のリザルト」の egui 表示（Issue #319）。
//!
//! 画面全体を塗ってから描くので、下の選曲画面などは写らない。
//! 高さ 720 の仮の座標で組み、画面の大きさに合わせて拡大する。横幅は 4:3（960）から
//! 16:9（1280）まで画面に合わせ、それより外は余白にする。
//! 操作はアプリ側が行い、ここでは表示とマウスの報告だけをする。

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, Context, FontId, Pos2, Rect, Sense, Vec2};

/// 1フレーム分の表示内容。文言は呼び出し側で翻訳済み。
#[derive(Debug, Clone, PartialEq)]
pub struct DailyResultPanel {
    pub title: String,
    pub date: String,
    pub player: String,
    /// 上の欄の見出しと値（プレイ回数など4つ）。
    pub totals: Vec<(String, String)>,
    pub list_heading: String,
    pub rows: Vec<DailyResultRow>,
    /// 「ほか○曲」。
    pub more: Option<String>,
    /// 右の欄。
    pub bests: Vec<DailyResultBest>,
    /// 判定の名前と数（PGREAT〜POOR の順）。
    pub judges: Vec<(&'static str, u64)>,
    pub fast: u64,
    pub slow: u64,
    /// 保存を待つ間は `None`。画像に選択肢・カーソル・案内を写さない。
    pub choices: Option<DailyResultChoices>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DailyResultRow {
    pub title: String,
    /// 難易度と判定方式。
    pub detail: String,
    /// ランプの更新（`HARD → EX-HARD`）や `NEW`。
    pub lamp: Option<(String, Color32)>,
    /// スコアの伸び（`+45`）やスコア率。
    pub score: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DailyResultBest {
    pub heading: String,
    pub value: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DailyResultChoices {
    pub labels: [String; 2],
    pub cursor: usize,
    pub hint: String,
    /// 画像を保存できなかった理由。
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DailyResultUiOutput {
    pub hovered: Option<usize>,
    pub clicked: Option<usize>,
}

const HEIGHT: f32 = 720.0;
const MIN_WIDTH: f32 = 960.0;
const MAX_WIDTH: f32 = 1280.0;
const MARGIN: f32 = 24.0;
const BEST_WIDTH: f32 = 290.0;
const ROW_HEIGHT: f32 = 46.0;
const ROW_GAP: f32 = 3.0;
const ACCENT: Color32 = Color32::from_rgb(255, 214, 92);
const BACKGROUND: Color32 = Color32::from_rgb(10, 13, 24);
const CARD: Color32 = Color32::from_rgb(22, 28, 48);
const WEAK: Color32 = Color32::from_gray(160);

/// 仮の座標を画面へ移して描く。
struct Canvas<'a> {
    painter: &'a egui::Painter,
    origin: Pos2,
    scale: f32,
}

impl Canvas<'_> {
    fn rect(&self, x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_min_size(
            self.origin + Vec2::new(x, y) * self.scale,
            Vec2::new(width, height) * self.scale,
        )
    }

    fn fill(&self, rect: Rect, color: Color32) {
        self.painter.rect_filled(rect, 6.0 * self.scale, color);
    }

    /// 幅に入らない文字は末尾を省略して1行で描く。`align` は (x, y) を基準にした寄せ方。
    fn text(
        &self,
        x: f32,
        y: f32,
        align: Align2,
        size: f32,
        width: f32,
        color: Color32,
        text: &str,
    ) -> f32 {
        let mut job = LayoutJob::default();
        job.append(
            // 曲名の改行やタブは1行の空白にする。
            &text.replace(['\n', '\r', '\t'], " "),
            0.0,
            TextFormat {
                font_id: FontId::proportional(size * self.scale),
                color,
                ..Default::default()
            },
        );
        job.wrap = TextWrapping {
            max_width: width.max(0.0) * self.scale,
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        let galley = self.painter.layout_job(job);
        let size = galley.size();
        let anchor = self.origin + Vec2::new(x, y) * self.scale;
        let rect = align.anchor_size(anchor, size);
        self.painter.galley(rect.min, galley, color);
        size.x / self.scale
    }
}

pub fn build_daily_result(ctx: &Context, panel: &DailyResultPanel) -> DailyResultUiOutput {
    let mut output = DailyResultUiOutput::default();
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::new("bmz_daily_result"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.set_min_size(screen.size());
            ui.painter().rect_filled(screen, 0.0, BACKGROUND);
            let width =
                (HEIGHT * screen.width() / screen.height().max(1.0)).clamp(MIN_WIDTH, MAX_WIDTH);
            let scale = (screen.width() / width).min(screen.height() / HEIGHT);
            let origin = screen.center() - Vec2::new(width, HEIGHT) * scale / 2.0;
            let painter = ui.painter().clone();
            let canvas = Canvas { painter: &painter, origin, scale };
            draw_header(&canvas, width, panel);
            draw_list(&canvas, width, panel);
            draw_bests(&canvas, width, panel);
            draw_judges(&canvas, width, panel);
            if let Some(choices) = &panel.choices {
                draw_choices(ui, &canvas, width, choices, &mut output);
            }
        });
    output
}

fn draw_header(canvas: &Canvas<'_>, width: f32, panel: &DailyResultPanel) {
    let title =
        canvas.text(MARGIN, 36.0, Align2::LEFT_CENTER, 34.0, width * 0.45, ACCENT, &panel.title);
    let date = canvas.text(
        MARGIN + title + 18.0,
        40.0,
        Align2::LEFT_CENTER,
        20.0,
        160.0,
        Color32::WHITE,
        &panel.date,
    );
    canvas.text(
        width - MARGIN,
        38.0,
        Align2::RIGHT_CENTER,
        24.0,
        width - MARGIN * 2.0 - title - date - 60.0,
        Color32::WHITE,
        &panel.player,
    );
    let count = panel.totals.len().max(1) as f32;
    let cell = (width - MARGIN * 2.0 - 12.0 * (count - 1.0)) / count;
    for (index, (label, value)) in panel.totals.iter().enumerate() {
        let x = MARGIN + index as f32 * (cell + 12.0);
        canvas.fill(canvas.rect(x, 68.0, cell, 60.0), CARD);
        canvas.text(x + 14.0, 82.0, Align2::LEFT_CENTER, 14.0, cell - 28.0, WEAK, label);
        canvas.text(
            x + cell - 14.0,
            108.0,
            Align2::RIGHT_CENTER,
            28.0,
            cell - 28.0,
            Color32::WHITE,
            value,
        );
    }
}

fn draw_list(canvas: &Canvas<'_>, width: f32, panel: &DailyResultPanel) {
    let list = width - MARGIN * 2.0 - BEST_WIDTH - 16.0;
    canvas.text(MARGIN, 152.0, Align2::LEFT_CENTER, 22.0, list, ACCENT, &panel.list_heading);
    for (index, row) in panel.rows.iter().enumerate() {
        let y = 170.0 + index as f32 * (ROW_HEIGHT + ROW_GAP);
        canvas.fill(canvas.rect(MARGIN, y, list, ROW_HEIGHT), CARD);
        // 伸びは右側に先に描き、残った幅を曲名に使う。
        let right = MARGIN + list - 12.0;
        let both = row.lamp.is_some() && row.score.is_some();
        let mut gain = 0.0_f32;
        if let Some((lamp, color)) = &row.lamp {
            let lamp_y = if both { y + 14.0 } else { y + ROW_HEIGHT / 2.0 };
            gain = gain.max(canvas.text(
                right,
                lamp_y,
                Align2::RIGHT_CENTER,
                17.0,
                260.0,
                *color,
                lamp,
            ));
        }
        if let Some(score) = &row.score {
            let score_y = if both { y + 34.0 } else { y + ROW_HEIGHT / 2.0 };
            let size = if both { 17.0 } else { 22.0 };
            gain = gain.max(canvas.text(
                right,
                score_y,
                Align2::RIGHT_CENTER,
                size,
                260.0,
                ACCENT,
                score,
            ));
        }
        let text_width = list - gain - 40.0;
        canvas.text(
            MARGIN + 12.0,
            y + 15.0,
            Align2::LEFT_CENTER,
            20.0,
            text_width,
            Color32::WHITE,
            &row.title,
        );
        canvas.text(
            MARGIN + 12.0,
            y + 35.0,
            Align2::LEFT_CENTER,
            13.0,
            text_width,
            WEAK,
            &row.detail,
        );
    }
    if let Some(more) = &panel.more {
        let y = 170.0 + panel.rows.len() as f32 * (ROW_HEIGHT + ROW_GAP) + 10.0;
        canvas.text(MARGIN + list - 12.0, y, Align2::RIGHT_CENTER, 15.0, list, WEAK, more);
    }
}

fn draw_bests(canvas: &Canvas<'_>, width: f32, panel: &DailyResultPanel) {
    let x = width - MARGIN - BEST_WIDTH;
    for (index, best) in panel.bests.iter().enumerate() {
        let y = 170.0 + index as f32 * 138.0;
        canvas.fill(canvas.rect(x, y, BEST_WIDTH, 126.0), CARD);
        let inner = BEST_WIDTH - 28.0;
        canvas.text(x + 14.0, y + 20.0, Align2::LEFT_CENTER, 15.0, inner, WEAK, &best.heading);
        canvas.text(
            x + 14.0,
            y + 60.0,
            Align2::LEFT_CENTER,
            36.0,
            inner,
            Color32::WHITE,
            &best.value,
        );
        canvas.text(
            x + 14.0,
            y + 103.0,
            Align2::LEFT_CENTER,
            16.0,
            inner,
            Color32::from_gray(210),
            &best.title,
        );
    }
}

fn draw_judges(canvas: &Canvas<'_>, width: f32, panel: &DailyResultPanel) {
    const COLORS: [Color32; 5] = [
        Color32::from_rgb(140, 225, 255),
        Color32::from_rgb(255, 214, 92),
        Color32::from_rgb(150, 230, 130),
        Color32::from_rgb(255, 150, 90),
        Color32::from_rgb(255, 100, 120),
    ];
    let full = width - MARGIN * 2.0;
    let count = panel.judges.len().max(1) as f32;
    let cell = (full - 8.0 * (count - 1.0)) / count;
    for (index, (label, value)) in panel.judges.iter().enumerate() {
        let x = MARGIN + index as f32 * (cell + 8.0);
        canvas.fill(canvas.rect(x, 590.0, cell, 42.0), CARD);
        let color = COLORS[index % COLORS.len()];
        canvas.text(x + 10.0, 611.0, Align2::LEFT_CENTER, 15.0, cell * 0.5, color, label);
        canvas.text(
            x + cell - 10.0,
            611.0,
            Align2::RIGHT_CENTER,
            20.0,
            cell * 0.5,
            Color32::WHITE,
            &value.to_string(),
        );
    }
    let total = panel.fast + panel.slow;
    let percent = |value: u64| if total == 0 { 0.0 } else { value as f32 * 100.0 / total as f32 };
    let fast = format!("FAST {:.1}%", percent(panel.fast));
    let slow = format!("SLOW {:.1}%", percent(panel.slow));
    let fast_color = Color32::from_rgb(90, 170, 255);
    let slow_color = Color32::from_rgb(255, 110, 110);
    canvas.text(MARGIN, 647.0, Align2::LEFT_CENTER, 16.0, 130.0, fast_color, &fast);
    canvas.text(width - MARGIN, 647.0, Align2::RIGHT_CENTER, 16.0, 130.0, slow_color, &slow);
    let (bar_x, bar) = (MARGIN + 140.0, full - 280.0);
    canvas.fill(canvas.rect(bar_x, 642.0, bar, 10.0), CARD);
    if total > 0 {
        let split = bar * panel.fast as f32 / total as f32;
        canvas.painter.rect_filled(canvas.rect(bar_x, 642.0, split, 10.0), 0.0, fast_color);
        canvas.painter.rect_filled(
            canvas.rect(bar_x + split, 642.0, bar - split, 10.0),
            0.0,
            slow_color,
        );
    }
}

fn draw_choices(
    ui: &mut egui::Ui,
    canvas: &Canvas<'_>,
    width: f32,
    choices: &DailyResultChoices,
    output: &mut DailyResultUiOutput,
) {
    if let Some(error) = &choices.error {
        canvas.text(
            width / 2.0,
            664.0,
            Align2::CENTER_CENTER,
            14.0,
            width - MARGIN * 2.0,
            Color32::from_rgb(255, 150, 120),
            error,
        );
    }
    let button = 320.0;
    for (index, label) in choices.labels.iter().enumerate() {
        let x = width / 2.0 - button - 8.0 + index as f32 * (button + 16.0);
        let rect = canvas.rect(x, 674.0, button, 30.0);
        let response = ui.allocate_rect(rect, Sense::click());
        if response.hovered() && ui.input(|input| input.pointer.delta() != Vec2::ZERO) {
            output.hovered = Some(index);
        }
        if response.clicked() {
            output.clicked = Some(index);
        }
        let selected = index == choices.cursor;
        canvas.fill(rect, if selected { Color32::from_rgb(70, 60, 34) } else { CARD });
        if selected {
            canvas.painter.rect_stroke(
                rect,
                6.0 * canvas.scale,
                egui::Stroke::new(2.0 * canvas.scale, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        let color = if selected { ACCENT } else { Color32::WHITE };
        let marker = if selected { "▶ " } else { "" };
        canvas.text(
            x + button / 2.0,
            689.0,
            Align2::CENTER_CENTER,
            18.0,
            button - 16.0,
            color,
            &format!("{marker}{label}"),
        );
    }
    canvas.text(
        width / 2.0,
        712.0,
        Align2::CENTER_CENTER,
        12.0,
        width - MARGIN * 2.0,
        WEAK,
        &choices.hint,
    );
}
