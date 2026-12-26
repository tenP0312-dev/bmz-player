//! 鍵盤の絵。鍵盤・皿の上下・START / SELECT を選べ、押しているボタンは光る。

use super::*;
use crate::config::key_config::{is_scratch_lane, lane_entries_for_key_mode};
use crate::config::profile_config::LaneConfig;

pub(super) const HELD_COLOR: egui::Color32 = egui::Color32::from_rgb(230, 120, 20);

const WHITE_KEY: egui::Color32 = egui::Color32::from_rgb(214, 218, 224);
const BLACK_KEY: egui::Color32 = egui::Color32::from_rgb(52, 84, 150);
const PIANO_BLACK_KEY: egui::Color32 = egui::Color32::from_rgb(30, 32, 38);
const DISC: egui::Color32 = egui::Color32::from_rgb(92, 96, 106);
const SYSTEM_KEY: egui::Color32 = egui::Color32::from_rgb(120, 60, 60);

/// 1単位の大きさ (px) の上限と、左右を並べるのをやめる下限。
const MAX_UNIT: f32 = 44.0;
const MIN_SIDE_BY_SIDE_UNIT: f32 = 28.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Shape {
    Key(egui::Color32),
    /// 皿の上半分 / 下半分。
    DiscTop,
    DiscBottom,
}

/// 単位座標の1部品。
#[derive(Debug, Clone)]
struct Part {
    button: KeyButton,
    rect: egui::Rect,
    shape: Shape,
    caption: String,
}

fn part(button: KeyButton, x: f32, y: f32, w: f32, h: f32, shape: Shape, caption: &str) -> Part {
    Part {
        button,
        rect: egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h)),
        shape,
        caption: caption.to_string(),
    }
}

/// 皿（またはホイール）の上下2つ。
fn disc(up: KeyButton, down: KeyButton, x: f32, y: f32, size: f32, label: &str) -> [Part; 2] {
    let half = size / 2.0;
    [
        part(up, x, y, size, half, Shape::DiscTop, &format!("{label}▲")),
        part(down, x, y + half, size, half, Shape::DiscBottom, &format!("{label}▼")),
    ]
}

/// 片側の部品と幅。
fn side_parts(key_mode: KeyMode, second_player: bool) -> (Vec<Part>, f32) {
    let lanes: Vec<LaneConfig> = lane_entries_for_key_mode(key_mode)
        .into_iter()
        .filter(|&lane| {
            key_mode.is_double() && key_mode.is_second_player(lane) == second_player
                || !key_mode.is_double()
        })
        .collect();
    if key_mode.is_keyboard() { piano_parts(&lanes) } else { arcade_parts(&lanes, second_player) }
}

/// BMS の鍵盤。奇数番が手前の白鍵、偶数番が奥の黒鍵。皿は 1P が左、2P が右。
fn arcade_parts(lanes: &[LaneConfig], second_player: bool) -> (Vec<Part>, f32) {
    let scratch = lanes.iter().copied().find(|&lane| is_scratch_lane(lane));
    let keys: Vec<LaneConfig> =
        lanes.iter().copied().filter(|&lane| !is_scratch_lane(lane)).collect();
    let keys_width = (keys.len().saturating_sub(1)) as f32 * 0.66 + 1.24;
    let disc_size = 2.4;
    let keys_x = if scratch.is_some() && !second_player { disc_size + 0.3 } else { 0.0 };

    let mut parts = Vec::new();
    for (index, &lane) in keys.iter().enumerate() {
        let front = index % 2 == 0;
        parts.push(part(
            KeyButton::Key(lane),
            keys_x + index as f32 * 0.66,
            if front { 1.55 } else { 0.0 },
            1.24,
            1.45,
            Shape::Key(if front { WHITE_KEY } else { BLACK_KEY }),
            &(index + 1).to_string(),
        ));
    }
    let mut width = keys_width;
    if let Some(lane) = scratch {
        let x = if second_player { keys_width + 0.3 } else { 0.0 };
        parts.extend(disc(
            KeyButton::Scratch(lane, ScratchDirection::Up),
            KeyButton::Scratch(lane, ScratchDirection::Down),
            x,
            0.3,
            disc_size,
            "",
        ));
        width += disc_size + 0.3;
    }
    (parts, width)
}

