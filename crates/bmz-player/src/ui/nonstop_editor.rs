//! BMZ メニューのツール「ノンストップミックス」。
//!
//! セットの一覧（新規・開く・複製・削除・レシピの取り込み）と、編集（左に曲とつなぎの一覧、
//! 右に選んだ項目の詳細）。状態と操作の規則は `nonstop_editor::session` にあり、ここは
//! それを描いて、操作をそこへ返すだけ。

mod auto;
mod graphs;
mod ir;
mod text;

use bmz_nonstop::review::Focus;
use bmz_nonstop::{
    ChartCandidate, Curve, Issue, JudgeRule, MixTransition, TransitionType, plan::MAX_OVERLAP_MS,
};

use super::{FluentArgs, Localizer, widgets};
use crate::nonstop_editor::analysis::TrackAnalysis;
use crate::nonstop_editor::host::now_ms;
use crate::nonstop_editor::session::{
    Confirm, NonstopEditorSession, Page, Selection, SetRow, Status, TrialKind,
};

const LEFT_WIDTH: f32 = 300.0;
const ID_SALT: &str = "nonstop_editor";

fn args1(
    text: Localizer,
    key: &str,
    name: &'static str,
    value: impl Into<fluent_bundle::FluentValue<'static>>,
) -> String {
    let mut args = FluentArgs::new();
    args.set(name, value.into());
    text.format(key, &args)
}

/// ページの入口。
pub(super) fn build_nonstop_editor_page(
    ui: &mut egui::Ui,
    session: &mut NonstopEditorSession,
    editable: bool,
    text: Localizer,
) {
    if !editable {
        widgets::notice(
            ui,
            &text.text("nonstop-editor-not-while-playing"),
            ui.visuals().warn_fg_color,
        );
        return;
    }
    let now = ui.input(|input| input.time);
    session.tick(now);
    if session.needs_repaint() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    if session.page() == Page::List {
        session.ensure_list();
    }
    build_status(ui, session, text);
    match session.page() {
        Page::List => build_list(ui, session, text),
        Page::Edit => build_edit(ui, session, now, text),
        Page::Browse => ir::build_browse(ui, session, text),
    }
    build_dialogs(ui.ctx(), session, text);
    ir::build_ir_dialogs(ui.ctx(), session, text);
}

fn build_status(ui: &mut egui::Ui, session: &mut NonstopEditorSession, text: Localizer) {
    let Some(status) = session.status().cloned() else {
        return;
    };
    let (message, failed) = text::status_text(&status, text);
    let color = if failed { ui.visuals().error_fg_color } else { widgets::success_color(ui) };
    ui.horizontal(|ui| {
        widgets::notice(ui, &message, color);
    });
    ui.add_space(4.0);
}

// ---- 一覧 ----

fn build_list(ui: &mut egui::Ui, session: &mut NonstopEditorSession, text: Localizer) {
    ui.horizontal(|ui| {
        if ui.add(widgets::primary_button(ui, &text.text("nonstop-editor-new"))).clicked() {
            session.new_set(&text.text("nonstop-editor-new-name"), now_ms());
        }
        if ui.button(text.text("nonstop-editor-import-recipe")).clicked() {
            session.open_recipe_dialog();
        }
        if ui.button(text.text("nonstop-editor-ir-browse")).clicked() {
            session.open_browse();
        }
    });
    ui.add_space(6.0);
    widgets::notice(
        ui,
        &text.text("nonstop-editor-list-description"),
        ui.visuals().hyperlink_color,
    );
    ui.add_space(6.0);

    let rows: Vec<SetRow> = session.rows().to_vec();
    if rows.is_empty() {
        ui.weak(text.text("nonstop-editor-list-empty"));
        return;
    }
    egui::ScrollArea::vertical().id_salt((ID_SALT, "list")).auto_shrink([false, false]).show(
        ui,
        |ui| {
            for row in &rows {
                widgets::card(ui, |ui| {
                    ui.horizontal(|ui| {
                        let title = if row.name.trim().is_empty() { &row.id } else { &row.name };
                        ui.label(egui::RichText::new(title).strong());
                        ui.weak(args1(text, "nonstop-editor-list-songs", "count", row.songs));
                        if !row.saved {
                            widgets::pill(
                                ui,
                                &text.text("nonstop-editor-list-unsaved-draft"),
                                ui.visuals().warn_fg_color,
                            );
                        } else if row.has_draft {
                            widgets::pill(
                                ui,
                                &text.text("nonstop-editor-list-has-draft"),
                                ui.visuals().warn_fg_color,
                            );
                        }
                        if row.unreadable.is_some() {
                            widgets::pill(
                                ui,
                                &text.text("nonstop-editor-list-unreadable"),
                                ui.visuals().error_fg_color,
                            );
                        }
                    });
                    if let Some(error) = &row.unreadable {
                        ui.weak(error);
                    }
                    ui.horizontal(|ui| {
                        let readable = row.unreadable.is_none();
                        if ui
                            .add_enabled(
                                readable || !row.saved,
                                egui::Button::new(text.text("nonstop-editor-open")),
                            )
                            .clicked()
                        {
                            session.open(&row.id);
                        }
                        if ui
                            .add_enabled(
                                readable && row.saved,
                                egui::Button::new(text.text("nonstop-editor-duplicate")),
                            )
                            .clicked()
                        {
                            let name = args1(
                                text,
                                "nonstop-editor-copy-name",
                                "name",
                                if row.name.is_empty() { row.id.clone() } else { row.name.clone() },
                            );
                            session.duplicate(&row.id, &name);
                        }
                        if ui
                            .add(widgets::danger_button(ui, &text.text("nonstop-editor-delete")))
                            .clicked()
                        {
                            session.request_delete(&row.id);
                        }
                    });
                });
                ui.add_space(4.0);
            }
        },
    );
}

