use std::time::Instant;

use bmz_core::lane::Lane;

use super::*;
use crate::screens::result_ir::ResultIrState;
use crate::screens::result_model::{ResultLaneDetails, ResultLaneSource};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
enum ResultPanelTab {
    #[default]
    Details,
    Ranking,
}

#[derive(Default)]
pub(super) struct ResultPanelState {
    started_at: Option<Instant>,
    tab: ResultPanelTab,
}

#[derive(Clone, Copy)]
pub(super) enum ResultPanelDetails<'a> {
    Play(Option<&'a ResultLaneDetails>),
    Course(&'a CourseResultSummary),
    /// ノンストップミックス。セット全体と曲ごとの内訳に、レーン別成績を添える。
    Mix(&'a crate::screens::play_finish::NonstopFinished, Option<&'a ResultLaneDetails>),
}

impl ResultPanelState {
    pub(super) fn request_raise(&mut self) {
        self.started_at = None;
    }

    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        details: ResultPanelDetails<'_>,
        ir: Option<&mut ResultIrState>,
        judge_plugin: Option<&str>,
        ir_notes: ResultIrNotes<'_>,
        started_at: Instant,
        text: Localizer,
    ) {
        let raise_window = self.started_at.replace(started_at) != Some(started_at);

        let constrain = ctx.content_rect().shrink(PANEL_VIEWPORT_MARGIN);
        let chrome = panel_window_chrome(ctx);
        let width = (constrain.width() - chrome.x).clamp(32.0, 544.0);
        let height = (constrain.height() - chrome.y).max(32.0);
        let pos = egui::pos2(constrain.right() - width - chrome.x, constrain.top());
        let id = egui::Id::new("result_overlay");
        egui::Window::new(tr!(text, "result-panel-title"))
            .id(id)
            .resizable(false)
            .constrain_to(constrain)
            .default_pos(pos)
            .default_width(width)
            .min_width(width)
            .max_width(width)
            .max_height(height)
            .show(ctx, |ui| {
                let tabs = ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut self.tab,
                        ResultPanelTab::Details,
                        tr!(text, "result-panel-details"),
                    );
                    ui.selectable_value(
                        &mut self.tab,
                        ResultPanelTab::Ranking,
                        tr!(text, "result-ir-title"),
                    );
                });
                if let Some(plugin) = judge_plugin {
                    ui.horizontal(|ui| {
                        ui.strong(judge_badge(plugin));
                        ui.small(tr!(text, "result-panel-judge-plugin"));
                    });
                }
                ui.separator();
                egui::ScrollArea::both()
                    .id_salt(self.tab)
                    .min_scrolled_width(0.0)
                    .min_scrolled_height(0.0)
                    .auto_shrink([false, true])
                    .max_height((height - tabs.response.rect.height() - 12.0).max(24.0))
                    .show(ui, |ui| match self.tab {
                        ResultPanelTab::Details => match details {
                            ResultPanelDetails::Play(play) => {
                                build_play_result_content(ui, play, text)
                            }
                            ResultPanelDetails::Course(course) => {
                                build_course_result_content(ui, course, text)
                            }
                            ResultPanelDetails::Mix(mix, lanes) => {
                                build_nonstop_result_content(ui, mix, text);
                                ui.add_space(6.0);
                                build_play_result_content(ui, lanes, text)
                            }
                        },
                        ResultPanelTab::Ranking => {
                            if let ResultPanelDetails::Mix(mix, _) = &details {
                                // ノンストップミックスは通常の IR には送らない。BMS-IR のセットは別に送る。
                                build_nonstop_ir_content(ui, mix, text);
                            } else if judge_plugin.is_some() {
                                // 判定プラグインの成績は IR に送らない（Issue #26）。
                                ui.label(tr!(text, "result-ir-judge-plugin-not-sent"));
                            } else {
                                build_ir_notes(ui, ir_notes, text);
                                if let Some(ir) = ir {
                                    build_result_ir_content(ui, ir, text);
                                } else {
                                    ui.label(tr!(text, "result-panel-ranking-unavailable"));
                                }
                            }
                        }
                    });
            });
        if raise_window {
            // The right-hand window can overlap BMZ Menu on smaller screens.
            ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, id));
        }
    }
}

/// IR タブに出す、画面の判定以外の記録の状況。
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::ui) struct ResultIrNotes<'a> {
    pub(in crate::ui) backing: Option<&'a crate::screens::play_finish::IrBackingResult>,
    pub(in crate::ui) select_rule_not_recorded: Option<bmz_gameplay::rule::RuleMode>,
}