/// 24鍵盤 (2オクターブ) とホイール。
fn piano_parts(lanes: &[LaneConfig]) -> (Vec<Part>, f32) {
    const WHEEL_SIZE: f32 = 1.6;
    let keys_x = WHEEL_SIZE + 0.2;
    let mut white = Vec::new();
    let mut black = Vec::new();
    let mut wheels = Vec::new();
    let mut white_count = 0.0;
    for &lane in lanes {
        let lane_value = crate::config::play::lane_from_config(lane);
        let Some(pitch) = lane_value.keyboard_pitch() else {
            wheels.push(lane);
            continue;
        };
        let name = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"][pitch];
        if lane_value.is_keyboard_black() {
            black.push(part(
                KeyButton::Key(lane),
                keys_x + white_count - 0.34,
                0.0,
                0.68,
                1.8,
                Shape::Key(PIANO_BLACK_KEY),
                name,
            ));
        } else {
            white.push(part(
                KeyButton::Key(lane),
                keys_x + white_count,
                0.0,
                1.0,
                3.0,
                Shape::Key(WHITE_KEY),
                name,
            ));
            white_count += 1.0;
        }
    }
    let mut parts = white;
    // 黒鍵は白鍵の上に重ねる。後から置いた部品がクリックを受ける。
    parts.extend(black);
    if let [up, down] = wheels[..] {
        parts.extend(disc(KeyButton::Key(up), KeyButton::Key(down), 0.0, 0.7, WHEEL_SIZE, ""));
    }
    (parts, keys_x + white_count)
}

fn system_parts(center_x: f32, y: f32) -> [Part; 2] {
    [
        part(
            KeyButton::Action(InputActionConfig::E1),
            center_x - 2.3,
            y,
            2.2,
            0.8,
            Shape::Key(SYSTEM_KEY),
            "START",
        ),
        part(
            KeyButton::Action(InputActionConfig::E2),
            center_x + 0.1,
            y,
            2.2,
            0.8,
            Shape::Key(SYSTEM_KEY),
            "SELECT",
        ),
    ]
}

fn offset(mut parts: Vec<Part>, by: egui::Vec2) -> Vec<Part> {
    for part in &mut parts {
        part.rect = part.rect.translate(by);
    }
    parts
}

/// 絵全体の部品と大きさ (単位座標)。DP は幅が足りれば左右、足りなければ上下に並べる。
fn layout(key_mode: KeyMode, available_width: f32) -> (Vec<Part>, egui::Vec2) {
    let (first, first_width) = side_parts(key_mode, false);
    let system_height = 1.1;
    let body_height = first.iter().map(|part| part.rect.max.y).fold(0.0, f32::max);
    let (mut parts, size) = if key_mode.is_double() {
        let (second, second_width) = side_parts(key_mode, true);
        let gap = 0.8;
        let total = first_width + gap + second_width;
        if available_width / total >= MIN_SIDE_BY_SIDE_UNIT {
            let mut parts = first;
            parts.extend(offset(second, egui::vec2(first_width + gap, 0.0)));
            (parts, egui::vec2(total, body_height))
        } else {
            let mut parts = first;
            parts.extend(offset(second, egui::vec2(0.0, body_height + 0.5)));
            (parts, egui::vec2(first_width.max(second_width), body_height * 2.0 + 0.5))
        }
    } else {
        (first, egui::vec2(first_width, body_height))
    };
    let width = size.x.max(4.8);
    parts = offset(parts, egui::vec2((width - size.x) / 2.0, system_height));
    parts.extend(system_parts(width / 2.0, 0.0));
    (parts, egui::vec2(width, size.y + system_height))
}

