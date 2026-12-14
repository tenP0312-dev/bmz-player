//! おまかせ生成のページ（編集画面の右側）。条件・数・作る・できた案・全曲を別の差分に。
//!
//! 状態は `nonstop_editor::auto` / `session`、重い仕事はワーカー。ここは描いて操作を返すだけ。

use bmz_nonstop::difficulty::{LevelBound, Scale};
use bmz_nonstop::{
    Flow, GenerateError, GenreFamily, Notice, ShiftDirection, TransitionType, Usage,
};

use super::super::{FluentArgs, Localizer, widgets};
use super::{ID_SALT, args1, kind_label, text};
use crate::nonstop_editor::auto::AutoMessage;
use crate::nonstop_editor::generate::{
    AutoScope, KEY_MODES, MAX_MINUTES, MIN_MINUTES, ReferenceSong,
};
use crate::nonstop_editor::host::now_ms;
use crate::nonstop_editor::session::NonstopEditorSession;

fn family_key(family: GenreFamily) -> String {
    format!("nonstop-auto-family-{}", family.id().replace('_', "-"))
}

fn seed_now() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    (nanos as u64) ^ ((nanos >> 64) as u64).rotate_left(17)
}

fn flow_label(flow: Flow, text: Localizer) -> String {
    text.text(match flow {
        Flow::Flat => "nonstop-auto-flow-flat",
        Flow::Rising => "nonstop-auto-flow-rising",
        Flow::Falling => "nonstop-auto-flow-falling",
        Flow::Peak => "nonstop-auto-flow-peak",
        Flow::Wave => "nonstop-auto-flow-wave",
    })
}

fn usage_label(usage: Usage, text: Localizer) -> String {
    text.text(match usage {
        Usage::Full => "nonstop-auto-usage-full",
        Usage::Long => "nonstop-auto-usage-long",
        Usage::Short => "nonstop-auto-usage-short",
    })
}

fn scope_label(scope: AutoScope, text: Localizer) -> String {
    text.text(match scope {
        AutoScope::Everything => "nonstop-auto-scope-everything",
        AutoScope::OrderAndJoins => "nonstop-auto-scope-order",
        AutoScope::JoinsOnly => "nonstop-auto-scope-joins",
        AutoScope::Range => "nonstop-auto-scope-range",
    })
}

fn level_editor(ui: &mut egui::Ui, id: &str, bound: &mut LevelBound) {
    egui::ComboBox::from_id_salt((ID_SALT, "auto-scale", id))
        .width(48.0)
        .selected_text(bound.scale.symbol())
        .show_ui(ui, |ui| {
            for scale in [Scale::Normal, Scale::Insane] {
                if ui.selectable_value(&mut bound.scale, scale, scale.symbol()).clicked() {
                    bound.level = bound.level.clamp(1, scale.max_level());
                }
            }
        });
    ui.add(egui::DragValue::new(&mut bound.level).range(1..=bound.scale.max_level()));
}

pub(super) fn build_auto(
    ui: &mut egui::Ui,
    session: &mut NonstopEditorSession,
    now: f64,
    text: Localizer,
) {
    let track_count = session.plan().map_or(0, |p| p.tracks.len());
    let busy = session.auto().busy();

    widgets::card(ui, |ui| {
        ui.label(egui::RichText::new(text.text("nonstop-auto-title")).strong().size(16.0));
        ui.weak(text.text("nonstop-auto-intro"));
    });
    ui.add_space(6.0);

    build_scope(ui, session, track_count, text);
    ui.add_space(6.0);
    build_conditions(ui, session, track_count, text);
    ui.add_space(6.0);
    build_reference(ui, session, text);
    ui.add_space(6.0);
    build_generate(ui, session, busy, text);
    ui.add_space(6.0);
    build_message(ui, session, text);
    build_result(ui, session, now, text);
    ui.add_space(6.0);
    build_shift(ui, session, busy, track_count, text);
}

