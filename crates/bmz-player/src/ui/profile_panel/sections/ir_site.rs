//! IR の設定の中の「サイトの設定（BMS-IR）」。

use serde_json::Value;

use crate::ir::bms_ir::capabilities::{self, AccountKey};
use crate::ir::bms_ir::site_settings::{
    CLIENT_RANK_VIEW, FOLDER_KEYS, LAMP_BAND_PERCENT, LAMP_HARD_RATING, LAMP_MINIMUM_PERCENT,
    LAMP_TABLE_KEYS, RIVAL_KEYS, RIVAL_LIMIT_KEY, SiteSettingsError, SiteSettingsOptions, leaf,
    leaf_paths,
};
use crate::ui::ir_site_state::{IrSiteAccount, IrSiteForm, IrSiteNotice, IrSitePhase};

use super::*;

/// サイトで OFF のとき、「サイトの設定に合わせる」で BMZ から消えるもの。
/// レートおすすめは ON にした人にだけ出るので、消えるものには含めない。
fn disappearing_folders(settings: &Value) -> impl Iterator<Item = &'static str> {
    FOLDER_KEYS.iter().copied().filter(|key| {
        *key != "rating_recommend"
            && leaf(settings, "folders", Some(key)) == Some(&Value::Bool(false))
    })
}

/// ライバルに抜かれたお知らせの ON/OFF。戻り値はプロファイルの保存が必要か。
pub(super) fn build_ir_notices_row(
    ui: &mut egui::Ui,
    text: Localizer,
    ir_login: &mut IrLoginUiState,
    ir: &mut IrConfig,
    profile_root: &Path,
) -> bool {
    if signed_in_account(ir_login, ir, profile_root).is_none() {
        return false;
    }
    let changed =
        ui.checkbox(&mut ir.notify_rival_beats, tr!(text, "profile-ir-notices")).changed();
    ui.small(tr!(text, "profile-ir-notices-help"));
    // 対応状況は、ON にして確かめた後にだけ分かる。OFF の間は聞かない。
    let unsupported = AccountKey::from_ir_config(ir)
        .and_then(|(_, key)| capabilities::known(&key))
        .is_some_and(|capabilities| !capabilities.notices);
    if unsupported {
        ui.label(tr!(text, "profile-ir-notices-unsupported"));
    }
    changed
}

/// ログイン中の BMS-IR の下に出す。開いたときに1回だけ読む。
/// 戻り値はプロファイルの保存が必要か。
pub(super) fn build_ir_site_section(
    ui: &mut egui::Ui,
    text: Localizer,
    ir_login: &mut IrLoginUiState,
    ir: &mut IrConfig,
    profile_root: &Path,
    unrestricted: bool,
) -> bool {
    let Some(account) = signed_in_account(ir_login, ir, profile_root) else { return false };
    let mut save_profile = false;
    ui.separator();
    egui::CollapsingHeader::new(tr!(text, "profile-ir-site")).id_salt("ir_site_settings").show(
        ui,
        |ui| {
            let site = &mut ir_login.site;
            site.sync_account(&account);
            // プレイ中は通信を始めない。
            if unrestricted && matches!(site.phase, IrSitePhase::NotLoaded) {
                site.start_load();
            }
            ui.small(tr!(text, "profile-ir-site-help"));
            let follows = ir.follows_site_settings();
            let loaded = matches!(site.phase, IrSitePhase::Loaded(_));
            if follows || loaded {
                let mut checked = follows || site.confirm_follow;
                if ui.checkbox(&mut checked, tr!(text, "profile-ir-site-follow")).changed() {
                    site.confirm_follow = checked && !follows;
                    if !checked && follows {
                        ir.follow_site_settings_account.clear();
                        save_profile = true;
                    }
                }
            }
            if site.confirm_follow
                && let IrSitePhase::Loaded(form) = &site.phase
            {
                let missing: Vec<_> = disappearing_folders(&form.server.settings).collect();
                ui.group(|ui| {
                    if missing.is_empty() {
                        ui.label(tr!(text, "profile-ir-site-follow-none"));
                    } else {
                        ui.label(tr!(text, "profile-ir-site-follow-missing"));
                        for key in &missing {
                            ui.label(format!("・{}", folder_label(text, key)));
                        }
                        if missing.contains(&"dan") {
                            ui.small(tr!(text, "profile-ir-site-follow-dan"));
                        }
                        ui.small(tr!(text, "profile-ir-site-follow-restore"));
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr!(text, "profile-ir-site-follow-confirm")).clicked() {
                            ir.follow_site_settings_account = account.account_id.clone();
                            site.confirm_follow = false;
                            save_profile = true;
                        }
                        if ui.button(tr!(text, "profile-ir-site-cancel")).clicked() {
                            site.confirm_follow = false;
                        }
                    });
                });
            }

            let mut reload = false;
            let mut save = false;
            let busy = site.busy();
            match &mut site.phase {
                IrSitePhase::NotLoaded => {}
                IrSitePhase::Loading => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr!(text, "profile-ir-site-loading"));
                    });
                }
                IrSitePhase::Unsupported => {
                    ui.label(tr!(text, "profile-ir-site-unsupported"));
                    reload = ui.button(tr!(text, "profile-ir-site-retry")).clicked();
                }
                IrSitePhase::Failed(error) => {
                    ui.colored_label(egui::Color32::LIGHT_RED, error_text(text, error));
                    reload = ui.button(tr!(text, "profile-ir-site-retry")).clicked();
                }
                IrSitePhase::Loaded(form) => {
                    reload = ui
                        .add_enabled(!busy, egui::Button::new(tr!(text, "profile-ir-site-reload")))
                        .clicked();
                    ui.add_enabled_ui(!busy && !form.conflict, |ui| build_form(ui, text, form));
                    save = build_save_row(ui, text, form);
                }
            }
            if unrestricted && reload {
                site.start_load();
            }
            if unrestricted && save {
                site.start_save();
            }
        },
    );
    save_profile
}

