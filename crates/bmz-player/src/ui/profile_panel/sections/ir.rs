use super::ir_site::{build_ir_notices_row, build_ir_site_tab, signed_in_account};
use super::*;

/// BMS-IR の枠の、このフレームの状態。BMS-IR fork: つなぐ IR は BMS-IR だけ。
struct IrAccount {
    index: usize,
    provider: String,
    base_url: String,
    signed_in: bool,
    /// サイトの設定などで 401 が返った。
    rejected: bool,
}

pub(in crate::ui::profile_panel) fn build_profile_ir_section(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
) {
    let unrestricted = section.unrestricted;
    let text = section.text;
    SettingsSection::new(SettingsPage::Ir, tr!(text, "profile-ir-title"))
        .info(tr!(text, "profile-ir-title"), "settings-info-ir")
        .scope(tr!(text, "settings-scope-profile"))
        .id_salt("profile_ir")
        .show(ui, |ui| {
            if !unrestricted {
                ui.disable();
            }
            if section.profile.ir.normalize_builtin_providers() {
                section.save_clicked = true;
            }
            sync_ir_provider_roles(&mut section.profile.ir);
            ui.horizontal_wrapped(|ui| {
                for (tab, key) in [
                    (IrTab::Account, "profile-ir-tab-account"),
                    (IrTab::InGame, "profile-ir-tab-ingame"),
                    (IrTab::Send, "profile-ir-tab-send"),
                ] {
                    ui.selectable_value(&mut section.ir_login.tab, tab, text.text(key));
                }
            });
            ui.separator();
            let Some(account) = ir_account(section) else { return };
            match section.ir_login.tab {
                IrTab::Account => build_account_tab(ui, section, &account),
                IrTab::InGame => build_ingame_tab(ui, section, &account),
                IrTab::Send => build_send_tab(ui, section, &account),
            }
        });
}

fn ir_account(section: &mut ProfileSectionContext<'_>) -> Option<IrAccount> {
    let ir = &section.profile.ir;
    let (index, provider) = ir
        .providers
        .iter()
        .enumerate()
        .find(|(_, provider)| crate::ir::bms_ir::is_bms_ir_config(provider))?;
    let signed_in = crate::ir::provider_key::configured_provider_key(provider).is_some_and(|key| {
        section.ir_login.is_signed_in(
            index,
            section.profile_root,
            key,
            &provider.base_url,
            ir.credential_store,
        )
    });
    Some(IrAccount {
        index,
        provider: provider.provider.clone(),
        base_url: provider.base_url.clone(),
        signed_in,
        rejected: signed_in && section.ir_login.login_rejected(index),
    })
}

fn build_account_tab(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
    account: &IrAccount,
) {
    let text = section.text;
    let profile = &mut *section.profile;
    let ir_login = &mut *section.ir_login;
    let profile_root = section.profile_root;
    if account.signed_in {
        let account_id = profile.ir.providers[account.index].account_id.clone();
        if account.rejected {
            ui.colored_label(egui::Color32::YELLOW, tr!(text, "profile-ir-login-again"));
            let form = ir_login.provider_form_mut(account.index);
            if !form.id_prefilled {
                form.id_prefilled = true;
                if form.email.is_empty() {
                    form.email = account_id;
                }
            }
            build_ir_login_fields(ui, text, ir_login, account, profile_root);
        } else {
            let name = profile.ir.bms_ir_account_name().unwrap_or_default();
            ui.label(tr!(text, "profile-ir-logged-in", "display_name" => name));
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!ir_login.busy, egui::Button::new(tr!(text, "profile-ir-logout")))
                .clicked()
            {
                let target =
                    IrProviderUiTarget::new(account.provider.clone(), account.base_url.clone());
                ir_login.pending_logout = Some((account.index, target));
            }
            ui.hyperlink_to(tr!(text, "profile-ir-open-site"), account.base_url.clone());
        });
    } else {
        ui.small(tr!(text, "profile-ir-bms-ir-help"));
        build_ir_login_fields(ui, text, ir_login, account, profile_root);
        show_register_section(
            ui,
            text,
            ir_login,
            account.index,
            profile_root,
            &account.provider,
            &account.base_url,
            profile.ui.locale() == crate::i18n::AppLocale::Ja,
        );
    }
    if let Some(message) = &ir_login.message
        && message.matches(account.index, &account.provider, &account.base_url)
        && (!account.signed_in || !message.ok)
    {
        let color = if message.ok { egui::Color32::LIGHT_GREEN } else { egui::Color32::LIGHT_RED };
        ui.colored_label(color, message.text.clone());
    }
    ui.checkbox(&mut profile.ui.ir_connect_hint, tr!(text, "profile-ir-connect-hint"))
        .info(tr!(text, "profile-ir-connect-hint"), "profile-ir-connect-hint-help");
    egui::CollapsingHeader::new(tr!(text, "profile-ir-details")).id_salt("ir_details").show(
        ui,
        |ui| {
            let store = &mut profile.ir.credential_store;
            ui.label(tr!(text, "profile-ir-credential-store"));
            egui::ComboBox::from_id_salt("profile_ir_credential_store")
                .selected_text(match store {
                    IrCredentialStoreConfig::File => tr!(text, "profile-ir-credential-file"),
                    IrCredentialStoreConfig::Os => tr!(text, "profile-ir-credential-os"),
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        store,
                        IrCredentialStoreConfig::File,
                        tr!(text, "profile-ir-credential-file"),
                    );
                    ui.selectable_value(
                        store,
                        IrCredentialStoreConfig::Os,
                        tr!(text, "profile-ir-credential-os"),
                    );
                });
        },
    );
}

