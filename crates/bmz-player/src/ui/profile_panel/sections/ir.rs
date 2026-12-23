use super::ir_site::{build_ir_notices_row, build_ir_site_section};
use super::*;

pub(in crate::ui::profile_panel) fn build_profile_ir_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    let profile = &mut *section.profile;
    let unrestricted = section.unrestricted;
    let text = section.text;
    let ir_login = &mut *section.ir_login;
    let ir_device_key = &mut *section.ir_device_key;
    let ir_manual = &mut *section.ir_manual;
    let profile_root = section.profile_root;
    let locale_is_ja = profile.ui.locale() == crate::i18n::AppLocale::Ja;
    SettingsSection::new(SettingsPage::Ir, tr!(text, "profile-ir-title"))
        .info(tr!(text, "profile-ir-title"), "settings-info-ir")
        .scope(tr!(text, "settings-scope-profile"))
        .id_salt("profile_ir")
        .show(ui, |ui| {
            if !unrestricted {
                ui.disable();
            }
            if profile.ir.normalize_builtin_providers() {
                section.save_clicked = true;
            }
            sync_ir_provider_roles(&mut profile.ir);
            let primary_options: Vec<_> = profile
                .ir
                .providers
                .iter()
                .filter_map(|provider| {
                    crate::ir::provider_key::configured_provider_key(provider).map(|provider_key| {
                        (
                            provider_key.to_string(),
                            ir_primary_provider_label(provider, provider_key),
                        )
                    })
                })
                .collect();
            let mut selected_primary = profile.ir.primary_provider.clone();
            let selected_primary_text = primary_options
                .iter()
                .find(|(provider_key, _)| provider_key == &profile.ir.primary_provider)
                .map(|(_, label)| label.clone())
                .unwrap_or_else(|| {
                    if profile.ir.primary_provider.is_empty() {
                        tr!(text, "profile-ir-unset")
                    } else {
                        profile.ir.primary_provider.clone()
                    }
                });
            egui::ComboBox::new("profile_primary_ir", tr!(text, "profile-ir-primary"))
                .selected_text(selected_primary_text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut selected_primary,
                        String::new(),
                        tr!(text, "profile-ir-unset"),
                    );
                    for (provider_key, label) in &primary_options {
                        ui.selectable_value(&mut selected_primary, provider_key.clone(), label);
                    }
                });
            if selected_primary != profile.ir.primary_provider {
                profile.ir.primary_provider = selected_primary;
                sync_ir_provider_roles(&mut profile.ir);
                section.save_clicked = true;
            }
            ui.checkbox(
                &mut profile.ir.prefetch_global_ranking_on_score_submit,
                tr!(text, "profile-ir-prefetch-global"),
            );
            egui::ComboBox::new(
                "profile_ir_credential_store",
                tr!(text, "profile-ir-credential-store"),
            )
            .selected_text(match profile.ir.credential_store {
                IrCredentialStoreConfig::File => tr!(text, "profile-ir-credential-file"),
                IrCredentialStoreConfig::Os => tr!(text, "profile-ir-credential-os"),
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut profile.ir.credential_store,
                    IrCredentialStoreConfig::File,
                    tr!(text, "profile-ir-credential-file"),
                );
                ui.selectable_value(
                    &mut profile.ir.credential_store,
                    IrCredentialStoreConfig::Os,
                    tr!(text, "profile-ir-credential-os"),
                );
            });
            ui.checkbox(
                &mut profile.ir.prefetch_rival_ranking_on_score_submit,
                tr!(text, "profile-ir-prefetch-rival"),
            );
            ui.checkbox(&mut profile.ui.ir_connect_hint, tr!(text, "profile-ir-connect-hint"))
                .info(tr!(text, "profile-ir-connect-hint"), "profile-ir-connect-hint-help");
            let mut remove_index = None;
            let credential_store = profile.ir.credential_store;
            for (index, provider) in profile.ir.providers.iter_mut().enumerate() {
                ui.push_id(("ir_provider", index), |ui| {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut provider.enabled, "");
                        ui.label(tr!(text, "profile-ir-provider", "number" => index + 1));
                        // Kept from upstream; no deletable provider exists in this fork.
                        if index >= BUILTIN_IR_PROVIDER_COUNT
                            && ui.button(tr!(text, "common-delete")).clicked()
                        {
                            remove_index = Some(index);
                        }
                    });
                    let provider_key = crate::ir::provider_key::configured_provider_key(provider)
                        .map(str::to_string);
                    let logged_in = provider_key.as_deref().is_some_and(|key| {
                        ir_login.is_signed_in(
                            index,
                            profile_root,
                            key,
                            &provider.base_url,
                            credential_store,
                        )
                    });
                    // BMS-IR fork: the only provider is BMS-IR with a fixed endpoint.
                    ui.horizontal(|ui| {
                        ui.label(tr!(text, "profile-ir-provider-kind"));
                        ui.label(tr!(text, "profile-ir-provider-bms-ir"));
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr!(text, "profile-ir-base-url"));
                        ui.add_enabled(
                            false,
                            egui::TextEdit::singleline(&mut provider.base_url).desired_width(300.0),
                        );
                        ui.hyperlink_to(
                            tr!(text, "profile-ir-open-browser"),
                            provider.base_url.clone(),
                        );
                    });
                    let row_target = IrProviderUiTarget::new(
                        provider.provider.clone(),
                        provider.base_url.clone(),
                    );
                    let is_bms_ir = crate::ir::bms_ir::is_bms_ir_config(provider);
                    let is_bokutachi = crate::ir::bokutachi::is_config(provider);
                    if is_bokutachi {
                        ui.small(tr!(text, "profile-ir-bokutachi-help"));
                    }
                    let is_rian = crate::ir::rian_ir::is_rian_ir_config(provider);
                    if index >= BUILTIN_IR_PROVIDER_COUNT {
                        let provider_key_text = provider_key
                            .clone()
                            .unwrap_or_else(|| tr!(text, "profile-ir-key-after-login"));
                        ui.horizontal(|ui| {
                            ui.label("Key");
                            ui.monospace(&provider_key_text);
                        });
                    }
                    if logged_in {
                        let display_name = if !provider.account_display_name.trim().is_empty() {
                            provider.account_display_name.trim()
                        } else if !provider.account_id.trim().is_empty() {
                            provider.account_id.trim()
                        } else {
                            provider_key.as_deref().unwrap_or_default()
                        };
                        ui.label(tr!(
                            text,
                            "profile-ir-logged-in",
                            "display_name" => display_name,
                        ));
                        if is_bokutachi
                            && ui
                                .add_enabled(
                                    !ir_login.busy,
                                    egui::Button::new(tr!(text, "profile-ir-check-key")),
                                )
                                .clicked()
                        {
                            let loaded = crate::ir::credentials::load_credentials(
                                profile_root,
                                provider_key.as_deref().unwrap_or_default(),
                                &provider.base_url,
                            );
                            match loaded {
                                Ok(Some(credentials)) => {
                                    ir_login.provider_form_mut(index).api_key =
                                        credentials.access_token;
                                    ir_login.start_login(
                                        index,
                                        profile_root.to_path_buf(),
                                        provider.provider.clone(),
                                        provider.base_url.clone(),
                                    );
                                }
                                error => {
                                    ir_login.message = Some(IrProviderUiMessage {
                                        provider_index: Some(index),
                                        target: row_target.clone(),
                                        ok: false,
                                        text: error
                                            .err()
                                            .map(|e| e.to_string())
                                            .unwrap_or_else(|| tr!(text, "profile-ir-api-key")),
                                    });
                                }
                            }
                        }
                        let label = if is_bokutachi {
                            tr!(text, "profile-ir-delete-key")
                        } else {
                            tr!(text, "profile-ir-logout")
                        };
                        if ui.add_enabled(!ir_login.busy, egui::Button::new(label)).clicked() {
                            ir_login.pending_logout = Some((index, row_target.clone()));
                        }
                    } else {
                        let form = ir_login.provider_form_mut(index);
                        if is_bokutachi {
                            ui.horizontal(|ui| {
                                ui.label(tr!(text, "profile-ir-api-key"));
                                ui.add(
                                    egui::TextEdit::singleline(&mut form.api_key).password(true),
                                );
                            });
                        } else {
                            ui.horizontal(|ui| {
                                ui.label(if is_rian || is_bms_ir {
                                    tr!(text, "profile-ir-login-id")
                                } else {
                                    tr!(text, "profile-ir-email")
                                });
                                ui.text_edit_singleline(&mut form.email);
                            });
                            ui.horizontal(|ui| {
                                ui.label(if is_bms_ir {
                                    tr!(text, "profile-ir-game-token")
                                } else {
                                    tr!(text, "profile-ir-password")
                                });
                                ui.add(
                                    egui::TextEdit::singleline(&mut form.password).password(true),
                                );
                            });
                        }
                        if is_bms_ir {
                            ui.small(tr!(text, "profile-ir-bms-ir-help"));
                        }
                        if is_bms_ir {
                            show_register_section(
                                ui,
                                text,
                                ir_login,
                                index,
                                profile_root,
                                &provider.provider,
                                &provider.base_url,
                                locale_is_ja,
                            );
                        }
                        let form = ir_login.provider_form_mut(index);
                        let credentials_ready = if is_bokutachi {
                            !form.api_key.trim().is_empty()
                        } else {
                            !form.email.is_empty() && !form.password.is_empty()
                        };
                        let can_login = !ir_login.busy
                            && normalized_ir_base_url(&provider.base_url).is_some()
                            && credentials_ready;
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    can_login,
                                    egui::Button::new(if is_bokutachi {
                                        tr!(text, "profile-ir-validate-key")
                                    } else {
                                        tr!(text, "profile-ir-login")
                                    }),
                                )
                                .clicked()
                            {
                                ir_login.start_login(
                                    index,
                                    profile_root.to_path_buf(),
                                    provider.provider.clone(),
                                    provider.base_url.clone(),
                                );
                            }
                            let login_busy = ir_login.busy_form_index == Some(index)
                                && ir_login.busy_target.as_ref().is_some_and(|target| {
                                    target.matches(&provider.provider, &provider.base_url)
                                });
                            if login_busy {
                                ui.spinner();
                            }
                        });
                    }
                    if let Some(message) = &ir_login.message
                        && message.matches(index, &provider.provider, &provider.base_url)
                        && (is_bokutachi || !logged_in || !message.ok)
                    {
                        let color = if message.ok {
                            egui::Color32::LIGHT_GREEN
                        } else {
                            egui::Color32::LIGHT_RED
                        };
                        ui.colored_label(color, message.text.clone());
                    }
                    if logged_in {
                        ui.horizontal(|ui| {
                            let busy = ir_device_key.is_busy_for(
                                index,
                                provider_key.as_deref(),
                                &provider.provider,
                                &provider.base_url,
                            );
                            let can_rotate = !busy
                                && !provider.base_url.is_empty()
                                && provider_key.is_some()
                                && !is_rian
                                && !is_bokutachi
                                && !is_bms_ir;
                            if ui
                                .add_enabled(
                                    can_rotate,
                                    egui::Button::new(tr!(text, "profile-ir-device-key-rotate")),
                                )
                                .clicked()
                            {
                                ir_device_key.start_rotate(
                                    index,
                                    profile_root.to_path_buf(),
                                    provider.provider.clone(),
                                    provider_key.clone().unwrap_or_default(),
                                    provider.base_url.clone(),
                                );
                            }
                            if busy {
                                ui.spinner();
                            }
                        });
                        if let Some(message) = &ir_device_key.message
                            && message.matches(index, &provider.provider, &provider.base_url)
                        {
                            let color = if message.ok {
                                egui::Color32::LIGHT_GREEN
                            } else {
                                egui::Color32::LIGHT_RED
                            };
                            ui.colored_label(color, message.text.clone());
                        }
                        egui::ComboBox::new(
                            ("profile_ir_send_policy", index),
                            tr!(text, "profile-ir-send-policy"),
                        )
                        .selected_text(ir_send_policy_label(provider.send_policy))
                        .show_ui(ui, |ui| {
                            for value in [
                                IrSendPolicyConfig::UpdateScore,
                                IrSendPolicyConfig::Always,
                                IrSendPolicyConfig::CompleteSong,
                            ] {
                                ui.selectable_value(
                                    &mut provider.send_policy,
                                    value,
                                    ir_send_policy_label(value),
                                );
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(tr!(text, "profile-ir-last-login"));
                            ui.monospace(format_optional_timestamp(provider.last_login_at));
                        });
                        ui.horizontal(|ui| {
                            ui.label(tr!(text, "profile-ir-last-success"));
                            ui.monospace(format_optional_timestamp(provider.last_success_at));
                        });
                    }
                });
            }
            if let Some(index) = remove_index {
                profile.ir.providers.remove(index);
                ir_login.remove_provider_form(index);
                ir_device_key.remove_provider(index);
            }
            section.save_clicked |=
                build_ir_notices_row(ui, text, ir_login, &mut profile.ir, profile_root);
            section.save_clicked |= build_ir_site_section(
                ui,
                text,
                ir_login,
                &mut profile.ir,
                profile_root,
                unrestricted,
            );
            build_ir_bulk_operations(ui, &profile.ir, ir_manual, text);
        });
}

