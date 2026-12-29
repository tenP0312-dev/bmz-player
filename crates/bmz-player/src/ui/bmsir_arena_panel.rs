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
    use bmz_bmsir_arena::{ConnectionStatus, DisconnectReason, RefusalKind};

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
                            ui.colored_label(egui::Color32::from_rgb(0xe0, 0x8a, 0x2e), message);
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
                ConnectionStatus::Refused(RefusalKind::UpdateRequired) => {
                    (tr!(text, "arena-status-refused-update"), true)
                }
                ConnectionStatus::Refused(RefusalKind::AuthenticationFailed) => {
                    (tr!(text, "arena-status-refused-auth"), true)
                }
                ConnectionStatus::Refused(RefusalKind::FlavorConflict) => {
                    (tr!(text, "arena-status-refused-conflict"), true)
                }
                ConnectionStatus::Replaced => (tr!(text, "arena-status-replaced"), true),
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!(text, "arena-status"));
                if is_problem {
                    ui.colored_label(egui::Color32::from_rgb(0xe0, 0x8a, 0x2e), status_text);
                } else {
                    ui.label(status_text);
                }
            });
            if matches!(panel.status, ConnectionStatus::Refused(_) | ConnectionStatus::Replaced)
                && ui.button(tr!(text, "arena-reconnect")).clicked()
            {
                arena.reconnect();
            }
            if let Some(notice) = &panel.notice {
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
