//! 編集画面の帯とグラフ。
//!
//! - 使う区間の帯: 音の多さ・ノーツ密度・小節線（8小節ごとに濃く）・ロングノーツを重ねて描く。
//!   左クリック（ドラッグ）で開始、右クリック（ドラッグ）で終了。
//! - 交代位置のグラフ: 前後2曲の重なりと音量カーブを重ね、ロングノーツの途中は選べない範囲として塗る。
//!
//! 位置と時刻の換算・範囲の丸めは描画から切り離し、自動テストする。

use std::sync::Arc;

use bmz_nonstop::{ChartOverview, MixTransition};

pub(super) const RANGE_BAR_HEIGHT: f32 = 96.0;
pub(super) const HANDOFF_GRAPH_HEIGHT: f32 = 120.0;

/// 横位置 `x` を、`0..=length_ms` の時刻へ。
pub(super) fn x_to_ms(x: f32, left: f32, width: f32, length_ms: i64) -> i64 {
    if width <= 0.0 || length_ms <= 0 {
        return 0;
    }
    let ratio = f64::from(((x - left) / width).clamp(0.0, 1.0));
    (ratio * length_ms as f64).round() as i64
}

/// 時刻 `ms` を、横位置へ。
pub(super) fn ms_to_x(ms: i64, left: f32, width: f32, length_ms: i64) -> f32 {
    if length_ms <= 0 {
        return left;
    }
    left + width * (ms as f64 / length_ms as f64).clamp(0.0, 1.0) as f32
}

/// 開始を動かすときの値。終了（開いていれば譜面の最後）より前に収める。
pub(super) fn clamp_in(wanted_ms: i64, out_ms: Option<i64>, length_ms: i64) -> i64 {
    let end = out_ms.unwrap_or(length_ms.max(1));
    wanted_ms.clamp(0, (end - 1).max(0))
}

/// 終了を動かすときの値。開始より後に収める。譜面の最後以降は「最後まで」（`None`）にする。
pub(super) fn clamp_out(wanted_ms: i64, in_ms: i64, length_ms: i64) -> Option<i64> {
    if wanted_ms >= length_ms {
        return None;
    }
    Some(wanted_ms.max(in_ms + 1))
}

/// 区切りを画素の列へ最大値でまとめる（広い帯でも、ノーツの多い所が潰れない）。
pub(super) fn pool_bins(bins: &[u32], columns: usize) -> Vec<u32> {
    if columns == 0 || bins.is_empty() {
        return Vec::new();
    }
    (0..columns)
        .map(|column| {
            let from = column * bins.len() / columns;
            let to = ((column + 1) * bins.len()).div_ceil(columns).max(from + 1).min(bins.len());
            bins[from.min(bins.len() - 1)..to].iter().copied().max().unwrap_or(0)
        })
        .collect()
}

/// 帯の操作の結果。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct RangeBarOutput {
    pub(super) set_in: Option<i64>,
    pub(super) set_out: Option<Option<i64>>,
    /// ドラッグが終わった（元に戻すの区切り）。
    pub(super) finished: bool,
}

struct Palette {
    background: egui::Color32,
    sound: egui::Color32,
    notes: egui::Color32,
    long_note: egui::Color32,
    bar: egui::Color32,
    strong_bar: egui::Color32,
    shade: egui::Color32,
    marker_in: egui::Color32,
    marker_out: egui::Color32,
}

fn palette(visuals: &egui::Visuals) -> Palette {
    let dark = visuals.dark_mode;
    Palette {
        background: visuals.extreme_bg_color,
        sound: if dark {
            egui::Color32::from_rgb(70, 95, 130)
        } else {
            egui::Color32::from_rgb(150, 175, 210)
        },
        notes: if dark {
            egui::Color32::from_rgb(110, 200, 150)
        } else {
            egui::Color32::from_rgb(30, 140, 90)
        },
        long_note: if dark {
            egui::Color32::from_rgb(240, 190, 90)
        } else {
            egui::Color32::from_rgb(190, 120, 20)
        },
        bar: visuals.widgets.noninteractive.bg_stroke.color.gamma_multiply(0.6),
        strong_bar: visuals.widgets.noninteractive.fg_stroke.color.gamma_multiply(0.75),
        shade: egui::Color32::from_black_alpha(110),
        marker_in: egui::Color32::from_rgb(90, 170, 255),
        marker_out: egui::Color32::from_rgb(255, 120, 100),
    }
}