fn build_ir_notes(ui: &mut egui::Ui, notes: ResultIrNotes<'_>, text: Localizer) {
    if let Some(backing) = notes.backing {
        build_ir_backing_content(ui, backing, text);
    }
    if let Some(rule) = notes.select_rule_not_recorded {
        ui.label(tr!(text, "result-select-judge-lr2-mix", "rule" => rule.display_name()));
    }
}

/// 「IR に送る判定」が画面の判定と違うときの、その採点と送信の状況。
fn build_ir_backing_content(
    ui: &mut egui::Ui,
    backing: &crate::screens::play_finish::IrBackingResult,
    text: Localizer,
) {
    let rule = backing.rule.display_name();
    let line = if backing.lr2_mix {
        tr!(text, "result-ir-backing-lr2-mix", "rule" => rule)
    } else if !backing.scored {
        tr!(text, "result-ir-backing-incomplete", "rule" => rule)
    } else if backing.queued_jobs > 0 {
        tr!(text, "result-ir-backing-sent", "rule" => rule)
    } else {
        tr!(text, "result-ir-backing-not-queued", "rule" => rule)
    };
    ui.label(line);
    if let Some(error) = &backing.last_error {
        ui.label(tr!(text, "result-ir-backing-error", "error" => error.as_str()));
    }
}

/// 曲ごとの内訳の表の1行に使う、EX スコアの割合の表示。
fn mix_rate_label(ex: u32, max: u32) -> String {
    if max == 0 { "—".into() } else { format!("{:.2}", f64::from(ex) * 100.0 / f64::from(max)) }
}

/// ノンストップミックスのセット全体の結果と、曲ごとの内訳。
fn build_nonstop_result_content(
    ui: &mut egui::Ui,
    mix: &crate::screens::play_finish::NonstopFinished,
    text: Localizer,
) {
    let record = &mix.record;
    ui.strong(tr!(text, "result-nonstop-total"));
    ui.label(egui::RichText::new(&record.set_name).strong());
    ui.label(tr!(
        text,
        "result-nonstop-ex-line",
        "ex" => i64::from(record.ex_score),
        "max" => i64::from(record.max_ex_score),
        "rate" => mix_rate_label(record.ex_score, record.max_ex_score)
    ));
    ui.label(tr!(
        text,
        "result-nonstop-clear-line",
        "clear" => record.clear.as_str(),
        "gauge" => record.gauge.as_str(),
        "value" => format!("{:.1}", record.gauge_value),
        "combo" => i64::from(record.max_combo)
    ));
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!(text, "result-nonstop-best"));
        match &mix.previous_best {
            Some(best) => ui.label(tr!(
                text,
                "result-nonstop-best-line",
                "ex" => i64::from(best.ex_score),
                "rate" => mix_rate_label(best.ex_score, best.max_ex_score),
                "clear" => best.clear.as_str()
            )),
            None => ui.label(tr!(text, "result-nonstop-best-none")),
        };
    });
    ui.small(if mix.saved {
        tr!(text, "result-nonstop-saved")
    } else {
        tr!(text, "result-nonstop-not-saved")
    });
    if let Some(cell) = &mix.ir {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!(text, "result-nonstop-ir"));
            ui.label(nonstop_ir_summary(&cell.get(), ui, text));
        });
    }
    ui.add_space(5.0);
    ui.strong(tr!(text, "result-nonstop-tracks"));
    egui::Grid::new("result_nonstop_tracks").spacing([6.0, 3.0]).striped(true).show(ui, |ui| {
        ui.strong("#");
        ui.strong(tr!(text, "result-nonstop-song"));
        for label in ["PG", "GR", "GD", "BD", "PR", "EX%", &tr!(text, "result-nonstop-combo")] {
            ui.strong(label);
        }
        ui.end_row();
        for (index, tally) in record.tracks.iter().enumerate() {
            ui.label((index + 1).to_string());
            ui.label(mix.track_titles.get(index).map_or("", String::as_str));
            for value in [tally.pgreat, tally.great, tally.good, tally.bad, tally.poor] {
                ui.label(egui::RichText::new(value.to_string()).monospace());
            }
            ui.label(
                egui::RichText::new(mix_rate_label(tally.ex_score(), tally.max_ex_score()))
                    .monospace(),
            );
            ui.label(egui::RichText::new(tally.max_combo.to_string()).monospace());
            ui.end_row();
        }
    });
}