// ---- 編集 ----

fn build_edit(ui: &mut egui::Ui, session: &mut NonstopEditorSession, now: f64, text: Localizer) {
    handle_shortcuts(ui, session, now);
    build_top_bar(ui, session, now, text);
    if !session.import_report().is_empty() {
        build_import_report(ui, session, text);
    }
    ui.separator();
    let height = ui.available_height().max(120.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui(egui::vec2(LEFT_WIDTH, height), |ui| {
            ui.set_width(LEFT_WIDTH);
            egui::ScrollArea::vertical()
                .id_salt((ID_SALT, "left"))
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| build_left(ui, session, now, text));
        });
        ui.separator();
        ui.vertical(|ui| {
            egui::ScrollArea::vertical()
                .id_salt((ID_SALT, "right"))
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| build_details(ui, session, now, text));
        });
    });
}

fn handle_shortcuts(ui: &egui::Ui, session: &mut NonstopEditorSession, now: f64) {
    // 文字を入力している間は、入力欄の元に戻すを使う
    if ui.memory(|memory| memory.focused()).is_some() {
        return;
    }
    let (undo, redo, save) = ui.input_mut(|input| {
        let redo = input
            .consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z)
            || input.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
        let undo = input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z);
        let save = input.consume_key(egui::Modifiers::COMMAND, egui::Key::S);
        (undo, redo, save)
    });
    if undo {
        session.undo(now);
    }
    if redo {
        session.redo(now);
    }
    if save {
        session.save(now_ms());
    }
}

fn build_top_bar(ui: &mut egui::Ui, session: &mut NonstopEditorSession, now: f64, text: Localizer) {
    ui.horizontal_wrapped(|ui| {
        if ui.button(text.text("nonstop-editor-back")).clicked() {
            session.request_close();
        }
        let name = session.plan().map(|p| p.name.clone()).unwrap_or_default();
        ui.label(egui::RichText::new(if name.trim().is_empty() { "—" } else { &name }).strong());
        if session.is_dirty() {
            widgets::pill(ui, &text.text("nonstop-editor-unsaved"), ui.visuals().warn_fg_color);
        } else if session.saved_on_disk() {
            widgets::pill(ui, &text.text("nonstop-editor-saved"), widgets::success_color(ui));
        }
        ui.separator();
        if ui
            .add_enabled(session.can_undo(), egui::Button::new(text.text("nonstop-editor-undo")))
            .clicked()
        {
            session.undo(now);
        }
        if ui
            .add_enabled(session.can_redo(), egui::Button::new(text.text("nonstop-editor-redo")))
            .clicked()
        {
            session.redo(now);
        }
        ui.separator();
        if ui.add(widgets::primary_button(ui, &text.text("nonstop-editor-save"))).clicked() {
            session.save(now_ms());
        }
        if ui.button(text.text("nonstop-editor-copy-recipe")).clicked()
            && let Some(recipe) = session.recipe_text()
        {
            ui.ctx().copy_text(recipe);
            session.recipe_copied();
        }
    });
    build_review_summary(ui, session, text);
}

fn build_review_summary(ui: &mut egui::Ui, session: &mut NonstopEditorSession, text: Localizer) {
    ui.horizontal(|ui| {
        let (errors, warnings) =
            session.review().map_or((0, 0), |r| (r.error_count(), r.warning_count()));
        let label = if session.analyzing() {
            text.text("nonstop-editor-review-checking")
        } else if errors > 0 {
            args1(text, "nonstop-editor-review-errors", "count", errors)
        } else if warnings > 0 {
            args1(text, "nonstop-editor-review-warnings", "count", warnings)
        } else {
            text.text("nonstop-editor-review-ok")
        };
        let color = if errors > 0 {
            ui.visuals().error_fg_color
        } else if warnings > 0 || session.analyzing() {
            ui.visuals().warn_fg_color
        } else {
            widgets::success_color(ui)
        };
        if widgets::pill(ui, &label, color).clicked()
            || ui.link(text.text("nonstop-editor-review-open")).clicked()
        {
            session.select(Selection::Review);
        }
        if session.can_start() {
            ui.weak(text.text("nonstop-editor-can-start"));
        } else if !session.analyzing() {
            ui.weak(text.text("nonstop-editor-cannot-start"));
        }
    });
}

fn build_import_report(ui: &mut egui::Ui, session: &mut NonstopEditorSession, text: Localizer) {
    let report: Vec<_> = session.import_report().to_vec();
    widgets::card(ui, |ui| {
        widgets::section_title(
            ui,
            &args1(text, "nonstop-editor-import-missing-title", "count", report.len()),
            "",
        );
        ui.weak(text.text("nonstop-editor-import-missing-help"));
        for song in &report {
            let title = if song.title.trim().is_empty() { &song.sha256 } else { &song.title };
            ui.label(format!("{}. {title}", song.index + 1));
        }
        if ui.button(text.text("nonstop-editor-close")).clicked() {
            session.dismiss_import_report();
        }
    });
}