/// 使う区間の帯。
pub(super) fn range_bar(
    ui: &mut egui::Ui,
    overview: &ChartOverview,
    in_ms: i64,
    out_ms: Option<i64>,
    snap: bool,
) -> RangeBarOutput {
    let width = ui.available_width().max(120.0);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, RANGE_BAR_HEIGHT), egui::Sense::click_and_drag());
    let length = overview.length_ms.max(1);
    let colors = palette(ui.visuals());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, colors.background);

    let columns = rect.width().floor().max(1.0) as usize;
    let sound = pool_bins(&overview.sound_bins, columns);
    let notes = pool_bins(&overview.note_bins, columns);
    let max_sound = overview.max_sound_bin().max(1) as f32;
    let max_notes = overview.max_note_bin().max(1) as f32;
    let top_height = rect.height() * 0.45;
    let bottom_top = rect.top() + top_height + 2.0;
    let bottom_height = rect.height() - top_height - 10.0;
    for (column, value) in sound.iter().enumerate() {
        let x = rect.left() + column as f32;
        let h = top_height * (*value as f32 / max_sound);
        painter.line_segment(
            [egui::pos2(x, rect.top() + top_height), egui::pos2(x, rect.top() + top_height - h)],
            egui::Stroke::new(1.0_f32, colors.sound),
        );
    }
    for (column, value) in notes.iter().enumerate() {
        let x = rect.left() + column as f32;
        let h = bottom_height * (*value as f32 / max_notes);
        painter.line_segment(
            [
                egui::pos2(x, bottom_top + bottom_height),
                egui::pos2(x, bottom_top + bottom_height - h),
            ],
            egui::Stroke::new(1.0_f32, colors.notes),
        );
    }
    for bar in &overview.bars {
        let x = ms_to_x(bar.ms, rect.left(), rect.width(), length);
        let (color, from) = if bar.strong {
            (colors.strong_bar, rect.top())
        } else {
            (colors.bar, rect.bottom() - 8.0)
        };
        painter.line_segment(
            [egui::pos2(x, from), egui::pos2(x, rect.bottom())],
            egui::Stroke::new(1.0_f32, color),
        );
    }
    for span in &overview.long_notes {
        let a = ms_to_x(span.start_ms, rect.left(), rect.width(), length);
        let b = ms_to_x(span.end_ms, rect.left(), rect.width(), length).max(a + 1.0);
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(a, rect.bottom() - 6.0),
                egui::pos2(b, rect.bottom() - 2.0),
            ),
            1.0,
            colors.long_note,
        );
    }

    let in_x = ms_to_x(in_ms, rect.left(), rect.width(), length);
    let out_x = ms_to_x(out_ms.unwrap_or(length), rect.left(), rect.width(), length);
    painter.rect_filled(
        egui::Rect::from_min_max(rect.left_top(), egui::pos2(in_x, rect.bottom())),
        0.0,
        colors.shade,
    );
    painter.rect_filled(
        egui::Rect::from_min_max(egui::pos2(out_x, rect.top()), rect.right_bottom()),
        0.0,
        colors.shade,
    );
    painter.line_segment(
        [egui::pos2(in_x, rect.top()), egui::pos2(in_x, rect.bottom())],
        egui::Stroke::new(2.0_f32, colors.marker_in),
    );
    painter.line_segment(
        [egui::pos2(out_x, rect.top()), egui::pos2(out_x, rect.bottom())],
        egui::Stroke::new(2.0_f32, colors.marker_out),
    );

    let mut output = RangeBarOutput::default();
    let position = response.interact_pointer_pos().or_else(|| response.hover_pos());
    if let Some(pos) = position {
        let at = overview.snapped(x_to_ms(pos.x, rect.left(), rect.width(), length), snap);
        let primary = response.clicked_by(egui::PointerButton::Primary)
            || response.dragged_by(egui::PointerButton::Primary);
        let secondary = response.clicked_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Secondary);
        if primary {
            output.set_in = Some(clamp_in(at, out_ms, length));
        } else if secondary {
            output.set_out = Some(clamp_out(at, in_ms, length));
        }
        if response.hovered() {
            let x = ms_to_x(at, rect.left(), rect.width(), length);
            painter.line_segment(
                [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                egui::Stroke::new(1.0_f32, ui.visuals().text_color().gamma_multiply(0.5)),
            );
        }
    }
    output.finished = response.drag_stopped();
    output
}

