//! IR 設定の「BMS-IR Arena」パネル。
//!
//! 「Arena を開く」を押したときだけ Arena が動き出し、「閉じる」で止まります。
//! feature `arena` が OFF のビルドでは、何も描かない。

use super::*;

#[cfg(feature = "arena")]
pub(super) fn build_arena_section(
    ui: &mut egui::Ui,
    arena: &mut crate::arena::ArenaSlot,
    profile: &ProfileConfig,
    profile_root: &std::path::Path,
    text: Localizer,
) {
    use crate::arena::OpenError;
    use bmz_bmsir_arena::{ConnectionStatus, DisconnectReason};

    SettingsSection::new(SettingsPage::Ir, tr!(text, "arena-title"))
        .info(tr!(text, "arena-title"), "arena-help")
        .scope(tr!(text, "settings-scope-profile"))
        .id_salt("profile_arena")
        .show(
        ui,
        |ui| {
            ui.label(tr!(text, "arena-help"));
            let Some(panel) = arena.panel() else {
                // 閉じている。ログインの読み込みも接続も、ボタンを押すまで起こらない。
                if ui.button(tr!(text, "arena-open")).clicked() {
                    let _ = arena.open(profile_root, &profile.id, profile.play.rule_mode);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr!(text, "arena-status"));
                    match arena.last_error() {
                        None => {
                            ui.label(tr!(text, "arena-status-closed"));
                        }
                        Some(error) => {
                            let message = match error {
                                OpenError::NoCredentials => tr!(text, "arena-status-no-credentials"),
                                OpenError::UnsupportedRule => {
                                    tr!(text, "arena-status-unsupported-rule")
                                }
                                OpenError::EndpointRefused => {
                                    tr!(text, "arena-open-endpoint-refused")
                                }
                                OpenError::StartFailed => tr!(text, "arena-open-start-failed"),
                            };
                            ui.colored_label(PROBLEM_COLOR, message);
                        }
                    }
                });
                return;
            };

            if ui.button(tr!(text, "arena-connection-close")).clicked() {
                arena.close();
                return;
            }
            let (status_text, is_problem) = match panel.status {
                ConnectionStatus::Connecting => (tr!(text, "arena-status-connecting"), false),
                ConnectionStatus::Connected => (tr!(text, "arena-status-connected"), false),
                ConnectionStatus::Reconnecting => {
                    let seconds = panel
                        .retry_at_unix
                        .map(|at| (at - unix_now()).max(0.0).ceil() as u64)
                        .unwrap_or(0);
                    let reason = match panel.last_disconnect {
                        Some(DisconnectReason::IdleTimeout) => tr!(text, "arena-reason-idle"),
                        _ => tr!(text, "arena-reason-lost"),
                    };
                    (
                        tr!(text, "arena-status-reconnecting", "seconds" => seconds, "reason" => reason),
                        true,
                    )
                }
                ConnectionStatus::Refused(kind) => (refusal_text(text, kind), true),
                ConnectionStatus::Replaced => (tr!(text, "arena-status-replaced"), true),
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!(text, "arena-status"));
                if is_problem {
                    ui.colored_label(PROBLEM_COLOR, status_text);
                } else {
                    ui.label(status_text);
                }
            });
            let refused = matches!(panel.status, ConnectionStatus::Refused(_));
            if refused && let Some(notice) = &panel.notice {
                build_refusal_detail(ui, text, &notice.code);
            }
            if matches!(panel.status, ConnectionStatus::Refused(_) | ConnectionStatus::Replaced)
                && reconnect_button(ui, text)
            {
                arena.reconnect();
            }
            if !refused && let Some(notice) = &panel.notice {
                ui.label(tr!(text, "arena-notice", "code" => notice.code.as_str()));
            }
            if panel.status == ConnectionStatus::Connected {
                if let (Some(offset), Some(round_trip)) =
                    (panel.clock_offset_secs, panel.round_trip_secs)
                {
                    ui.label(tr!(
                        text,
                        "arena-clock",
                        "offset" => format!("{:+.0}", offset * 1000.0),
                        "rtt" => format!("{:.0}", round_trip * 1000.0)
                    ));
                }
                if let Some(player) = panel.player {
                    if let Some(rating) = player.rating {
                        ui.label(tr!(text, "arena-rating", "rating" => rating));
                    }
                    if let Some(matches) = player.matches_played {
                        ui.label(tr!(text, "arena-matches-played", "count" => matches));
                    }
                }
                if panel.active_match_id.is_some() {
                    ui.label(tr!(text, "arena-active-match"));
                }
            }
        },
    );
}