fn build_scope(
    ui: &mut egui::Ui,
    session: &mut NonstopEditorSession,
    track_count: usize,
    text: Localizer,
) {
    widgets::card(ui, |ui| {
        ui.label(egui::RichText::new(text.text("nonstop-auto-scope")).strong());
        let settings = session.auto_settings_mut();
        for scope in [
            AutoScope::Everything,
            AutoScope::OrderAndJoins,
            AutoScope::JoinsOnly,
            AutoScope::Range,
        ] {
            let enabled = scope == AutoScope::Everything || track_count > 0;
            ui.add_enabled_ui(enabled, |ui| {
                ui.radio_value(&mut settings.scope, scope, scope_label(scope, text));
            });
        }
        if settings.scope == AutoScope::Range && track_count > 0 {
            let last = track_count;
            settings.range_to = settings.range_to.min(last - 1);
            settings.range_from = settings.range_from.min(settings.range_to);
            ui.horizontal(|ui| {
                ui.label(text.text("nonstop-auto-range-from"));
                let mut from = settings.range_from + 1;
                ui.add(egui::DragValue::new(&mut from).range(1..=last));
                ui.label(text.text("nonstop-auto-range-to"));
                let mut to = settings.range_to + 1;
                ui.add(egui::DragValue::new(&mut to).range(1..=last));
                settings.range_from = from - 1;
                settings.range_to = (to - 1).max(settings.range_from);
            });
        }
        if settings.scope == AutoScope::Everything && track_count > 0 {
            ui.weak(text.text("nonstop-auto-scope-new-set"));
        }
        if track_count == 0 {
            ui.weak(text.text("nonstop-auto-need-songs"));
        }
        ui.weak(text.text("nonstop-auto-lock-hint"));
    });
}

fn build_conditions(
    ui: &mut egui::Ui,
    session: &mut NonstopEditorSession,
    track_count: usize,
    text: Localizer,
) {
    let count = session.auto().count();
    let counting = session.auto().counting();
    let scope = session.auto().settings.scope;
    widgets::card(ui, |ui| {
        let settings = session.auto_settings_mut();
        egui::Grid::new((ID_SALT, "auto-grid")).num_columns(2).spacing([12.0, 8.0]).show(
            ui,
            |ui| {
                if track_count == 0 {
                    ui.label(text.text("nonstop-auto-key-mode"));
                    egui::ComboBox::from_id_salt((ID_SALT, "auto-key"))
                        .selected_text(settings.key_mode.as_str())
                        .show_ui(ui, |ui| {
                            for mode in KEY_MODES {
                                ui.selectable_value(&mut settings.key_mode, mode, mode.as_str());
                            }
                        });
                    ui.end_row();
                }
                if scope == AutoScope::Everything || scope == AutoScope::Range {
                    ui.label(text.text("nonstop-auto-length"));
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut settings.minutes)
                                .range(MIN_MINUTES..=MAX_MINUTES),
                        );
                        ui.label(text.text("nonstop-auto-minutes"));
                    });
                    ui.end_row();

                    ui.label(text.text("nonstop-auto-genre"));
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            for family in GenreFamily::ALL {
                                let on = settings.families.contains(&family);
                                if ui.selectable_label(on, text.text(&family_key(family))).clicked()
                                {
                                    if on {
                                        settings.families.retain(|f| *f != family);
                                    } else {
                                        settings.families.push(family);
                                    }
                                }
                            }
                        });
                        ui.add(
                            egui::TextEdit::singleline(&mut settings.genre_text)
                                .hint_text(text.text("nonstop-auto-genre-text"))
                                .desired_width(260.0),
                        );
                        ui.checkbox(
                            &mut settings.near_genres,
                            text.text("nonstop-auto-genre-near"),
                        );
                    });
                    ui.end_row();

                    ui.label(text.text("nonstop-auto-level"));
                    ui.vertical(|ui| {
                        ui.checkbox(
                            &mut settings.level_enabled,
                            text.text("nonstop-auto-level-on"),
                        );
                        if settings.level_enabled {
                            ui.horizontal(|ui| {
                                level_editor(ui, "low", &mut settings.level_low);
                                ui.label("–");
                                level_editor(ui, "high", &mut settings.level_high);
                            });
                        }
                    });
                    ui.end_row();

                    ui.label(text.text("nonstop-auto-flow"));
                    egui::ComboBox::from_id_salt((ID_SALT, "auto-flow"))
                        .selected_text(flow_label(settings.flow, text))
                        .show_ui(ui, |ui| {
                            for flow in
                                [Flow::Flat, Flow::Rising, Flow::Falling, Flow::Peak, Flow::Wave]
                            {
                                ui.selectable_value(
                                    &mut settings.flow,
                                    flow,
                                    flow_label(flow, text),
                                );
                            }
                        });
                    ui.end_row();
                }

                ui.label(text.text("nonstop-auto-usage"));
                egui::ComboBox::from_id_salt((ID_SALT, "auto-usage"))
                    .selected_text(usage_label(settings.usage, text))
                    .show_ui(ui, |ui| {
                        for usage in [Usage::Full, Usage::Long, Usage::Short] {
                            ui.selectable_value(
                                &mut settings.usage,
                                usage,
                                usage_label(usage, text),
                            );
                        }
                    });
                ui.end_row();

                ui.label(text.text("nonstop-auto-blend-bars"));
                ui.add(egui::DragValue::new(&mut settings.blend_bars).range(2..=32));
                ui.end_row();

                ui.label(text.text("nonstop-auto-joins-allowed"));
                ui.horizontal(|ui| {
                    ui.checkbox(&mut settings.allow_blend, kind_label(TransitionType::Blend, text));
                    ui.checkbox(
                        &mut settings.allow_fade,
                        kind_label(TransitionType::FadeOut, text),
                    );
                    ui.checkbox(&mut settings.allow_cut, kind_label(TransitionType::Cut, text));
                });
                ui.end_row();

                ui.label(text.text("nonstop-auto-variety"));
                ui.add(egui::Slider::new(&mut settings.variety, 0.0..=1.0).show_value(false));
                ui.end_row();
            },
        );
        if scope == AutoScope::Everything || scope == AutoScope::Range {
            ui.separator();
            match (counting, count) {
                (_, Some(summary)) => {
                    let mut args = FluentArgs::new();
                    args.set("matching", summary.matching as i64);
                    args.set("total", summary.total as i64);
                    ui.label(text.format("nonstop-auto-count", &args));
                    if counting {
                        ui.weak(text.text("nonstop-auto-counting"));
                    }
                }
                (true, None) => {
                    ui.weak(text.text("nonstop-auto-counting"));
                }
                (false, None) => {}
            }
        }
    });
}