struct TrackRow {
    title: String,
    detail: String,
    errors: usize,
    warnings: usize,
}

struct JoinRow {
    label: String,
    errors: usize,
    warnings: usize,
}

fn issue_counts<'a>(issues: impl Iterator<Item = &'a Issue>) -> (usize, usize) {
    issues.fold((0, 0), |(e, w), issue| if issue.is_error() { (e + 1, w) } else { (e, w + 1) })
}

fn kind_label(kind: TransitionType, text: Localizer) -> String {
    text.text(match kind {
        TransitionType::Blend => "nonstop-editor-kind-blend",
        TransitionType::Cut => "nonstop-editor-kind-cut",
        TransitionType::FadeOut => "nonstop-editor-kind-fade-out",
        TransitionType::FadeIn => "nonstop-editor-kind-fade-in",
    })
}

fn curve_label(curve: Curve, text: Localizer) -> String {
    text.text(match curve {
        Curve::Linear => "nonstop-editor-curve-linear",
        Curve::EqualPower => "nonstop-editor-curve-equal-power",
        Curve::Late => "nonstop-editor-curve-late",
        Curve::Early => "nonstop-editor-curve-early",
    })
}

fn judge_label(judge: JudgeRule, text: Localizer) -> String {
    text.text(match judge {
        JudgeRule::VeryEasy => "nonstop-editor-judge-very-easy",
        JudgeRule::Easy => "nonstop-editor-judge-easy",
        JudgeRule::Normal => "nonstop-editor-judge-normal",
        JudgeRule::Hard => "nonstop-editor-judge-hard",
        JudgeRule::VeryHard => "nonstop-editor-judge-very-hard",
        JudgeRule::Average => "nonstop-editor-judge-average",
        JudgeRule::Strictest => "nonstop-editor-judge-strictest",
    })
}

fn badges(ui: &mut egui::Ui, errors: usize, warnings: usize) {
    if errors > 0 {
        widgets::pill(ui, &format!("✖ {errors}"), ui.visuals().error_fg_color);
    }
    if warnings > 0 {
        widgets::pill(ui, &format!("⚠ {warnings}"), ui.visuals().warn_fg_color);
    }
}

fn build_left(ui: &mut egui::Ui, session: &mut NonstopEditorSession, now: f64, text: Localizer) {
    let selection = session.selection();
    if ui
        .selectable_label(selection == Selection::Settings, text.text("nonstop-editor-settings"))
        .clicked()
    {
        session.select(Selection::Settings);
    }
    ui.add_space(4.0);

    let Some(plan) = session.plan() else {
        return;
    };
    let joins = plan.effective_transitions();
    let track_rows: Vec<TrackRow> = plan
        .tracks
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let (errors, warnings) =
                issue_counts(session.review().into_iter().flat_map(|r| r.for_track(i)));
            let end = t.out_ms.map_or_else(|| text.text("nonstop-editor-to-end"), text::fmt_len);
            TrackRow {
                title: format!("{}. {}", i + 1, t.display_title()),
                detail: format!("{} – {end}", text::fmt_len(t.in_ms)),
                errors,
                warnings,
            }
        })
        .collect();
    let join_rows: Vec<JoinRow> = joins
        .iter()
        .enumerate()
        .map(|(j, t)| {
            let (errors, warnings) =
                issue_counts(session.review().into_iter().flat_map(|r| r.for_join(j)));
            JoinRow { label: format!("↓ {}", kind_label(t.kind, text)), errors, warnings }
        })
        .collect();

    if track_rows.is_empty() {
        ui.weak(text.text("nonstop-editor-no-songs"));
    }
    for (i, row) in track_rows.iter().enumerate() {
        ui.horizontal(|ui| {
            if ui.selectable_label(selection == Selection::Track(i), &row.title).clicked() {
                session.select(Selection::Track(i));
            }
            badges(ui, row.errors, row.warnings);
        });
        ui.weak(&row.detail);
        if let Some(join) = join_rows.get(i) {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                if ui.selectable_label(selection == Selection::Join(i), &join.label).clicked() {
                    session.select(Selection::Join(i));
                }
                badges(ui, join.errors, join.warnings);
            });
        }
    }
    ui.add_space(6.0);
    if ui
        .selectable_label(selection == Selection::Review, text.text("nonstop-editor-review"))
        .clicked()
    {
        session.select(Selection::Review);
    }
    if ui.selectable_label(selection == Selection::Auto, text.text("nonstop-auto-open")).clicked() {
        session.select(Selection::Auto);
    }
    ui.separator();
    build_add_song(ui, session, now, text);
}

fn candidate_label(candidate: &ChartCandidate) -> String {
    let title = widgets::full_title(&candidate.title, &candidate.subtitle);
    let mut label = format!("{title} — {}", candidate.artist);
    if candidate.level > 0 {
        label.push_str(&format!("  ☆{}", candidate.level));
    }
    if !candidate.difficulty_name.is_empty() {
        label.push_str(&format!("  [{}]", candidate.difficulty_name));
    }
    label
}