/// 交代位置のグラフ。クリック（ドラッグ）で選んだ位置を返す（重なりの先頭からの ms）。
///
/// `prev_offset_ms` / `next_offset_ms` は、重なりの先頭の時刻から各曲の譜面時刻への換算
/// （`譜面時刻 = 重なりの先頭からの時刻 + offset`）。
pub(super) fn handoff_graph(
    ui: &mut egui::Ui,
    prev: Option<&Arc<ChartOverview>>,
    next: Option<&Arc<ChartOverview>>,
    prev_offset_ms: i64,
    next_offset_ms: i64,
    transition: &MixTransition,
    blocked: &[(i64, i64)],
) -> Option<i64> {
    let overlap = transition.overlap_ms.max(1);
    let width = ui.available_width().max(120.0);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, HANDOFF_GRAPH_HEIGHT),
        egui::Sense::click_and_drag(),
    );
    let colors = palette(ui.visuals());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, colors.background);
    let half = rect.height() / 2.0;

    let density =
        |overview: Option<&Arc<ChartOverview>>, offset: i64, top: f32, color: egui::Color32| {
            let Some(overview) = overview else {
                return;
            };
            let columns = rect.width().floor().max(1.0) as usize;
            let max = overview.max_note_bin().max(1) as f32;
            for column in 0..columns {
                let ms = (column as i64 * overlap) / columns as i64 + offset;
                let index = (ms.max(0) / overview.bin_ms) as usize;
                let value = overview.note_bins.get(index).copied().unwrap_or(0);
                if value == 0 || ms < 0 {
                    continue;
                }
                let x = rect.left() + column as f32;
                let h = (half - 4.0) * (value as f32 / max);
                painter.line_segment(
                    [egui::pos2(x, top + half - 2.0), egui::pos2(x, top + half - 2.0 - h)],
                    egui::Stroke::new(1.0_f32, color),
                );
            }
        };
    density(prev, prev_offset_ms, rect.top(), colors.sound);
    density(next, next_offset_ms, rect.top() + half, colors.notes);

    // 音量カーブ（前の曲は下がり、次の曲は上がる）
    let curve = |outgoing: bool, color: egui::Color32| {
        let steps = 48;
        let points: Vec<egui::Pos2> = (0..=steps)
            .map(|step| {
                let t = f64::from(step) / f64::from(steps);
                let gain = if outgoing { transition.outgoing(t) } else { transition.incoming(t) };
                egui::pos2(
                    rect.left() + rect.width() * t as f32,
                    rect.bottom() - 4.0 - (rect.height() - 8.0) * gain as f32,
                )
            })
            .collect();
        painter.add(egui::Shape::line(points, egui::Stroke::new(1.5_f32, color)));
    };
    curve(true, colors.marker_out);
    curve(false, colors.marker_in);

    // 選べない範囲
    for (from, to) in blocked {
        let a = ms_to_x(*from, rect.left(), rect.width(), overlap);
        let b = ms_to_x(*to + 1, rect.left(), rect.width(), overlap).max(a + 1.0);
        painter.rect_filled(
            egui::Rect::from_min_max(egui::pos2(a, rect.top()), egui::pos2(b, rect.bottom())),
            0.0,
            egui::Color32::from_rgba_unmultiplied(220, 60, 60, 90),
        );
    }
    // 交代位置
    let handoff = transition.handoff_ms.clamp(0, overlap);
    let x = ms_to_x(handoff, rect.left(), rect.width(), overlap);
    painter.line_segment(
        [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
        egui::Stroke::new(2.0_f32, colors.long_note),
    );

    let pos = response.interact_pointer_pos()?;
    if !(response.clicked_by(egui::PointerButton::Primary)
        || response.dragged_by(egui::PointerButton::Primary))
    {
        return None;
    }
    let wanted = x_to_ms(pos.x, rect.left(), rect.width(), overlap);
    // ロングノーツの途中は選べない
    if blocked.iter().any(|(a, b)| (*a..=*b).contains(&wanted)) {
        return None;
    }
    Some(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x_and_time_convert_both_ways_and_clamp_to_the_bar() {
        assert_eq!(x_to_ms(100.0, 100.0, 400.0, 60_000), 0);
        assert_eq!(x_to_ms(300.0, 100.0, 400.0, 60_000), 30_000);
        assert_eq!(x_to_ms(9_999.0, 100.0, 400.0, 60_000), 60_000);
        assert_eq!(x_to_ms(-5.0, 100.0, 400.0, 60_000), 0);
        assert_eq!(x_to_ms(300.0, 100.0, 0.0, 60_000), 0);
        assert_eq!(x_to_ms(300.0, 100.0, 400.0, 0), 0);
        assert!((ms_to_x(30_000, 100.0, 400.0, 60_000) - 300.0).abs() < 1e-3);
        assert_eq!(ms_to_x(90_000, 100.0, 400.0, 60_000), 500.0);
        assert_eq!(ms_to_x(10, 100.0, 400.0, 0), 100.0);
    }

    #[test]
    fn the_start_stays_before_the_end_and_the_end_after_the_start() {
        assert_eq!(clamp_in(5_000, Some(10_000), 60_000), 5_000);
        assert_eq!(clamp_in(20_000, Some(10_000), 60_000), 9_999);
        assert_eq!(clamp_in(70_000, None, 60_000), 59_999);
        assert_eq!(clamp_in(-5, None, 60_000), 0);
        assert_eq!(clamp_in(5, Some(0), 60_000), 0);

        assert_eq!(clamp_out(30_000, 10_000, 60_000), Some(30_000));
        assert_eq!(clamp_out(5_000, 10_000, 60_000), Some(10_001));
        assert_eq!(clamp_out(60_000, 10_000, 60_000), None, "the very end means 'to the end'");
        assert_eq!(clamp_out(99_000, 10_000, 60_000), None);
    }

    #[test]
    fn pooling_keeps_the_peaks_when_shrinking_and_covers_every_column_when_stretching() {
        assert_eq!(pool_bins(&[1, 9, 2, 3], 2), vec![9, 3]);
        assert_eq!(pool_bins(&[1, 9, 2, 3], 4), vec![1, 9, 2, 3]);
        assert_eq!(pool_bins(&[4, 8], 4), vec![4, 4, 8, 8]);
        assert_eq!(pool_bins(&[7], 3), vec![7, 7, 7]);
        assert!(pool_bins(&[], 3).is_empty());
        assert!(pool_bins(&[1], 0).is_empty());
        let wide: Vec<u32> = (0..1000).collect();
        let pooled = pool_bins(&wide, 7);
        assert_eq!(pooled.len(), 7);
        assert_eq!(*pooled.last().unwrap(), 999);
        assert!(pooled.windows(2).all(|w| w[0] <= w[1]));
    }
}