/// 「IR: 3位（自己ベスト EX 520）」のような1行。送信中は待つ表示を出す。
fn nonstop_ir_summary(
    status: &crate::nonstop_ir::ScoreSendStatus,
    ui: &egui::Ui,
    text: Localizer,
) -> egui::RichText {
    use crate::nonstop_ir::ScoreSendStatus as S;
    match status {
        S::Pending => {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            egui::RichText::new(tr!(text, "result-nonstop-ir-sending"))
        }
        S::Sent { result, .. } => {
            let mut line = tr!(text, "result-nonstop-ir-rank", "rank" => i64::from(result.rank));
            if let Some(best) = result.best_ex_score {
                line.push_str("  ");
                line.push_str(&tr!(text, "result-nonstop-ir-best", "ex" => i64::from(best)));
            }
            egui::RichText::new(line).strong()
        }
        S::Failed(error) => egui::RichText::new(text.text(crate::nonstop_ir::error_key(error)))
            .color(ui.visuals().error_fg_color),
        S::NotSent(reason) => egui::RichText::new(text.text(not_sent_key(*reason))).weak(),
    }
}

fn not_sent_key(reason: crate::nonstop_ir::NotSent) -> &'static str {
    use crate::nonstop_ir::NotSent as N;
    match reason {
        N::NotLinked => "result-nonstop-ir-not-linked",
        N::ContentChanged => "result-nonstop-ir-changed",
        N::Incomplete => "result-nonstop-ir-incomplete",
        N::Autoplay => "result-nonstop-ir-autoplay",
        N::Replay => "result-nonstop-ir-replay",
        N::Trial => "result-nonstop-ir-trial",
        N::Assist => "result-nonstop-ir-assist",
        N::JudgeNotEligible => "result-nonstop-ir-judge",
        N::Inconsistent => "result-nonstop-ir-inconsistent",
    }
}

/// 「ランキング」タブ。BMS-IR のセットでなければ、送らない旨だけを出す。
fn build_nonstop_ir_content(
    ui: &mut egui::Ui,
    mix: &crate::screens::play_finish::NonstopFinished,
    text: Localizer,
) {
    let Some(cell) = &mix.ir else {
        ui.label(tr!(text, "result-ir-nonstop-not-sent"));
        return;
    };
    let status = cell.get();
    ui.label(nonstop_ir_summary(&status, ui, text));
    let crate::nonstop_ir::ScoreSendStatus::Sent { result, ranking } = &status else {
        return;
    };
    ui.add_space(4.0);
    ui.strong(tr!(text, "result-nonstop-ir-ranking"));
    if ranking.is_empty() {
        ui.weak(tr!(text, "result-nonstop-ir-ranking-empty"));
        return;
    }
    egui::Grid::new("result_nonstop_ir_ranking").spacing([8.0, 3.0]).striped(true).show(ui, |ui| {
        for (index, entry) in ranking.iter().take(RANKING_ROWS).enumerate() {
            let own = u32::try_from(index + 1).is_ok_and(|rank| rank == result.rank);
            let name = egui::RichText::new(&entry.player_name);
            ui.label(egui::RichText::new((index + 1).to_string()).monospace());
            ui.label(if own { name.strong() } else { name });
            ui.label(egui::RichText::new(entry.ex_score.to_string()).monospace());
            ui.label(
                egui::RichText::new(format!(
                    "{}%",
                    mix_rate_label(entry.ex_score, entry.max_ex_score)
                ))
                .monospace(),
            );
            ui.end_row();
        }
    });
}

const RANKING_ROWS: usize = 20;

/// 判定プラグインのバッジ。例：`[osu]`。
pub(super) fn judge_badge(plugin_id: &str) -> String {
    format!("[{plugin_id}]")
}

fn build_play_result_content(
    ui: &mut egui::Ui,
    details: Option<&ResultLaneDetails>,
    text: Localizer,
) {
    let Some(details) = details else {
        ui.label(tr!(text, "result-panel-lanes-unavailable"));
        return;
    };
    let lanes = details.key_mode.active_lanes();
    let is_double = details.key_mode.is_double();
    if is_double {
        let (left, right) = lanes.split_at(lanes.len() / 2);
        show_lane_grid(ui, details, left, "1P", details.arrange[0].as_str(), text);
        ui.add_space(5.0);
        show_lane_grid(ui, details, right, "2P", details.arrange[1].as_str(), text);
    } else {
        show_lane_grid(ui, details, lanes, "", details.arrange[0].as_str(), text);
    }
}