fn build_add_song(
    ui: &mut egui::Ui,
    session: &mut NonstopEditorSession,
    now: f64,
    text: Localizer,
) {
    widgets::section_title(ui, &text.text("nonstop-editor-add-song"), "");
    let mut submit = false;
    ui.horizontal(|ui| {
        let edit = egui::TextEdit::singleline(session.search_query_mut())
            .hint_text(text.text("nonstop-editor-search-hint"))
            .desired_width(190.0);
        let response = ui.add(edit);
        submit |= response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        submit |= ui.button(text.text("nonstop-editor-search")).clicked();
    });
    if submit {
        session.search();
    }
    if session.search_pending() {
        ui.weak(text.text("nonstop-editor-searching"));
    }
    let results: Vec<ChartCandidate> = session.search_results().to_vec();
    if results.is_empty() {
        if !session.search_pending() && !session.search_query_mut().trim().is_empty() {
            ui.weak(text.text("nonstop-editor-search-none"));
        }
        return;
    }
    let key_mode = session.plan().filter(|p| !p.tracks.is_empty()).map(|p| p.key_mode);
    egui::ScrollArea::vertical()
        .id_salt((ID_SALT, "search"))
        .max_height(260.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for candidate in &results {
                let mismatch = key_mode.is_some_and(|mode| mode != candidate.key_mode);
                ui.horizontal(|ui| {
                    let add = ui.add_enabled(!mismatch, egui::Button::new("＋").small());
                    let add = if mismatch {
                        add.on_disabled_hover_text(text.text("nonstop-editor-error-key-mode"))
                    } else {
                        add
                    };
                    if add.clicked() {
                        session.add_track(now, candidate);
                    }
                    ui.add(egui::Label::new(candidate_label(candidate)).truncate());
                });
            }
        });
}

// ---- 詳細 ----

fn build_details(ui: &mut egui::Ui, session: &mut NonstopEditorSession, now: f64, text: Localizer) {
    match session.selection() {
        Selection::Settings => build_settings(ui, session, now, text),
        Selection::Track(i) => build_track(ui, session, i, now, text),
        Selection::Join(j) => build_join(ui, session, j, now, text),
        Selection::Review => build_review(ui, session, text),
        Selection::Auto => auto::build_auto(ui, session, now, text),
    }
}

fn build_settings(
    ui: &mut egui::Ui,
    session: &mut NonstopEditorSession,
    now: f64,
    text: Localizer,
) {
    let Some(plan) = session.plan() else {
        return;
    };
    let (mut name, mut description, mut judge, mut scale, mut no_bga) =
        (plan.name.clone(), plan.description.clone(), plan.judge, plan.total_scale, plan.no_bga);
    let (songs, key_mode) = (plan.tracks.len(), plan.key_mode);
    let total_ms = plan.layout(&session.chart_ends()).total_ms();
    let measured = (0..songs).all(|i| session.overview(i).is_some());
    widgets::card(ui, |ui| {
        widgets::section_title(ui, &text.text("nonstop-editor-settings"), "");
        egui::Grid::new((ID_SALT, "settings")).num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label(text.text("nonstop-editor-set-name"));
            if ui.add(egui::TextEdit::singleline(&mut name).desired_width(280.0)).changed() {
                session.edit(now, |e| e.set_name(&name));
            }
            ui.end_row();

            ui.label(text.text("nonstop-editor-set-description"));
            if ui
                .add(
                    egui::TextEdit::multiline(&mut description)
                        .desired_rows(2)
                        .desired_width(280.0),
                )
                .changed()
            {
                session.edit(now, |e| e.set_description(&description));
            }
            ui.end_row();

            ui.label(text.text("nonstop-editor-set-judge"));
            egui::ComboBox::from_id_salt((ID_SALT, "judge"))
                .selected_text(judge_label(judge, text))
                .show_ui(ui, |ui| {
                    for option in [
                        JudgeRule::VeryEasy,
                        JudgeRule::Easy,
                        JudgeRule::Normal,
                        JudgeRule::Hard,
                        JudgeRule::VeryHard,
                        JudgeRule::Average,
                        JudgeRule::Strictest,
                    ] {
                        ui.selectable_value(&mut judge, option, judge_label(option, text));
                    }
                });
            ui.end_row();

            ui.label(text.text("nonstop-editor-set-total"));
            ui.horizontal(|ui| {
                let response = ui.add(
                    egui::DragValue::new(&mut scale)
                        .speed(0.01)
                        .range(0.1..=bmz_nonstop::plan::TOTAL_SCALE_MAX)
                        .fixed_decimals(2)
                        .prefix("×"),
                );
                if response.changed() {
                    session.edit(now, |e| e.set_total_scale(scale));
                }
                if response.drag_stopped() || response.lost_focus() {
                    session.break_merge();
                }
            });
            ui.end_row();

            ui.label(text.text("nonstop-editor-set-no-bga"));
            if ui.checkbox(&mut no_bga, text.text("nonstop-editor-set-no-bga-help")).changed() {
                session.edit(now, |e| e.set_no_bga(no_bga));
            }
            ui.end_row();
        });
        if judge != session.plan().map_or(judge, |p| p.judge) {
            session.edit(now, |e| e.set_judge(judge));
        }
        ui.add_space(6.0);
        ui.weak(text.text("nonstop-editor-set-judge-help"));
        ui.weak(text.text("nonstop-editor-set-total-help"));
        ui.add_space(6.0);
        ui.label(format!(
            "{}  {} · {} · {}",
            text.text("nonstop-editor-set-summary"),
            args1(text, "nonstop-editor-list-songs", "count", songs),
            key_mode.as_str(),
            if measured && songs > 0 {
                args1(text, "nonstop-editor-set-length", "length", text::fmt_len(total_ms))
            } else {
                text.text("nonstop-editor-set-length-unknown")
            }
        ));
        if songs > crate::nonstop_menu::MANY_SONGS {
            ui.weak(args1(text, "nonstop-editor-set-many", "count", songs));
        }
    });
    ir::build_ir_section(ui, session, text);
}

