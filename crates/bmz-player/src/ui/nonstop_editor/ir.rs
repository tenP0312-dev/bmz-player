//! 編集画面の BMS-IR まわり：セットの設定にある「BMS-IR」の欄と、「IR で探す」のページ。

use super::super::{FluentArgs, Localizer, widgets};
use super::{ID_SALT, text};
use crate::ir::nonstop_mix::ListSort;
use crate::nonstop_editor::ir::{Busy, IrNotice};
use crate::nonstop_editor::session::NonstopEditorSession;

fn fmt(text: Localizer, key: &str, set: impl FnOnce(&mut FluentArgs<'static>)) -> String {
    let mut args = FluentArgs::new();
    set(&mut args);
    text.format(key, &args)
}

/// 通知の文章と、失敗かどうか。
pub(super) fn notice_text(notice: &IrNotice, text: Localizer) -> (String, bool) {
    match notice {
        IrNotice::Published { revision } => (
            fmt(text, "nonstop-ir-notice-published", |a| a.set("revision", i64::from(*revision))),
            false,
        ),
        IrNotice::Unpublished => (text.text("nonstop-ir-notice-unpublished"), false),
        IrNotice::Imported { missing } => {
            (fmt(text, "nonstop-ir-notice-imported", |a| a.set("missing", *missing as i64)), false)
        }
        IrNotice::AlreadyImported => (text.text("nonstop-ir-notice-already-imported"), false),
        IrNotice::SaveFirst => (text.text("nonstop-ir-notice-save-first"), true),
        IrNotice::NotShareable(error) => (
            fmt(text, "nonstop-ir-notice-not-shareable", |a| {
                a.set("reason", text.text(crate::nonstop_ir::share_error_key(error)));
            }),
            true,
        ),
        IrNotice::Failed(error) => (text.text(crate::nonstop_ir::error_key(error)), true),
    }
}

fn build_notice(ui: &mut egui::Ui, session: &mut NonstopEditorSession, text: Localizer) {
    let Some(notice) = session.ir().notice().cloned() else {
        return;
    };
    let (message, failed) = notice_text(&notice, text);
    let color = if failed { ui.visuals().error_fg_color } else { widgets::success_color(ui) };
    widgets::notice(ui, &message, color);
    ui.add_space(4.0);
}

/// セットの設定の中の「BMS-IR」の欄。
pub(super) fn build_ir_section(
    ui: &mut egui::Ui,
    session: &mut NonstopEditorSession,
    text: Localizer,
) {
    let Some(plan) = session.plan() else {
        return;
    };
    let link = plan.ir.clone();
    let matches = plan.ir_link_matches_content();
    let busy = session.ir().busy().cloned();
    let working = matches!(busy, Some(Busy::Publishing | Busy::Unpublishing));
    let own = link.as_ref().is_some_and(|l| l.own);
    // 取り込んだだけで編集していないセットは、そのまま出し直せない
    let republishable = !(link.is_some() && !own && matches);
    ui.add_space(8.0);
    widgets::card(ui, |ui| {
        widgets::section_title(ui, &text.text("nonstop-ir-section"), "");
        match &link {
            None => {
                ui.label(text.text("nonstop-ir-state-none"));
            }
            Some(link) if link.own => {
                ui.label(fmt(text, "nonstop-ir-state-own", |a| {
                    a.set("revision", i64::from(link.revision));
                }));
            }
            Some(link) => {
                ui.label(fmt(text, "nonstop-ir-state-imported", |a| {
                    a.set("revision", i64::from(link.revision));
                }));
            }
        }
        if link.is_some() && !matches {
            ui.colored_label(ui.visuals().warn_fg_color, text.text("nonstop-ir-state-changed"));
        }
        ui.weak(text.text("nonstop-ir-help"));
        ui.add_space(4.0);
        build_notice(ui, session, text);
        ui.horizontal_wrapped(|ui| {
            let label = if own {
                text.text("nonstop-ir-publish-new-version")
            } else {
                text.text("nonstop-ir-publish")
            };
            if ui
                .add_enabled(
                    !session.ir().is_busy() && republishable,
                    widgets::primary_button(ui, &label),
                )
                .clicked()
            {
                session.ir_publish();
            }
            if own
                && ui
                    .add_enabled(
                        !session.ir().is_busy(),
                        egui::Button::new(text.text("nonstop-ir-unpublish")),
                    )
                    .clicked()
            {
                session.ir_mut().ask_unpublish();
            }
            if working {
                ui.spinner();
                ui.weak(text.text("nonstop-ir-working"));
            }
        });
    });
}

/// 「公開をやめる」の確認。
pub(super) fn build_ir_dialogs(
    ctx: &egui::Context,
    session: &mut NonstopEditorSession,
    text: Localizer,
) {
    if !session.ir().confirm_unpublish() {
        return;
    }
    egui::Window::new(text.text("nonstop-ir-unpublish-title"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(text.text("nonstop-ir-unpublish-body"));
            ui.horizontal(|ui| {
                if ui.add(widgets::danger_button(ui, &text.text("nonstop-ir-unpublish"))).clicked()
                {
                    session.ir_unpublish();
                    session.ir_mut().cancel_unpublish();
                }
                if ui.button(text.text("nonstop-editor-cancel")).clicked() {
                    session.ir_mut().cancel_unpublish();
                }
            });
        });
}

fn sort_label(sort: ListSort, text: Localizer) -> String {
    text.text(match sort {
        ListSort::New => "nonstop-ir-sort-new",
        ListSort::Popular => "nonstop-ir-sort-popular",
        ListSort::Mine => "nonstop-ir-sort-mine",
    })
}

/// 「IR で探す」のページ。
pub(super) fn build_browse(ui: &mut egui::Ui, session: &mut NonstopEditorSession, text: Localizer) {
    ui.horizontal_wrapped(|ui| {
        if ui.button(text.text("nonstop-editor-back")).clicked() {
            session.close_browse();
        }
        ui.label(egui::RichText::new(text.text("nonstop-ir-browse-title")).strong());
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let mut submit = false;
        let response = ui.add(
            egui::TextEdit::singleline(&mut session.ir_mut().query)
                .hint_text(text.text("nonstop-ir-search-hint"))
                .desired_width(220.0),
        );
        if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            submit = true;
        }
        let mut sort = session.ir().sort;
        egui::ComboBox::from_id_salt((ID_SALT, "ir-sort"))
            .selected_text(sort_label(sort, text))
            .show_ui(ui, |ui| {
                for option in [ListSort::New, ListSort::Popular, ListSort::Mine] {
                    ui.selectable_value(&mut sort, option, sort_label(option, text));
                }
            });
        if sort != session.ir().sort {
            session.ir_mut().sort = sort;
            submit = true;
        }
        if ui
            .add_enabled(
                !session.ir().is_busy(),
                widgets::primary_button(ui, &text.text("nonstop-ir-search")),
            )
            .clicked()
        {
            submit = true;
        }
        if submit {
            session.ir_browse(0);
        }
        if matches!(session.ir().busy(), Some(Busy::Browsing)) {
            ui.spinner();
        }
    });
    ui.add_space(4.0);
    build_notice(ui, session, text);

    let rows = session.ir().rows.clone();
    let importing = match session.ir().busy() {
        Some(Busy::Importing(id)) => Some(id.clone()),
        _ => None,
    };
    let idle = !session.ir().is_busy();
    if rows.is_empty() && idle {
        ui.weak(text.text("nonstop-ir-empty"));
    }
    let height = (ui.available_height() - 36.0).max(120.0);
    egui::ScrollArea::vertical()
        .id_salt((ID_SALT, "ir-browse"))
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for row in &rows {
                let summary = &row.summary;
                widgets::card(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let title = if summary.name.trim().is_empty() {
                            &summary.id
                        } else {
                            &summary.name
                        };
                        ui.label(egui::RichText::new(title).strong());
                        ui.weak(fmt(text, "nonstop-ir-revision", |a| {
                            a.set("revision", i64::from(summary.revision));
                        }));
                        if summary.own {
                            widgets::pill(
                                ui,
                                &text.text("nonstop-ir-own"),
                                widgets::success_color(ui),
                            );
                        }
                        if row.imported {
                            widgets::pill(
                                ui,
                                &text.text("nonstop-ir-imported"),
                                ui.visuals().hyperlink_color,
                            );
                        }
                    });
                    ui.weak(fmt(text, "nonstop-ir-row-meta", |a| {
                        a.set("author", summary.author_name.clone());
                        a.set("songs", i64::from(summary.track_count));
                        a.set("length", text::fmt_len(summary.duration_ms));
                        a.set("plays", i64::try_from(summary.plays).unwrap_or(i64::MAX));
                    }));
                    if !summary.description.trim().is_empty() {
                        ui.label(&summary.description);
                    }
                    let total = row.have.len();
                    let have = row.have_count();
                    let missing: Vec<String> = summary
                        .tracks
                        .iter()
                        .zip(&row.have)
                        .filter(|(_, has)| !**has)
                        .map(|(t, _)| t.title.clone())
                        .collect();
                    let line = fmt(text, "nonstop-ir-have", |a| {
                        a.set("have", have as i64);
                        a.set("total", total as i64);
                    });
                    if missing.is_empty() {
                        ui.colored_label(widgets::success_color(ui), line);
                    } else {
                        ui.colored_label(ui.visuals().warn_fg_color, line);
                        ui.collapsing(text.text("nonstop-ir-missing-title"), |ui| {
                            for title in &missing {
                                ui.label(title);
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        let this = importing.as_deref() == Some(summary.id.as_str());
                        if ui
                            .add_enabled(
                                idle && !row.imported,
                                egui::Button::new(text.text("nonstop-ir-import")),
                            )
                            .clicked()
                        {
                            session.ir_import(&summary.id);
                        }
                        if this {
                            ui.spinner();
                        }
                    });
                });
                ui.add_space(4.0);
            }
        });
    let (page, pages, has_next) =
        (session.ir().page, session.ir().total_pages(), session.ir().has_next());
    ui.horizontal(|ui| {
        if ui
            .add_enabled(idle && page > 0, egui::Button::new(text.text("nonstop-ir-prev")))
            .clicked()
        {
            session.ir_browse(page - 1);
        }
        ui.label(fmt(text, "nonstop-ir-page", |a| {
            a.set("page", i64::from(page) + 1);
            a.set("pages", i64::from(pages));
        }));
        if ui
            .add_enabled(idle && has_next, egui::Button::new(text.text("nonstop-ir-next")))
            .clicked()
        {
            session.ir_browse(page + 1);
        }
    });
}