fn build_reference(ui: &mut egui::Ui, session: &mut NonstopEditorSession, text: Localizer) {
    if session.auto().settings.scope != AutoScope::Everything {
        return;
    }
    widgets::card(ui, |ui| {
        ui.label(egui::RichText::new(text.text("nonstop-auto-reference")).strong());
        match session.auto().settings.reference.clone() {
            Some(reference) => {
                ui.horizontal(|ui| {
                    ui.label(&reference.title);
                    if ui.button(text.text("nonstop-auto-reference-clear")).clicked() {
                        session.auto_settings_mut().reference = None;
                    }
                });
            }
            None => {
                ui.weak(text.text("nonstop-auto-reference-none"));
            }
        }
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(session.search_query_mut())
                    .hint_text(text.text("nonstop-auto-reference-search"))
                    .desired_width(220.0),
            );
            let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button(text.text("nonstop-editor-search")).clicked() || enter {
                session.search();
            }
        });
        let results: Vec<_> = session.search_results().iter().take(8).cloned().collect();
        for candidate in results {
            ui.horizontal(|ui| {
                if ui.button(text.text("nonstop-auto-reference-use")).clicked() {
                    session.auto_settings_mut().reference = Some(ReferenceSong {
                        sha256: candidate.sha256.clone(),
                        title: candidate.title.clone(),
                    });
                }
                ui.label(super::candidate_label(&candidate));
            });
        }
    });
}