fn build_track(
    ui: &mut egui::Ui,
    session: &mut NonstopEditorSession,
    index: usize,
    now: f64,
    text: Localizer,
) {
    session.want_alternates();
    let Some(track) = session.plan().and_then(|p| p.tracks.get(index)).cloned() else {
        return;
    };
    let count = session.plan().map_or(0, |p| p.tracks.len());
    let overview = session.overview(index).cloned();
    let analysis_note = match session.track_analysis(index) {
        Some(TrackAnalysis::Missing) => Some(text.text("nonstop-editor-issue-song-missing")),
        Some(TrackAnalysis::Failed(message)) => {
            Some(args1(text, "nonstop-editor-track-load-failed", "error", message.clone()))
        }
        _ => None,
    };
    let issues: Vec<Issue> =
        session.review().map(|r| r.for_track(index).cloned().collect()).unwrap_or_default();

    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("{}. {}", index + 1, track.display_title()))
                    .strong()
                    .size(16.0),
            );
        });
        if !track.artist.is_empty() || track.level > 0 {
            ui.weak(format!(
                "{}{}{}",
                track.artist,
                if track.level > 0 { "  ☆" } else { "" },
                if track.level > 0 { track.level.to_string() } else { String::new() }
            ));
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(index > 0, egui::Button::new(text.text("nonstop-editor-move-up")))
                .clicked()
            {
                session.move_track(now, index, -1);
            }
            if ui
                .add_enabled(
                    index + 1 < count,
                    egui::Button::new(text.text("nonstop-editor-move-down")),
                )
                .clicked()
            {
                session.move_track(now, index, 1);
            }
            if ui
                .add(widgets::danger_button(ui, &text.text("nonstop-editor-remove-song")))
                .clicked()
            {
                session.remove_track(now, index);
            }
        });
        ui.horizontal(|ui| {
            let mut lock_song = track.lock_song;
            if ui.checkbox(&mut lock_song, text.text("nonstop-editor-lock-song")).changed() {
                session.edit(now, |e| e.set_lock_song(index, lock_song));
            }
            let mut lock_range = track.lock_range;
            if ui.checkbox(&mut lock_range, text.text("nonstop-editor-lock-range")).changed() {
                session.edit(now, |e| e.set_lock_range(index, lock_range));
            }
        });
        for issue in &issues {
            let color = if issue.is_error() {
                ui.visuals().error_fg_color
            } else {
                ui.visuals().warn_fg_color
            };
            widgets::notice(ui, &text::issue_text(issue, text), color);
        }
        if let Some(note) = &analysis_note {
            widgets::notice(ui, note, ui.visuals().warn_fg_color);
        }
    });
    ui.add_space(6.0);

    widgets::card(ui, |ui| {
        widgets::section_title(ui, &text.text("nonstop-editor-range"), "");
        let Some(overview) = overview else {
            ui.weak(text.text(if session.analyzing() {
                "nonstop-editor-range-loading"
            } else {
                "nonstop-editor-range-unavailable"
            }));
            return;
        };
        ui.weak(text.text("nonstop-editor-range-help"));
        let mut snap = session.snap();
        if ui.checkbox(&mut snap, text.text("nonstop-editor-snap")).changed() {
            session.set_snap(snap);
        }
        let output = graphs::range_bar(ui, &overview, track.in_ms, track.out_ms, snap);
        if let Some(ms) = output.set_in {
            session.edit(now, |e| e.set_range_in(index, ms));
        }
        if let Some(out) = output.set_out {
            session.edit(now, |e| e.set_range_out(index, out));
        }
        if output.finished {
            session.break_merge();
        }
        ui.horizontal(|ui| {
            let mut start = track.in_ms as f64 / 1000.0;
            ui.label(text.text("nonstop-editor-range-start"));
            let response =
                ui.add(egui::DragValue::new(&mut start).speed(0.05).fixed_decimals(3).suffix(" s"));
            if response.changed() {
                let ms = graphs::clamp_in(
                    (start * 1000.0).round() as i64,
                    track.out_ms,
                    overview.length_ms,
                );
                session.edit(now, |e| e.set_range_in(index, ms));
            }
            if response.drag_stopped() || response.lost_focus() {
                session.break_merge();
            }
            ui.label(text.text("nonstop-editor-range-end"));
            let mut end = track.out_ms.unwrap_or(overview.length_ms) as f64 / 1000.0;
            let response =
                ui.add(egui::DragValue::new(&mut end).speed(0.05).fixed_decimals(3).suffix(" s"));
            if response.changed() {
                let out = graphs::clamp_out(
                    (end * 1000.0).round() as i64,
                    track.in_ms,
                    overview.length_ms,
                );
                session.edit(now, |e| e.set_range_out(index, out));
            }
            if response.drag_stopped() || response.lost_focus() {
                session.break_merge();
            }
            if ui.button(text.text("nonstop-editor-range-whole")).clicked() {
                session.edit(now, |e| e.set_range(index, 0, None));
            }
        });
        let out_ms = track.out_ms.unwrap_or(overview.length_ms);
        let notes = overview.notes_between(track.in_ms, out_ms);
        ui.weak(format!(
            "{} · {}",
            args1(text, "nonstop-editor-range-notes", "count", notes),
            args1(
                text,
                "nonstop-editor-range-density",
                "density",
                format!("{:.1}", overview.density_per_sec(track.in_ms, out_ms)),
            ),
        ));
    });
    ui.add_space(6.0);

    widgets::card(ui, |ui| {
        widgets::section_title(ui, &text.text("nonstop-editor-gain"), "");
        ui.horizontal(|ui| {
            let mut gain = track.gain_db;
            let response = ui.add(
                egui::DragValue::new(&mut gain)
                    .speed(0.1)
                    .range(bmz_nonstop::plan::GAIN_DB_MIN..=bmz_nonstop::plan::GAIN_DB_MAX)
                    .fixed_decimals(1)
                    .suffix(" dB"),
            );
            if response.changed() {
                session.edit(now, |e| e.set_gain_db(index, gain));
            }
            if response.drag_stopped() || response.lost_focus() {
                session.break_merge();
            }
            if ui.button(text.text("nonstop-editor-gain-reset")).clicked() {
                session.edit(now, |e| e.set_gain_db(index, 0.0));
            }
        });
        ui.weak(text.text("nonstop-editor-gain-help"));
    });
    ui.add_space(6.0);

    widgets::card(ui, |ui| {
        widgets::section_title(ui, &text.text("nonstop-editor-trial"), "");
        ui.weak(text.text("nonstop-editor-trial-from-song-help"));
        let ready = session.can_start();
        let button =
            ui.add_enabled(ready, egui::Button::new(text.text("nonstop-editor-trial-from-song")));
        let button = if ready {
            button
        } else {
            button.on_disabled_hover_text(text.text("nonstop-editor-trial-disabled"))
        };
        if button.clicked() {
            session.start_trial(TrialKind::FromSong(index));
        }
    });
    ui.add_space(6.0);

    widgets::card(ui, |ui| {
        widgets::section_title(ui, &text.text("nonstop-editor-alternates"), "");
        let alternates: Vec<ChartCandidate> = session.alternates().to_vec();
        if alternates.is_empty() {
            ui.weak(text.text("nonstop-editor-alternates-none"));
            return;
        }
        ui.weak(text.text("nonstop-editor-alternates-help"));
        let mut chosen = None;
        egui::ComboBox::from_id_salt((ID_SALT, "alternates", index))
            .width(320.0)
            .selected_text(text.text("nonstop-editor-alternates-choose"))
            .show_ui(ui, |ui| {
                for candidate in &alternates {
                    if ui.selectable_label(false, candidate_label(candidate)).clicked() {
                        chosen = Some(candidate.clone());
                    }
                }
            });
        if let Some(candidate) = chosen {
            session.replace_chart(now, index, &candidate);
        }
    });
}