fn signed_in_account(
    ir_login: &mut IrLoginUiState,
    ir: &IrConfig,
    profile_root: &Path,
) -> Option<IrSiteAccount> {
    let (index, provider) = ir
        .providers
        .iter()
        .enumerate()
        .find(|(_, provider)| crate::ir::bms_ir::is_bms_ir_config(provider))?;
    let provider_key = crate::ir::provider_key::configured_provider_key(provider)?;
    if provider.account_id.is_empty()
        || !ir_login.is_signed_in(
            index,
            profile_root,
            provider_key,
            &provider.base_url,
            ir.credential_store,
        )
    {
        return None;
    }
    Some(IrSiteAccount {
        profile_root: profile_root.to_path_buf(),
        provider_key: provider_key.to_string(),
        base_url: provider.base_url.clone(),
        account_id: provider.account_id.clone(),
    })
}

fn build_form(ui: &mut egui::Ui, text: Localizer, form: &mut IrSiteForm) {
    let IrSiteForm { server, draft, .. } = form;
    let options = &server.options;
    egui::CollapsingHeader::new(tr!(text, "profile-ir-site-folders"))
        .id_salt("ir_site_folders")
        .default_open(true)
        .show(ui, |ui| {
            for key in FOLDER_KEYS {
                bool_row(ui, draft, "folders", key, folder_label(text, key));
            }
            ui.small(tr!(text, "profile-ir-site-rating-note"));
        });
    if draft.get("rivals").is_some() {
        egui::CollapsingHeader::new(tr!(text, "profile-ir-site-rivals"))
            .id_salt("ir_site_rivals")
            .show(ui, |ui| {
                integer_row(
                    ui,
                    draft,
                    "rivals",
                    RIVAL_LIMIT_KEY,
                    text.text("profile-ir-site-folder-limit"),
                    &options.folder_limit,
                );
                for key in RIVAL_KEYS {
                    bool_row(ui, draft, "rivals", key, rival_label(text, key));
                }
            });
    }
    if draft.get("lamp_recommend").is_some() {
        egui::CollapsingHeader::new(tr!(text, "profile-ir-site-lamp"))
            .id_salt("ir_site_lamp")
            .show(ui, |ui| build_lamp(ui, text, &server.settings, draft, options));
    }
    if draft.get(CLIENT_RANK_VIEW).is_some() && !options.client_rank_components.is_empty() {
        egui::CollapsingHeader::new(tr!(text, "profile-ir-site-clients"))
            .id_salt("ir_site_clients")
            .show(ui, |ui| {
                ui.small(tr!(text, "profile-ir-site-shared"));
                let base = string_list(server.settings.get(CLIENT_RANK_VIEW));
                let mut selected = string_list(draft.get(CLIENT_RANK_VIEW));
                let mut changed = false;
                for (key, label) in &options.client_rank_components {
                    let checked = selected.contains(key);
                    // 1件は必ず残す。
                    let enabled = !checked || selected.len() > 1;
                    changed |= list_row(ui, &mut selected, &base, key, label, enabled);
                }
                if changed {
                    draft[CLIENT_RANK_VIEW] = Value::from(selected);
                }
            });
    }
}