fn build_generate(
    ui: &mut egui::Ui,
    session: &mut NonstopEditorSession,
    busy: bool,
    text: Localizer,
) {
    ui.horizontal(|ui| {
        if busy {
            ui.spinner();
            ui.label(text.text("nonstop-auto-working"));
            if ui.button(text.text("nonstop-auto-cancel")).clicked() {
                session.auto_cancel();
            }
        } else if ui.add(widgets::primary_button(ui, &text.text("nonstop-auto-generate"))).clicked()
        {
            session.auto_generate(seed_now());
        }
    });
}

fn notice_text(notice: &Notice, text: Localizer) -> String {
    match notice {
        Notice::GenreWidenedToNear => text.text("nonstop-auto-notice-genre-near"),
        Notice::GenreIgnored => text.text("nonstop-auto-notice-genre-ignored"),
        Notice::LevelWidened { by } => {
            args1(text, "nonstop-auto-notice-level", "by", i64::from(*by))
        }
        Notice::ShorterThanTarget { actual_ms, target_ms } => {
            let mut args = FluentArgs::new();
            args.set("actual", text::fmt_len(*actual_ms));
            args.set("target", text::fmt_len(*target_ms));
            text.format("nonstop-auto-notice-shorter", &args)
        }
        Notice::SlotKept { index } => {
            args1(text, "nonstop-auto-notice-slot-kept", "number", (*index + 1) as i64)
        }
        Notice::ReferenceUnusable => text.text("nonstop-auto-notice-reference"),
        Notice::SongDropped { title } => {
            args1(text, "nonstop-auto-notice-dropped", "title", title.clone())
        }
        Notice::JoinNeedsAttention { join } => {
            args1(text, "nonstop-auto-notice-join", "number", (*join + 1) as i64)
        }
    }
}

fn error_text(error: &GenerateError, text: Localizer) -> String {
    match error {
        GenerateError::NoSongs => text.text("nonstop-auto-error-no-songs"),
        GenerateError::Cancelled => text.text("nonstop-auto-error-cancelled"),
        GenerateError::EmptySet => text.text("nonstop-auto-need-songs"),
        GenerateError::BadRange { .. } => text.text("nonstop-auto-msg-bad-range"),
        GenerateError::FixedSongUnavailable(title) => {
            args1(text, "nonstop-auto-error-fixed", "title", title.clone())
        }
    }
}

fn build_message(ui: &mut egui::Ui, session: &mut NonstopEditorSession, text: Localizer) {
    let Some(message) = session.auto().message().cloned() else {
        return;
    };
    let (body, failure) = match &message {
        AutoMessage::Failed(error) => (error_text(error, text), true),
        AutoMessage::LibraryFailed(error) => {
            (args1(text, "nonstop-auto-msg-library", "error", error.clone()), true)
        }
        AutoMessage::Stale => (text.text("nonstop-auto-msg-stale"), true),
        AutoMessage::NeedSongs => (text.text("nonstop-auto-need-songs"), true),
        AutoMessage::BadRange => (text.text("nonstop-auto-msg-bad-range"), true),
        AutoMessage::Applied => (text.text("nonstop-auto-msg-applied"), false),
        AutoMessage::AppliedAsNewSet => (text.text("nonstop-auto-msg-applied-new"), false),
        AutoMessage::Shifted { direction, changed, unchanged } => {
            let mut args = FluentArgs::new();
            args.set("changed", *changed as i64);
            args.set("unchanged", *unchanged as i64);
            let key = match direction {
                ShiftDirection::Easier => "nonstop-auto-msg-shifted-easier",
                ShiftDirection::Harder => "nonstop-auto-msg-shifted-harder",
            };
            (text.format(key, &args), *changed == 0)
        }
    };
    let color = if failure { ui.visuals().error_fg_color } else { widgets::success_color(ui) };
    ui.horizontal(|ui| {
        widgets::notice(ui, &body, color);
        if ui.small_button("×").clicked() {
            session.clear_auto_message();
        }
    });
}