fn build_join(
    ui: &mut egui::Ui,
    session: &mut NonstopEditorSession,
    join: usize,
    now: f64,
    text: Localizer,
) {
    let Some(plan) = session.plan() else {
        return;
    };
    let Some(transition) = plan.effective_transitions().get(join).cloned() else {
        return;
    };
    let (prev_title, next_title) = (
        plan.tracks.get(join).map(|t| t.display_title()).unwrap_or_default(),
        plan.tracks.get(join + 1).map(|t| t.display_title()).unwrap_or_default(),
    );
    let layout = plan.layout(&session.chart_ends());
    let issues: Vec<Issue> =
        session.review().map(|r| r.for_join(join).cloned().collect()).unwrap_or_default();

    widgets::card(ui, |ui| {
        ui.label(egui::RichText::new(format!("{prev_title}  →  {next_title}")).strong());
        let mut locked = transition.locked;
        if ui.checkbox(&mut locked, text.text("nonstop-editor-lock-join")).changed() {
            session.edit(now, |e| e.set_join_locked(join, locked));
        }
        for issue in &issues {
            let color = if issue.is_error() {
                ui.visuals().error_fg_color
            } else {
                ui.visuals().warn_fg_color
            };
            widgets::notice(ui, &text::issue_text(issue, text), color);
        }
        egui::Grid::new((ID_SALT, "join", join)).num_columns(2).spacing([12.0, 8.0]).show(
            ui,
            |ui| {
                ui.label(text.text("nonstop-editor-join-kind"));
                let mut kind = transition.kind;
                egui::ComboBox::from_id_salt((ID_SALT, "kind", join))
                    .selected_text(kind_label(kind, text))
                    .show_ui(ui, |ui| {
                        for option in [
                            TransitionType::Blend,
                            TransitionType::Cut,
                            TransitionType::FadeOut,
                            TransitionType::FadeIn,
                        ] {
                            ui.selectable_value(&mut kind, option, kind_label(option, text));
                        }
                    });
                if kind != transition.kind {
                    session.edit(now, |e| e.set_transition_kind(join, kind));
                }
                ui.end_row();

                ui.label(text.text("nonstop-editor-join-curve"));
                let mut curve = transition.curve;
                egui::ComboBox::from_id_salt((ID_SALT, "curve", join))
                    .selected_text(curve_label(curve, text))
                    .show_ui(ui, |ui| {
                        for option in [Curve::EqualPower, Curve::Linear, Curve::Late, Curve::Early]
                        {
                            ui.selectable_value(&mut curve, option, curve_label(option, text));
                        }
                    });
                if curve != transition.curve {
                    session.edit(now, |e| e.set_curve(join, curve));
                }
                ui.end_row();

                if transition.kind != TransitionType::Cut {
                    ui.label(text.text(if transition.kind == TransitionType::Blend {
                        "nonstop-editor-join-overlap"
                    } else {
                        "nonstop-editor-join-fade"
                    }));
                    let mut seconds = transition.overlap_ms as f64 / 1000.0;
                    let response = ui.add(
                        egui::DragValue::new(&mut seconds)
                            .speed(0.1)
                            .range(0.0..=MAX_OVERLAP_MS as f64 / 1000.0)
                            .fixed_decimals(1)
                            .suffix(" s"),
                    );
                    if response.changed() {
                        session.edit(now, |e| {
                            e.set_overlap_ms(join, (seconds * 1000.0).round() as i64)
                        });
                    }
                    if response.drag_stopped() || response.lost_focus() {
                        session.break_merge();
                    }
                    ui.end_row();
                }
                if transition.kind != TransitionType::Blend {
                    ui.label(text.text("nonstop-editor-join-gap"));
                    let mut seconds = transition.gap_ms as f64 / 1000.0;
                    let response = ui.add(
                        egui::DragValue::new(&mut seconds)
                            .speed(0.05)
                            .range(0.0..=MAX_OVERLAP_MS as f64 / 1000.0)
                            .fixed_decimals(2)
                            .suffix(" s"),
                    );
                    if response.changed() {
                        session
                            .edit(now, |e| e.set_gap_ms(join, (seconds * 1000.0).round() as i64));
                    }
                    if response.drag_stopped() || response.lost_focus() {
                        session.break_merge();
                    }
                    ui.end_row();
                }
            },
        );
    });
    ui.add_space(6.0);

    if transition.kind == TransitionType::Blend {
        build_handoff(ui, session, join, &transition, &layout, now, text);
    } else {
        ui.weak(text.text("nonstop-editor-join-handoff-fixed"));
    }
    ui.add_space(6.0);
    widgets::card(ui, |ui| {
        widgets::section_title(ui, &text.text("nonstop-editor-trial"), "");
        ui.weak(text.text("nonstop-editor-trial-help"));
        let ready = session.can_start();
        ui.horizontal(|ui| {
            let audition = ui
                .add_enabled(ready, egui::Button::new(text.text("nonstop-editor-trial-audition")));
            let audition = if ready {
                audition
            } else {
                audition.on_disabled_hover_text(text.text("nonstop-editor-trial-disabled"))
            };
            if audition.clicked() {
                session.start_trial(TrialKind::Join { join, autoplay: true });
            }
            let play =
                ui.add_enabled(ready, egui::Button::new(text.text("nonstop-editor-trial-play")));
            let play = if ready {
                play
            } else {
                play.on_disabled_hover_text(text.text("nonstop-editor-trial-disabled"))
            };
            if play.clicked() {
                session.start_trial(TrialKind::Join { join, autoplay: false });
            }
        });
        if !ready {
            ui.weak(text.text("nonstop-editor-trial-disabled"));
        }
    });
}