/// The colour of a connection problem.
#[cfg(feature = "arena")]
const PROBLEM_COLOR: egui::Color32 = egui::Color32::from_rgb(0xe0, 0x8a, 0x2e);

/// A refusal as the select-screen panel shows it: the reason, the code with the
/// build, and the reconnect button. Returns true when the button was pressed.
/// The BMZ menu draws the same parts around its status line.
#[cfg(feature = "arena")]
pub(super) fn build_refusal(
    ui: &mut egui::Ui,
    text: Localizer,
    kind: bmz_bmsir_arena::RefusalKind,
    code: Option<&str>,
) -> bool {
    ui.colored_label(PROBLEM_COLOR, refusal_text(text, kind));
    if let Some(code) = code {
        build_refusal_detail(ui, text, code);
    }
    reconnect_button(ui, text)
}

#[cfg(feature = "arena")]
fn build_refusal_detail(ui: &mut egui::Ui, text: Localizer, code: &str) {
    ui.label(refusal_detail(text, code, env!("BMZ_BUILD_COMMIT")));
}

#[cfg(feature = "arena")]
fn reconnect_button(ui: &mut egui::Ui, text: Localizer) -> bool {
    ui.button(tr!(text, "arena-reconnect")).clicked()
}

/// The sentence for a refusal.
#[cfg(feature = "arena")]
fn refusal_text(text: Localizer, kind: bmz_bmsir_arena::RefusalKind) -> String {
    use bmz_bmsir_arena::RefusalKind;
    match kind {
        RefusalKind::ProtocolMismatch => tr!(text, "arena-status-refused-protocol"),
        RefusalKind::NotAllowed => tr!(text, "arena-status-refused-not-allowed"),
        RefusalKind::AuthenticationFailed => tr!(text, "arena-status-refused-auth"),
        RefusalKind::FlavorConflict => tr!(text, "arena-status-refused-conflict"),
    }
}

/// The refusal code and the short build identifier, so a screenshot is enough to
/// find the cause. Nothing about the account belongs here.
#[cfg(feature = "arena")]
fn refusal_detail(text: Localizer, code: &str, build_hash: &str) -> String {
    tr!(
        text,
        "arena-refusal-detail",
        "code" => code,
        "build" => bmz_bmsir_arena::short_build_hash(build_hash)
    )
}

#[cfg(feature = "arena")]
fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64())
}

#[cfg(not(feature = "arena"))]
pub(super) fn build_arena_section(
    _ui: &mut egui::Ui,
    _arena: &mut crate::arena::ArenaSlot,
    _profile: &ProfileConfig,
    _profile_root: &std::path::Path,
    _text: Localizer,
) {
}

#[cfg(all(test, feature = "arena"))]
mod tests {
    use super::*;
    use crate::i18n::AppLocale;
    use bmz_bmsir_arena::RefusalKind;

    const LOCALES: [AppLocale; 6] = [
        AppLocale::Ja,
        AppLocale::En,
        AppLocale::Ko,
        AppLocale::ZhCn,
        AppLocale::ZhTw,
        AppLocale::ZhHk,
    ];

    #[test]
    fn every_refusal_has_its_own_sentence_and_shows_code_and_short_build() {
        let kinds = [
            RefusalKind::ProtocolMismatch,
            RefusalKind::NotAllowed,
            RefusalKind::AuthenticationFailed,
            RefusalKind::FlavorConflict,
        ];
        for locale in LOCALES {
            let text = Localizer::new(locale);
            let sentences: std::collections::BTreeSet<_> =
                kinds.iter().map(|kind| refusal_text(text, *kind)).collect();
            assert_eq!(sentences.len(), kinds.len(), "{locale:?}");
            assert!(sentences.iter().all(|line| !line.starts_with("arena-")), "{locale:?}");
            let detail = refusal_detail(text, "unsupported_build", "0123456789abcdef");
            assert!(detail.contains("unsupported_build"), "{locale:?} {detail}");
            assert!(detail.contains("0123456"), "{locale:?} {detail}");
            assert!(!detail.contains("01234567"), "{locale:?} {detail}");
            assert!(refusal_detail(text, "unsupported_build", "abc").contains("abc"));
        }
    }
}