fn build_lamp(
    ui: &mut egui::Ui,
    text: Localizer,
    base: &Value,
    draft: &mut Value,
    options: &SiteSettingsOptions,
) {
    integer_row(
        ui,
        draft,
        "lamp_recommend",
        LAMP_MINIMUM_PERCENT,
        text.text("profile-ir-site-minimum-percent"),
        &options.minimum_percent,
    );
    integer_row(
        ui,
        draft,
        "lamp_recommend",
        LAMP_BAND_PERCENT,
        text.text("profile-ir-site-band-percent"),
        &options.band_percent,
    );
    bool_row(
        ui,
        draft,
        "lamp_recommend",
        LAMP_HARD_RATING,
        text.text("profile-ir-site-hard-rating"),
    );
    if leaf(draft, "lamp_recommend", Some(LAMP_TABLE_KEYS)).is_none()
        || options.lamp_tables.is_empty()
    {
        return;
    }
    ui.label(match options.lamp_tables_max {
        Some(max) => tr!(text, "profile-ir-site-tables-max", "max" => max),
        None => tr!(text, "profile-ir-site-tables"),
    });
    let base = string_list(leaf(base, "lamp_recommend", Some(LAMP_TABLE_KEYS)));
    let mut selected = string_list(leaf(draft, "lamp_recommend", Some(LAMP_TABLE_KEYS)));
    let mut changed = false;
    for table in &options.lamp_tables {
        let enabled = selected.contains(&table.key)
            || options.lamp_tables_max.is_none_or(|max| selected.len() < max);
        changed |= list_row(ui, &mut selected, &base, &table.key, &table.label, enabled);
    }
    if changed {
        draft["lamp_recommend"][LAMP_TABLE_KEYS] = Value::from(selected);
    }
}

/// 保存の行。サイトの値と食い違ったときは、どちらにするかを選ぶ。
fn build_save_row(ui: &mut egui::Ui, text: Localizer, form: &mut IrSiteForm) -> bool {
    let changes = form.changes();
    let mut save = false;
    if form.conflict {
        ui.colored_label(egui::Color32::YELLOW, tr!(text, "profile-ir-site-conflict"));
        match &changes {
            Some(changes) => {
                for (group, key) in leaf_paths() {
                    let Some(mine) = leaf(changes, group, key) else { continue };
                    let site = leaf(&form.server.settings, group, key).unwrap_or(&Value::Null);
                    ui.label(tr!(
                        text,
                        "profile-ir-site-conflict-row",
                        "item" => leaf_label(text, group, key),
                        "site" => value_label(text, &form.server.options, site),
                        "mine" => value_label(text, &form.server.options, mine),
                    ));
                }
            }
            None => {
                ui.label(tr!(text, "profile-ir-site-conflict-same"));
            }
        }
    }
    ui.horizontal_wrapped(|ui| {
        let can_save = !form.saving && changes.is_some() && !form.server.version.is_empty();
        let (save_key, discard_key) = if form.conflict {
            ("profile-ir-site-keep-mine", "profile-ir-site-use-site")
        } else {
            ("profile-ir-site-save", "profile-ir-site-discard")
        };
        save = ui.add_enabled(can_save, egui::Button::new(text.text(save_key))).clicked();
        let can_discard = !form.saving && (form.conflict || changes.is_some());
        if ui.add_enabled(can_discard, egui::Button::new(text.text(discard_key))).clicked() {
            form.discard();
        }
        if form.saving {
            ui.spinner();
        }
    });
    if form.server.version.is_empty() {
        ui.small(tr!(text, "profile-ir-site-reload-needed"));
    }
    match &form.notice {
        Some(IrSiteNotice::Saved { pending }) => {
            ui.colored_label(egui::Color32::LIGHT_GREEN, tr!(text, "profile-ir-site-saved"));
            if *pending {
                ui.small(tr!(text, "profile-ir-site-pending"));
            }
        }
        Some(IrSiteNotice::Failed(error)) => {
            ui.colored_label(egui::Color32::LIGHT_RED, error_text(text, error));
        }
        None => {}
    }
    save
}