/// BMS-IR に新しく登録して、そのままログインする入力。ログインしていない間だけ出す。
/// 規約の要点を見せ、同意した版を登録に送る。パスワードは保存しない。
#[allow(clippy::too_many_arguments)]
fn show_register_section(
    ui: &mut egui::Ui,
    text: Localizer,
    ir_login: &mut IrLoginUiState,
    index: usize,
    profile_root: &Path,
    provider: &str,
    base_url: &str,
    locale_is_ja: bool,
) {
    egui::CollapsingHeader::new(tr!(text, "profile-ir-register"))
        .id_salt(("ir_register", index))
        .show(ui, |ui| {
            ui.small(tr!(text, "profile-ir-register-help"));
            let busy = ir_login.busy || ir_login.register.terms_busy;
            let mut load_terms = false;
            let mut submit = false;
            {
                let register = &mut ir_login.register;
                ui.horizontal(|ui| {
                    ui.label(tr!(text, "profile-ir-register-name"));
                    ui.add(
                        egui::TextEdit::singleline(&mut register.name)
                            .char_limit(crate::ir::bms_ir::REGISTER_NAME_MAX_CHARS),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label(tr!(text, "profile-ir-register-password"));
                    ui.add(
                        egui::TextEdit::singleline(&mut register.password)
                            .password(true)
                            .char_limit(crate::ir::bms_ir::REGISTER_PASSWORD_MAX_CHARS),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label(tr!(text, "profile-ir-register-confirm"));
                    ui.add(
                        egui::TextEdit::singleline(&mut register.confirm)
                            .password(true)
                            .char_limit(crate::ir::bms_ir::REGISTER_PASSWORD_MAX_CHARS),
                    );
                });
                if let Some(terms) = &register.terms {
                    let summary = terms.summary_for(locale_is_ja);
                    if !summary.is_empty() {
                        ui.label(summary);
                    }
                    ui.horizontal(|ui| {
                        ui.small(tr!(text, "profile-ir-register-terms-version", "version" => terms.version.clone()));
                        // 全文は https のページだけ開く。
                        if terms.url.starts_with("https://") {
                            ui.hyperlink_to(
                                tr!(text, "profile-ir-register-terms-link"),
                                terms.url.clone(),
                            );
                        } else {
                            ui.small(terms.url.clone());
                        }
                    });
                    ui.checkbox(&mut register.agreed, tr!(text, "profile-ir-register-agree"));
                } else if ui
                    .add_enabled(!busy, egui::Button::new(tr!(text, "profile-ir-register-terms-load")))
                    .clicked()
                {
                    load_terms = true;
                }
            }
            ui.horizontal(|ui| {
                let can_submit = !busy && ir_login.register.terms.is_some() && ir_login.register.agreed;
                if ui
                    .add_enabled(can_submit, egui::Button::new(tr!(text, "profile-ir-register-submit")))
                    .clicked()
                {
                    submit = true;
                }
                if busy {
                    ui.spinner();
                }
            });
            if let Some((_, message)) = &ir_login.register.message {
                ui.colored_label(egui::Color32::LIGHT_RED, message);
            }
            if load_terms {
                ir_login.start_fetch_terms(base_url.to_string(), text);
            }
            if submit {
                ir_login.start_register(
                    index,
                    profile_root.to_path_buf(),
                    provider.to_string(),
                    base_url.to_string(),
                    text,
                );
            }
        });
}