fn build_handoff(
    ui: &mut egui::Ui,
    session: &mut NonstopEditorSession,
    join: usize,
    transition: &MixTransition,
    layout: &bmz_nonstop::plan::Layout,
    now: f64,
    text: Localizer,
) {
    widgets::card(ui, |ui| {
        widgets::section_title(ui, &text.text("nonstop-editor-handoff"), "");
        ui.weak(text.text("nonstop-editor-handoff-help"));
        let (Some(prev), Some(next)) =
            (session.overview(join).cloned(), session.overview(join + 1).cloned())
        else {
            ui.weak(text.text("nonstop-editor-range-loading"));
            return;
        };
        let blocked = session.handoff_blocked(join);
        // 重なりの先頭の時刻 = 次の曲の始まり。各曲の譜面時刻 = 先頭からの時刻 + (先頭の時刻 - offset)
        let start = layout.start.get(join + 1).copied().unwrap_or(0);
        let prev_offset = start - layout.offset.get(join).copied().unwrap_or(0);
        let next_offset = start - layout.offset.get(join + 1).copied().unwrap_or(0);
        let picked = graphs::handoff_graph(
            ui,
            Some(&prev),
            Some(&next),
            prev_offset,
            next_offset,
            transition,
            &blocked,
        );
        if let Some(ms) = picked {
            session.edit(now, |e| e.set_handoff_ms(join, ms));
        }
        if ui.input(|i| i.pointer.any_released()) {
            session.break_merge();
        }
        ui.horizontal(|ui| {
            ui.weak(args1(
                text,
                "nonstop-editor-handoff-at",
                "time",
                text::fmt_ms(transition.effective_handoff_ms()),
            ));
            if !blocked.is_empty() {
                ui.weak(text.text("nonstop-editor-handoff-blocked-help"));
            }
        });
        ui.horizontal(|ui| {
            let legend = |ui: &mut egui::Ui, label: String| {
                ui.weak(label);
            };
            legend(ui, text.text("nonstop-editor-legend-prev"));
            legend(ui, text.text("nonstop-editor-legend-next"));
        });
    });
}