fn bool_row(ui: &mut egui::Ui, draft: &mut Value, group: &str, key: &str, label: String) {
    let Some(mut checked) = leaf(draft, group, Some(key)).and_then(Value::as_bool) else { return };
    if ui.checkbox(&mut checked, label).changed() {
        draft[group][key] = Value::Bool(checked);
    }
}

/// 選べる値はサーバーの `options` だけ。
fn integer_row(
    ui: &mut egui::Ui,
    draft: &mut Value,
    group: &str,
    key: &str,
    label: String,
    choices: &[i64],
) {
    let Some(current) = leaf(draft, group, Some(key)).and_then(Value::as_i64) else { return };
    let mut selected = current;
    ui.add_enabled_ui(!choices.is_empty(), |ui| {
        egui::ComboBox::new(("ir_site", group, key), label)
            .selected_text(selected.to_string())
            .show_ui(ui, |ui| {
                for choice in choices {
                    ui.selectable_value(&mut selected, *choice, choice.to_string());
                }
            });
    });
    if selected != current {
        draft[group][key] = Value::from(selected);
    }
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

/// 配列の1項目の ON / OFF。変えたら true。
fn list_row(
    ui: &mut egui::Ui,
    selected: &mut Vec<String>,
    base: &[String],
    key: &str,
    label: &str,
    enabled: bool,
) -> bool {
    let mut checked = selected.iter().any(|item| item == key);
    if !ui.add_enabled(enabled, egui::Checkbox::new(&mut checked, label)).changed() {
        return false;
    }
    toggle_item(selected, base, key, checked);
    true
}

/// 中身が元と同じに戻ったら並びも元に戻し、変更なしとして扱う。
fn toggle_item(selected: &mut Vec<String>, base: &[String], key: &str, checked: bool) {
    if checked {
        selected.push(key.to_string());
    } else {
        selected.retain(|item| item != key);
    }
    if selected.len() == base.len() && base.iter().all(|item| selected.contains(item)) {
        *selected = base.to_vec();
    }
}

fn folder_label(text: Localizer, key: &str) -> String {
    text.text(&format!("profile-ir-site-folder-{}", key.replace('_', "-")))
}

fn rival_label(text: Localizer, key: &str) -> String {
    text.text(&format!("profile-ir-site-rival-{}", key.replace('_', "-")))
}

fn leaf_label(text: Localizer, group: &str, key: Option<&str>) -> String {
    let (group_key, item) = match (group, key) {
        ("folders", Some(key)) => ("profile-ir-site-folders", folder_label(text, key)),
        ("rivals", Some(RIVAL_LIMIT_KEY)) => {
            ("profile-ir-site-rivals", text.text("profile-ir-site-folder-limit"))
        }
        ("rivals", Some(key)) => ("profile-ir-site-rivals", rival_label(text, key)),
        ("lamp_recommend", Some(key)) => (
            "profile-ir-site-lamp",
            text.text(match key {
                LAMP_MINIMUM_PERCENT => "profile-ir-site-minimum-percent",
                LAMP_BAND_PERCENT => "profile-ir-site-band-percent",
                LAMP_HARD_RATING => "profile-ir-site-hard-rating",
                _ => "profile-ir-site-tables",
            }),
        ),
        _ => return text.text("profile-ir-site-clients"),
    };
    format!("{}: {item}", text.text(group_key))
}

fn value_label(text: Localizer, options: &SiteSettingsOptions, value: &Value) -> String {
    match value {
        Value::Bool(true) => "ON".to_string(),
        Value::Bool(false) => "OFF".to_string(),
        Value::Number(number) => number.to_string(),
        Value::Array(_) => string_list(Some(value))
            .iter()
            .map(|key| {
                options
                    .lamp_tables
                    .iter()
                    .find(|table| &table.key == key)
                    .map(|table| table.label.clone())
                    .or_else(|| {
                        options
                            .client_rank_components
                            .iter()
                            .find(|(component, _)| component == key)
                            .map(|(_, label)| label.clone())
                    })
                    .unwrap_or_else(|| key.clone())
            })
            .collect::<Vec<_>>()
            .join(", "),
        _ => text.text("profile-ir-unset"),
    }
}

fn error_text(text: Localizer, error: &SiteSettingsError) -> String {
    match error {
        SiteSettingsError::SignIn => tr!(text, "profile-ir-site-error-sign-in"),
        SiteSettingsError::Unsupported => tr!(text, "profile-ir-site-unsupported"),
        SiteSettingsError::RateLimited { retry_after_seconds: Some(seconds) } => {
            tr!(text, "profile-ir-site-error-rate-limited-seconds", "seconds" => *seconds)
        }
        SiteSettingsError::RateLimited { retry_after_seconds: None } => {
            tr!(text, "profile-ir-site-error-rate-limited")
        }
        SiteSettingsError::Busy => tr!(text, "profile-ir-site-error-busy"),
        SiteSettingsError::Conflict { .. } => tr!(text, "profile-ir-site-reload-needed"),
        SiteSettingsError::Invalid { field } => {
            let message = tr!(text, "profile-ir-site-error-invalid");
            match field {
                Some(field) => format!("{message} ({field})"),
                None => message,
            }
        }
        SiteSettingsError::Network => tr!(text, "profile-ir-site-error-network"),
        SiteSettingsError::Server { status } => {
            tr!(text, "profile-ir-site-error-server", "status" => *status)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follow_confirmation_lists_folders_turned_off_on_the_site() {
        let settings = serde_json::json!({"folders": {
            "score_attack": true, "dan": false, "popular": false, "rating_recommend": false,
        }});
        assert_eq!(disappearing_folders(&settings).collect::<Vec<_>>(), vec!["dan", "popular"]);
    }

    #[test]
    fn every_item_has_a_label() {
        let text = Localizer::new(crate::i18n::AppLocale::Ja);
        for (group, key) in leaf_paths() {
            let label = leaf_label(text, group, key);
            assert!(!label.contains("profile-ir-site"), "{label}");
        }
    }

    #[test]
    fn drawing_the_form_does_not_change_the_settings() {
        let settings = serde_json::json!({
            "folders": {"dan": false, "popular": true},
            "rivals": {"score": true, "folder_limit": 50},
            "lamp_recommend": {
                "table_keys": ["a"], "minimum_percent": 30, "band_percent": 10,
                "show_hard_rating": false,
            },
            "client_rank_view": ["bmz"],
        });
        let options = SiteSettingsOptions {
            lamp_tables_max: Some(1),
            client_rank_components: vec![("bmz".into(), "BMZ".into())],
            ..Default::default()
        };
        let text = Localizer::new(crate::i18n::AppLocale::Ja);
        for conflict in [false, true] {
            let mut form = IrSiteForm {
                server: crate::ir::bms_ir::site_settings::SiteSettings {
                    version: "v1".into(),
                    settings: settings.clone(),
                    options: options.clone(),
                },
                draft: settings.clone(),
                saving: false,
                conflict,
                notice: Some(IrSiteNotice::Saved { pending: true }),
            };
            let mut save = false;
            let _ = egui::Context::default().run_ui(Default::default(), |ui| {
                build_form(ui, text, &mut form);
                save = build_save_row(ui, text, &mut form);
            });
            assert!(!save);
            assert_eq!(form.changes(), None);
        }
    }

    #[test]
    fn restoring_the_same_items_restores_the_order() {
        let base = vec!["a".to_string(), "b".to_string()];
        let mut selected = base.clone();
        toggle_item(&mut selected, &base, "a", false);
        toggle_item(&mut selected, &base, "a", true);
        assert_eq!(selected, base);
    }
}