fn show_lane_grid(
    ui: &mut egui::Ui,
    details: &ResultLaneDetails,
    lanes: &[Lane],
    side: &str,
    arrange: &str,
    text: Localizer,
) {
    let is_double = !side.is_empty();
    let stats = |lane: &Lane| details.lanes[lane.index()];
    ui.horizontal(|ui| {
        ui.strong(if is_double { side.to_owned() } else { tr!(text, "result-panel-lanes") });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.strong(arrange);
        });
    });
    ui.separator();
    let max_bp = lanes.iter().map(|lane| stats(lane).score.bp).max().unwrap_or(0);
    let cell = |ui: &mut egui::Ui, label: egui::RichText| {
        ui.allocate_ui_with_layout(
            egui::vec2(46.0, 19.0),
            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
            |ui| ui.label(label),
        );
    };
    let mode = details.key_mode.raw();
    // Keep each half-octave together within the 544 px panel. The last row
    // contains the two wheel lanes, which share a column on the play field.
    let columns = if mode.is_keyboard() { 6 } else { lanes.len() };
    for (row, lanes) in lanes.chunks(columns).enumerate() {
        if row > 0 {
            ui.separator();
        }
        egui::Grid::new(("result_lane_stats", side, row)).spacing([4.0, 3.0]).striped(true).show(
            ui,
            |ui| {
                ui.strong(tr!(text, "result-panel-lane"));
                for &lane in lanes {
                    cell(ui, egui::RichText::new(lane_label(lane, mode)).strong());
                }
                ui.end_row();
                ui.label(tr!(text, "result-panel-source-lane"));
                for lane in lanes {
                    let source = stats(lane).source;
                    ui.allocate_ui_with_layout(
                        egui::vec2(46.0, 20.0),
                        egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                        |ui| match source {
                            ResultLaneSource::Fixed(source) => {
                                let label = lane_label(source, mode);
                                let cross_side =
                                    mode.is_second_player(*lane) != mode.is_second_player(source);
                                let label = if cross_side {
                                    let side =
                                        if mode.is_second_player(source) { "2P" } else { "1P" };
                                    format!("{side} {label}")
                                } else {
                                    label
                                };
                                let dark = if mode.is_keyboard() {
                                    source.is_keyboard_black()
                                } else {
                                    mode.side_key(source).is_multiple_of(2)
                                };
                                let (fill, fg) = if source.is_scratch_or_wheel() {
                                    (egui::Color32::from_rgb(133, 48, 48), egui::Color32::WHITE)
                                } else if dark {
                                    (egui::Color32::from_rgb(69, 87, 109), egui::Color32::WHITE)
                                } else {
                                    (egui::Color32::from_gray(223), egui::Color32::from_gray(30))
                                };
                                egui::Frame::new()
                                    .fill(fill)
                                    .corner_radius(3)
                                    .inner_margin(egui::Margin::symmetric(5, 1))
                                    .show(ui, |ui| {
                                        ui.label(egui::RichText::new(label).color(fg).strong());
                                    });
                            }
                            ResultLaneSource::PerNote => {
                                ui.label("↔")
                                    .on_hover_text(tr!(text, "result-panel-source-per-note"));
                            }
                            ResultLaneSource::Unknown => {
                                ui.label("—");
                            }
                        },
                    );
                }
                ui.end_row();
                ui.label(tr!(text, "result-panel-lane-rank"));
                for lane in lanes {
                    let rank = stats(lane).score.rank_label().unwrap_or("—");
                    cell(ui, egui::RichText::new(rank).strong());
                }
                ui.end_row();
                ui.label(tr!(text, "result-panel-ex-rate"));
                for lane in lanes {
                    let label = stats(lane).score.ex_rate_label().unwrap_or_else(|| "—".into());
                    cell(ui, egui::RichText::new(label).monospace());
                }
                ui.end_row();
                ui.label("BP");
                for lane in lanes {
                    let score = stats(lane).score;
                    let label =
                        score.displayed_bp().map_or_else(|| "—".into(), |bp| bp.to_string());
                    let mut label = egui::RichText::new(label).monospace();
                    if score.bp > 0 && score.bp == max_bp {
                        label = label.color(ui.visuals().warn_fg_color).strong();
                    }
                    cell(ui, label);
                }
                ui.end_row();
                ui.label(tr!(text, "course-notes"));
                for lane in lanes {
                    cell(ui, egui::RichText::new(stats(lane).score.notes.to_string()).monospace());
                }
                ui.end_row();
            },
        );
    }
    if lanes.iter().any(|lane| stats(lane).source == ResultLaneSource::PerNote) {
        ui.small(format!("↔ {}", tr!(text, "result-panel-source-per-note")));
    }
}

fn lane_label(lane: Lane, mode: KeyMode) -> String {
    match lane {
        Lane::Scratch | Lane::Scratch2 => "SCR".into(),
        Lane::WheelUp | Lane::WheelUp2 => "W↑".into(),
        Lane::WheelDown | Lane::WheelDown2 => "W↓".into(),
        _ if mode.is_keyboard() => crate::config::key_config::lane_label_for_key_mode(mode, lane)
            .split_once(' ')
            .map_or("", |(_, pitch)| pitch)
            .into(),
        _ => mode.side_key(lane).to_string(),
    }
}