fn build_review(ui: &mut egui::Ui, session: &mut NonstopEditorSession, text: Localizer) {
    widgets::card(ui, |ui| {
        widgets::section_title(ui, &text.text("nonstop-editor-review"), "");
        if session.analyzing() {
            ui.weak(text.text("nonstop-editor-review-checking"));
        }
        let issues: Vec<Issue> = session.review().map(|r| r.issues.clone()).unwrap_or_default();
        if issues.is_empty() && !session.analyzing() {
            ui.label(text.text("nonstop-editor-review-ok"));
        }
        let mut focus = None;
        for issue in &issues {
            let color = if issue.is_error() {
                ui.visuals().error_fg_color
            } else {
                ui.visuals().warn_fg_color
            };
            ui.horizontal(|ui| {
                widgets::pill(
                    ui,
                    &text.text(if issue.is_error() {
                        "nonstop-editor-review-error"
                    } else {
                        "nonstop-editor-review-warning"
                    }),
                    color,
                );
                let place = match Focus::of(issue) {
                    Focus::Set => text.text("nonstop-editor-settings"),
                    Focus::Track(i) => args1(text, "nonstop-editor-place-song", "number", i + 1),
                    Focus::Join(j) => args1(text, "nonstop-editor-place-join", "number", j + 1),
                };
                if ui.link(format!("{place}: {}", text::issue_text(issue, text))).clicked() {
                    focus = Some(Focus::of(issue));
                }
            });
        }
        if let Some(focus) = focus {
            session.select_focus(focus);
        }
    });
}

// ---- ダイアログ ----

fn build_dialogs(ctx: &egui::Context, session: &mut NonstopEditorSession, text: Localizer) {
    match session.confirm().cloned() {
        Some(Confirm::Close) => {
            egui::Window::new(text.text("nonstop-editor-confirm-close-title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(text.text("nonstop-editor-confirm-close"));
                    ui.horizontal(|ui| {
                        if ui
                            .add(widgets::primary_button(
                                ui,
                                &text.text("nonstop-editor-save-close"),
                            ))
                            .clicked()
                        {
                            session.save_and_close(now_ms());
                        }
                        if ui
                            .add(widgets::danger_button(
                                ui,
                                &text.text("nonstop-editor-discard-close"),
                            ))
                            .clicked()
                        {
                            session.discard_and_close();
                        }
                        if ui.button(text.text("nonstop-editor-cancel")).clicked() {
                            session.cancel_confirm();
                        }
                    });
                });
        }
        Some(Confirm::Delete(id)) => {
            egui::Window::new(text.text("nonstop-editor-confirm-delete-title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(args1(text, "nonstop-editor-confirm-delete", "id", id));
                    ui.horizontal(|ui| {
                        if ui
                            .add(widgets::danger_button(ui, &text.text("nonstop-editor-delete")))
                            .clicked()
                        {
                            session.confirm_delete();
                        }
                        if ui.button(text.text("nonstop-editor-cancel")).clicked() {
                            session.cancel_confirm();
                        }
                    });
                });
        }
        None => {}
    }

    if session.draft_offer().is_some() {
        egui::Window::new(text.text("nonstop-editor-draft-title"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(text.text("nonstop-editor-draft-body"));
                ui.horizontal(|ui| {
                    if ui
                        .add(widgets::primary_button(
                            ui,
                            &text.text("nonstop-editor-draft-continue"),
                        ))
                        .clicked()
                    {
                        session.accept_draft();
                    }
                    if ui.button(text.text("nonstop-editor-draft-discard")).clicked() {
                        session.discard_draft();
                    }
                });
            });
    }

    let mut close = false;
    let mut import = None;
    if let Some(buffer) = session.recipe_dialog_mut() {
        egui::Window::new(text.text("nonstop-editor-recipe-title"))
            .collapsible(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(text.text("nonstop-editor-recipe-help"));
                ui.add(
                    egui::TextEdit::multiline(buffer)
                        .desired_rows(8)
                        .desired_width(f32::INFINITY)
                        .code_editor(),
                );
                let parsed = bmz_nonstop::parse_recipe(buffer);
                match &parsed {
                    Ok(recipe) if !buffer.trim().is_empty() => {
                        ui.weak(args1(
                            text,
                            "nonstop-editor-recipe-songs",
                            "count",
                            recipe.tracks.len(),
                        ));
                    }
                    Err(error) if !buffer.trim().is_empty() => {
                        let (message, _) =
                            text::status_text(&Status::RecipeRejected(error.clone()), text);
                        ui.colored_label(ui.visuals().error_fg_color, message);
                    }
                    _ => {}
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            parsed.is_ok() && !buffer.trim().is_empty(),
                            widgets::primary_button(ui, &text.text("nonstop-editor-recipe-import")),
                        )
                        .clicked()
                    {
                        import = Some(buffer.clone());
                    }
                    if ui.button(text.text("nonstop-editor-cancel")).clicked() {
                        close = true;
                    }
                });
            });
    }
    if let Some(recipe) = import {
        let _ = session.import_recipe(&recipe);
        session.close_recipe_dialog();
    } else if close {
        session.close_recipe_dialog();
    }
}