fn build_result(ui: &mut egui::Ui, session: &mut NonstopEditorSession, now: f64, text: Localizer) {
    let Some(result) = session.auto().result().cloned() else {
        return;
    };
    let generated = &result.generated;
    let plan = &generated.plan;
    widgets::card(ui, |ui| {
        ui.label(egui::RichText::new(text.text("nonstop-auto-result")).strong());
        let mut args = FluentArgs::new();
        args.set("songs", plan.tracks.len() as i64);
        ui.label(text.format("nonstop-auto-result-songs", &args));
        for notice in &generated.notices {
            widgets::notice(ui, &notice_text(notice, text), ui.visuals().warn_fg_color);
        }
        if !generated.issues.is_empty() {
            widgets::notice(
                ui,
                &args1(text, "nonstop-auto-issues", "count", generated.issues.len() as i64),
                ui.visuals().warn_fg_color,
            );
        }
        ui.separator();
        let joins = plan.effective_transitions();
        for (i, track) in plan.tracks.iter().enumerate() {
            let axis = generated.difficulties.get(i).copied().unwrap_or(f64::NAN);
            let level = bmz_nonstop::difficulty::label(axis);
            let lock = if track.lock_song { " 🔒" } else { "" };
            ui.label(format!(
                "{}. {}  [{}]  {}{}",
                i + 1,
                track.display_title(),
                track.genre,
                level,
                lock
            ));
            if let Some(join) = joins.get(i) {
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.weak(format!("↓ {}", kind_label(join.kind, text)));
                });
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            let key = if generated.makes_new_set {
                "nonstop-auto-apply-new"
            } else {
                "nonstop-auto-apply"
            };
            if ui.add(widgets::primary_button(ui, &text.text(key))).clicked() {
                session.auto_apply(now, now_ms());
            }
            if ui.button(text.text("nonstop-auto-discard")).clicked() {
                session.auto_discard();
            }
        });
        if generated.makes_new_set {
            ui.weak(text.text("nonstop-auto-apply-new-hint"));
        } else {
            ui.weak(text.text("nonstop-auto-apply-hint"));
        }
    });
}

fn build_shift(
    ui: &mut egui::Ui,
    session: &mut NonstopEditorSession,
    busy: bool,
    track_count: usize,
    text: Localizer,
) {
    widgets::card(ui, |ui| {
        ui.label(egui::RichText::new(text.text("nonstop-auto-shift")).strong());
        ui.weak(text.text("nonstop-auto-shift-hint"));
        ui.horizontal(|ui| {
            let enabled = !busy && track_count > 0;
            if ui
                .add_enabled(enabled, egui::Button::new(text.text("nonstop-auto-shift-easier")))
                .clicked()
            {
                session.auto_shift(ShiftDirection::Easier);
            }
            if ui
                .add_enabled(enabled, egui::Button::new(text.text("nonstop-auto-shift-harder")))
                .clicked()
            {
                session.auto_shift(ShiftDirection::Harder);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{AppLocale, Localizer};

    /// このファイルと本体が使う `nonstop-auto-*` / `nonstop-editor-lock-*` のキーを全て拾う。
    fn used_keys() -> Vec<String> {
        let mut keys = Vec::new();
        for source in [include_str!("auto.rs"), include_str!("../nonstop_editor.rs")] {
            let mut rest = source;
            while let Some(at) = rest.find("\"nonstop-") {
                let tail = &rest[at + 1..];
                let end = tail.find('"').unwrap_or(tail.len());
                let key = &tail[..end];
                if (key.starts_with("nonstop-auto-") || key.starts_with("nonstop-editor-lock-"))
                    && key.chars().all(|c| c.is_ascii_lowercase() || c == '-')
                    && !key.ends_with('-')
                {
                    keys.push(key.to_string());
                }
                rest = &tail[end..];
            }
        }
        keys.sort();
        keys.dedup();
        keys
    }

    #[test]
    fn every_text_key_the_page_uses_exists_in_every_language() {
        let mut keys = used_keys();
        keys.extend(GenreFamily::ALL.iter().map(|f| family_key(*f)));
        assert!(keys.len() > 60, "{}", keys.len());
        for locale in AppLocale::SUPPORTED {
            let text = Localizer::new(locale);
            for key in &keys {
                assert_ne!(text.text(key), *key, "{}: {key}", locale.code());
            }
        }
    }
}