pub(super) fn build(ui: &mut egui::Ui, section: &mut ProfileSectionContext<'_>) {
    let key_mode = section.key_config.key_mode;
    let available = ui.available_width().max(200.0);
    let (parts, size) = layout(key_mode, available);
    let unit = (available / size.x).min(MAX_UNIT);
    let (area, _) = ui.allocate_exact_size(size * unit, egui::Sense::hover());

    for (index, item) in parts.iter().enumerate() {
        let rect = egui::Rect::from_min_size(
            area.min + item.rect.min.to_vec2() * unit,
            item.rect.size() * unit,
        )
        .shrink(1.5);
        let entries: Vec<BindingConfigEntry> =
            key_button_slots(&section.profile.input, key_mode, item.button)
                .into_iter()
                .flatten()
                .collect();
        let held = entries.iter().any(|entry| entry_held(section, entry));
        let selected = section.key_config.selected == Some(item.button);
        let response =
            ui.interact(rect, ui.id().with(("key_picture", index)), egui::Sense::click());
        let mut hover = button_label(key_mode, item.button);
        for entry in &entries {
            hover.push('\n');
            hover.push_str(&entry_label(entry));
        }
        let response = response.on_hover_text(hover);
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::Button,
                true,
                selected,
                button_label(key_mode, item.button),
            )
        });
        paint_part(ui, item, rect, unit, held, selected, response.hovered(), entries.first());
        if response.clicked() {
            section.key_config.selected = Some(item.button);
            section.key_config.listening = None;
            section.key_config.confirm = None;
            section.key_config.status = None;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_part(
    ui: &egui::Ui,
    item: &Part,
    rect: egui::Rect,
    unit: f32,
    held: bool,
    selected: bool,
    hovered: bool,
    first: Option<&BindingConfigEntry>,
) {
    let base = match item.shape {
        Shape::Key(color) => color,
        Shape::DiscTop | Shape::DiscBottom => DISC,
    };
    let fill = if held { HELD_COLOR } else { base };
    let stroke = if selected {
        egui::Stroke::new(3.0_f32, egui::Color32::from_rgb(255, 214, 64))
    } else if hovered {
        egui::Stroke::new(2.0_f32, ui.visuals().widgets.hovered.fg_stroke.color)
    } else {
        egui::Stroke::new(1.0_f32, egui::Color32::from_gray(110))
    };
    let painter = ui.painter();
    match item.shape {
        Shape::Key(_) => {
            painter.rect(rect, 4.0, fill, stroke, egui::StrokeKind::Inside);
        }
        Shape::DiscTop | Shape::DiscBottom => {
            // 円の半分だけを描く。
            let top = item.shape == Shape::DiscTop;
            let center = egui::pos2(rect.center().x, if top { rect.max.y } else { rect.min.y });
            let radius = rect.width() / 2.0;
            let points: Vec<egui::Pos2> = (0..=24)
                .map(|step| {
                    let angle = std::f32::consts::PI * step as f32 / 24.0;
                    let y = angle.sin() * rect.height();
                    egui::pos2(center.x - angle.cos() * radius, center.y + if top { -y } else { y })
                })
                .collect();
            painter.add(egui::Shape::convex_polygon(points, fill, stroke));
        }
    }

    let dark_text = !held && matches!(item.shape, Shape::Key(color) if color == WHITE_KEY);
    let color = if dark_text { egui::Color32::from_gray(20) } else { egui::Color32::WHITE };
    let painter = painter.with_clip_rect(rect.intersect(ui.clip_rect()));
    let caption_size = (unit * 0.34).clamp(9.0, 14.0);
    let binding_size = (unit * 0.27).clamp(8.0, 11.0);
    // 白鍵は黒鍵に隠れないよう、下の方に書く。
    let anchor = match item.shape {
        Shape::Key(color) if color == WHITE_KEY && item.rect.height() > 2.0 => {
            egui::pos2(rect.center().x, rect.max.y - binding_size - caption_size)
        }
        _ => egui::pos2(rect.center().x, rect.center().y - binding_size / 2.0),
    };
    painter.text(
        anchor,
        egui::Align2::CENTER_CENTER,
        &item.caption,
        egui::FontId::proportional(caption_size),
        color,
    );
    if let Some(entry) = first {
        let text = short_binding(entry);
        let galley = painter.layout_no_wrap(text, egui::FontId::proportional(binding_size), color);
        let width = galley.size().x.min(rect.width() - 2.0);
        painter.galley(
            egui::pos2(rect.center().x - width / 2.0, anchor.y + caption_size / 2.0),
            galley,
            color,
        );
    }
}

/// 絵の中に書く短い表記。全部はツールチップと枠に出る。
fn short_binding(entry: &BindingConfigEntry) -> String {
    let control = &entry.control;
    for (prefix, short) in
        [("Button", "B"), ("Note", "N"), ("Axis", "A"), ("Numpad", "Num"), ("Arrow", "")]
    {
        if let Some(rest) = control.strip_prefix(prefix) {
            return format!("{short}{rest}");
        }
    }
    match control.as_str() {
        "LShift" => "LSft".to_string(),
        "RShift" => "RSft".to_string(),
        "LControl" => "LCtl".to_string(),
        "RControl" => "RCtl".to_string(),
        "Comma" => ",".to_string(),
        "Period" => ".".to_string(),
        "Semicolon" => ";".to_string(),
        "Slash" => "/".to_string(),
        _ => control.clone(),
    }
}