/// ログイン欄。ログイン前と、ログイン情報を断られたときの入れ直しで使う。
fn build_ir_login_fields(
    ui: &mut egui::Ui,
    text: Localizer,
    ir_login: &mut IrLoginUiState,
    account: &IrAccount,
    profile_root: &Path,
) {
    let form = ir_login.provider_form_mut(account.index);
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!(text, "profile-ir-login-id"));
        ui.text_edit_singleline(&mut form.email);
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!(text, "profile-ir-password"));
        ui.add(egui::TextEdit::singleline(&mut form.password).password(true));
    });
    let ready = !form.email.is_empty() && !form.password.is_empty();
    let can_login = !ir_login.busy && normalized_ir_base_url(&account.base_url).is_some() && ready;
    ui.horizontal(|ui| {
        if ui.add_enabled(can_login, egui::Button::new(tr!(text, "profile-ir-login"))).clicked() {
            ir_login.start_login(
                account.index,
                profile_root.to_path_buf(),
                account.provider.clone(),
                account.base_url.clone(),
                text,
            );
        }
        let login_busy = ir_login.busy_form_index == Some(account.index)
            && ir_login
                .busy_target
                .as_ref()
                .is_some_and(|target| target.matches(&account.provider, &account.base_url));
        if login_busy {
            ui.spinner();
        }
    });
}

fn build_ingame_tab(
    ui: &mut egui::Ui,
    section: &mut ProfileSectionContext<'_>,
    account: &IrAccount,
) {
    let text = section.text;
    let ir = &mut section.profile.ir;
    let ir_login = &mut *section.ir_login;
    let site_account = signed_in_account(ir_login, ir, section.profile_root);
    match site_account {
        Some(site_account) if !account.rejected => {
            section.save_clicked |=
                build_ir_site_tab(ui, text, ir_login, ir, site_account, section.unrestricted);
        }
        _ => {
            ui.label(if account.rejected {
                tr!(text, "profile-ir-login-again")
            } else {
                tr!(text, "profile-ir-ingame-signed-out")
            });
            if ui.button(tr!(text, "profile-ir-open-account")).clicked() {
                ir_login.tab = IrTab::Account;
            }
        }
    }
}

fn build_send_tab(ui: &mut egui::Ui, section: &mut ProfileSectionContext<'_>, account: &IrAccount) {
    let text = section.text;
    let ir = &mut section.profile.ir;
    let provider = &mut ir.providers[account.index];
    // 前に provider を OFF にした人にだけ出す。勝手には ON に戻さない。
    if !provider.enabled && !provider.provider_key.is_empty() {
        ui.checkbox(&mut provider.enabled, tr!(text, "profile-ir-send-scores"));
        ui.small(tr!(text, "profile-ir-send-scores-help"));
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!(text, "profile-ir-send-policy"));
        egui::ComboBox::from_id_salt("profile_ir_send_policy")
            .selected_text(text.text(ir_send_policy_key(provider.send_policy)))
            .width(ui.available_width().min(320.0))
            .show_ui(ui, |ui| {
                for value in [
                    IrSendPolicyConfig::UpdateScore,
                    IrSendPolicyConfig::Always,
                    IrSendPolicyConfig::CompleteSong,
                ] {
                    ui.selectable_value(
                        &mut provider.send_policy,
                        value,
                        text.text(ir_send_policy_key(value)),
                    );
                }
            });
    });
    let last_success_at = provider.last_success_at;
    ui.checkbox(
        &mut ir.prefetch_global_ranking_on_score_submit,
        tr!(text, "profile-ir-prefetch-global"),
    );
    ui.checkbox(
        &mut ir.prefetch_rival_ranking_on_score_submit,
        tr!(text, "profile-ir-prefetch-rival"),
    );
    section.save_clicked |=
        build_ir_notices_row(ui, text, section.ir_login, ir, section.profile_root);
    if account.signed_in {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!(text, "profile-ir-last-success"));
            ui.monospace(format_optional_timestamp(last_success_at));
        });
    }
    build_ir_bulk_operations(ui, ir, section.ir_manual, text);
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
