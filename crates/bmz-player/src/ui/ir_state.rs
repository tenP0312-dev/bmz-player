/// プロファイル設定パネルの IR ログインフォーム状態。
///
/// ログインはネットワーク I/O なので tokio タスクで実行し、
/// 結果は channel 経由で次フレーム以降に反映する。
#[derive(Default)]
pub(super) struct IrLoginUiState {
    provider_forms: Vec<IrLoginForm>,
    pub(super) pending_logout: Option<(usize, IrProviderUiTarget)>,
    pub(super) busy: bool,
    pub(super) busy_form_index: Option<usize>,
    pub(super) busy_target: Option<IrProviderUiTarget>,
    pub(super) message: Option<IrProviderUiMessage>,
    pub(super) receiver: Option<std::sync::mpsc::Receiver<Result<IrLoginOutcome, String>>>,
    /// 新しく登録する入力。名前・パスワード・同意はメモリだけに置く。
    pub(super) register: IrRegisterState,
    /// サイトの「ゲーム内に出すもの」の設定。
    pub(super) site: super::ir_site_state::IrSiteSettingsUi,
    /// 実行中のログインタスクが「新しく登録」のとき true。
    registering: bool,
}

/// BMS-IR の「新しく登録」の入力と規約の状態。パスワードは保存せず、
/// 送信を始めたとき・成功したときに消す。
#[derive(Default)]
pub(super) struct IrRegisterState {
    pub(super) name: String,
    pub(super) password: String,
    pub(super) confirm: String,
    pub(super) agreed: bool,
    pub(super) terms: Option<crate::ir::bms_ir::BmsIrTerms>,
    terms_receiver:
        Option<std::sync::mpsc::Receiver<Result<crate::ir::bms_ir::BmsIrTerms, String>>>,
    /// 規約を取っている間 true。
    pub(super) terms_busy: bool,
    /// 直近の規約取得の結果（入力の確認や登録の失敗もここに出す）。`(成功か, 文)`。
    pub(super) message: Option<(bool, String)>,
    /// 登録タスクが「規約が古い」と返したとき true。次のフレームで規約と同意を捨てる。
    terms_stale: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Default)]
pub(super) struct IrLoginForm {
    pub(super) api_key: String,
    pub(super) email: String,
    pub(super) password: String,
    credential_status: Option<IrCredentialStatus>,
}

struct IrCredentialStatus {
    provider_key: String,
    base_url: String,
    store: IrCredentialStoreConfig,
    signed_in: bool,
}

/// `profiles/` のディレクトリ走査と `profile.toml` 読み込みを毎フレーム
/// 繰り返さないための UI 用キャッシュ。
#[derive(Default)]
pub(in crate::ui) struct ProfileSummariesCache {
    profiles_dir: Option<PathBuf>,
    result: Option<Result<Vec<crate::storage::profile::ProfileSummary>, String>>,
    #[cfg(test)]
    load_count: usize,
}

impl ProfileSummariesCache {
    pub(in crate::ui) fn get_or_load(
        &mut self,
        app_paths: &AppPaths,
    ) -> Result<&[crate::storage::profile::ProfileSummary], &str> {
        if self.profiles_dir.as_deref() != Some(app_paths.profiles_dir.as_path())
            || self.result.is_none()
        {
            self.profiles_dir = Some(app_paths.profiles_dir.clone());
            self.result = Some(
                profile_cmd::profile_summaries(app_paths).map_err(|error| format!("{error:#}")),
            );
            #[cfg(test)]
            {
                self.load_count += 1;
            }
        }
        match self.result.as_ref().expect("profile summaries cached") {
            Ok(profiles) => Ok(profiles.as_slice()),
            Err(error) => Err(error.as_str()),
        }
    }

    pub(in crate::ui) fn invalidate(&mut self) {
        self.result = None;
    }

    #[cfg(test)]
    pub(in crate::ui) fn load_count(&self) -> usize {
        self.load_count
    }
}

#[derive(Default)]
pub(super) struct ProfileManagerUiState {
    pub(super) selected_id: String,
    pub(super) available: bool,
    pub(super) busy: bool,
    pub(super) create_id: String,
    pub(super) create_display_name: String,
    pub(super) create_activate: bool,
    pub(super) copy_source_id: String,
    pub(super) copy_target_id: String,
    pub(super) copy_display_name: String,
    pub(super) copy_activate: bool,
    pub(super) message: String,
    pub(super) error: String,
    pub(in crate::ui) summaries: ProfileSummariesCache,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct IrProviderUiTarget {
    pub(super) provider: String,
    pub(super) base_url: String,
}

impl IrProviderUiTarget {
    pub(super) fn new(provider: String, base_url: String) -> Self {
        Self { provider, base_url }
    }

    pub(super) fn matches(&self, provider: &str, base_url: &str) -> bool {
        self.provider == provider && self.base_url == base_url
    }
}

#[derive(Debug, Clone)]
pub(super) struct IrProviderUiMessage {
    pub(super) provider_index: Option<usize>,
    pub(super) target: IrProviderUiTarget,
    pub(super) ok: bool,
    pub(super) text: String,
}

impl IrProviderUiMessage {
    pub(super) fn matches(&self, index: usize, provider: &str, base_url: &str) -> bool {
        self.provider_index == Some(index) && self.target.matches(provider, base_url)
    }
}

/// ログインタスクから UI スレッドへ返す結果。
pub(super) struct IrLoginOutcome {
    target: IrProviderUiTarget,
    profile_root: PathBuf,
    credentials: IrStoredCredentials,
}

/// プロファイル設定パネルの IR device key 操作状態。
#[derive(Default)]
pub(super) struct IrDeviceKeyUiState {
    pub(super) busy_provider: Option<String>,
    pub(super) busy_provider_index: Option<usize>,
    pub(super) busy_target: Option<IrProviderUiTarget>,
    pub(super) message: Option<IrProviderUiMessage>,
    pub(super) receiver: Option<std::sync::mpsc::Receiver<Result<IrDeviceKeyOutcome, String>>>,
}

pub(super) struct IrDeviceKeyOutcome {
    pub(super) provider: String,
    pub(super) base_url: String,
    pub(super) public_key: String,
    pub(super) key_id: String,
}

impl IrDeviceKeyUiState {
    pub(super) fn is_busy_for(
        &self,
        index: usize,
        provider_key: Option<&str>,
        provider: &str,
        base_url: &str,
    ) -> bool {
        self.busy_provider_index == Some(index)
            && self
                .busy_provider
                .as_deref()
                .is_some_and(|busy_provider| Some(busy_provider) == provider_key)
            && self.busy_target.as_ref().is_some_and(|target| target.matches(provider, base_url))
    }

    pub(super) fn poll(&mut self, text: Localizer) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(error @ std::sync::mpsc::TryRecvError::Disconnected) => {
                self.receiver = None;
                self.busy_provider = None;
                let provider_index = self.busy_provider_index.take();
                self.message = self.busy_target.take().and_then(|target| {
                    provider_index.map(|provider_index| IrProviderUiMessage {
                        provider_index: Some(provider_index),
                        target,
                        ok: false,
                        text: error.to_string(),
                    })
                });
                return;
            }
        };
        self.receiver = None;
        let target = self.busy_target.take();
        self.busy_provider = None;
        let provider_index = self.busy_provider_index.take();
        self.message = match result {
            Ok(outcome) => provider_index.map(|provider_index| IrProviderUiMessage {
                provider_index: Some(provider_index),
                target: IrProviderUiTarget::new(outcome.provider.clone(), outcome.base_url),
                ok: true,
                text: tr!(
                    text,
                    "profile-ir-device-key-rotated",
                    "provider" => outcome.provider,
                    "public_key" => short_public_key(&outcome.public_key),
                    "key_id" => outcome.key_id,
                ),
            }),
            Err(error) => target.and_then(|target| {
                provider_index.map(|provider_index| IrProviderUiMessage {
                    provider_index: Some(provider_index),
                    target,
                    ok: false,
                    text: error,
                })
            }),
        };
    }

    pub(super) fn start_rotate(
        &mut self,
        provider_index: usize,
        profile_root: std::path::PathBuf,
        provider: String,
        provider_key: String,
        base_url: String,
    ) {
        let (sender, receiver) = std::sync::mpsc::channel();
        self.receiver = Some(receiver);
        self.busy_provider = Some(provider_key.clone());
        self.busy_provider_index = Some(provider_index);
        self.busy_target = Some(IrProviderUiTarget::new(provider.clone(), base_url.clone()));
        self.message = None;
        tokio::spawn(async move {
            let outcome = async {
                anyhow::ensure!(
                    !crate::ir::bokutachi::is_provider(&provider)
                        && !crate::ir::bokutachi::is_provider(&provider_key),
                    "{}",
                    crate::ir::bokutachi::unsupported()
                );
                let credentials = crate::ir::sync::ensure_fresh_credentials(
                    &profile_root,
                    &provider_key,
                    &base_url,
                    now_unix_seconds(),
                )
                .await?;
                let client = crate::ir::bmz_official::BmzOfficialIrClient::new(
                    &base_url,
                    credentials.access_token,
                )?;
                let key = crate::ir::device_key::rotate_registered_device_key(
                    &profile_root,
                    &provider_key,
                    &client,
                )
                .await?;
                anyhow::Ok(IrDeviceKeyOutcome {
                    provider,
                    base_url,
                    public_key: key.public_key,
                    key_id: key.key_id.unwrap_or_default(),
                })
            }
            .await
            .map_err(|error| format!("{error:#}"));
            let _ = sender.send(outcome);
        });
    }

    pub(super) fn remove_provider(&mut self, index: usize) {
        self.busy_provider_index = shifted_index_after_removal(self.busy_provider_index, index);
        self.message = self.message.take().and_then(|mut message| {
            message.provider_index = shifted_index_after_removal(message.provider_index, index);
            message.provider_index.map(|_| message)
        });
    }
}

impl EguiLayer {
    pub(crate) fn finish_ir_auth(
        &mut self,
        profile: &mut ProfileConfig,
        paths: &ProfilePaths,
        flush: impl FnOnce(),
    ) -> bool {
        let text = Localizer::new(profile.ui.locale());
        self.ir_login.poll(profile, paths, text, flush)
    }
}

impl IrLoginUiState {
    pub(super) fn is_signed_in(
        &mut self,
        index: usize,
        profile_root: &Path,
        provider_key: &str,
        base_url: &str,
        store: IrCredentialStoreConfig,
    ) -> bool {
        let form = self.provider_form_mut(index);
        if let Some(status) = &form.credential_status
            && status.provider_key == provider_key
            && status.base_url == base_url
            && status.store == store
        {
            return status.signed_in;
        }
        let signed_in = match load_credentials(profile_root, provider_key, base_url) {
            Ok(credentials) => credentials.is_some(),
            Err(error) => {
                tracing::warn!(%error, "failed to check IR sign-in status");
                false
            }
        };
        form.credential_status = Some(IrCredentialStatus {
            provider_key: provider_key.to_owned(),
            base_url: base_url.to_owned(),
            store,
            signed_in,
        });
        signed_in
    }

    pub(super) fn invalidate_credential_status(&mut self) {
        for form in &mut self.provider_forms {
            form.credential_status = None;
        }
    }

    pub(super) fn provider_form_mut(&mut self, index: usize) -> &mut IrLoginForm {
        if self.provider_forms.len() <= index {
            self.provider_forms.resize_with(index + 1, IrLoginForm::default);
        }
        &mut self.provider_forms[index]
    }

    pub(super) fn remove_provider_form(&mut self, index: usize) {
        if index < self.provider_forms.len() {
            self.provider_forms.remove(index);
        }
        self.busy_form_index = self.busy_form_index.and_then(|busy_index| {
            if busy_index == index {
                None
            } else if busy_index > index {
                Some(busy_index - 1)
            } else {
                Some(busy_index)
            }
        });
        self.message = self.message.take().and_then(|mut message| {
            message.provider_index = shifted_index_after_removal(message.provider_index, index);
            message.provider_index.map(|_| message)
        });
    }

    fn finish_logout(
        &mut self,
        profile: &mut ProfileConfig,
        paths: &ProfilePaths,
        index: usize,
        target: IrProviderUiTarget,
        text: Localizer,
        flush: impl FnOnce(),
    ) -> bool {
        let Some(previous) = profile
            .ir
            .providers
            .get(index)
            .filter(|entry| target.matches(&entry.provider, &entry.base_url))
        else {
            return false;
        };
        let mut next = profile.clone();
        let entry = &mut next.ir.providers[index];
        entry.enabled = false;
        entry.provider_key.clear();
        entry.account_id.clear();
        entry.account_display_name.clear();
        entry.last_login_at = None;
        if crate::ir::provider_key::configured_provider_key(previous)
            .is_some_and(|key| next.ir.primary_provider == key)
        {
            next.ir.primary_provider.clear();
            sync_ir_provider_roles(&mut next.ir);
        }
        flush();
        let result = commit_logout(paths, &next, previous);
        let ok = result.is_ok();
        let message = match result {
            Ok(_) => {
                *profile = next;
                self.invalidate_credential_status();
                tr!(text, "profile-ir-logout-success")
            }
            Err(error) => format!("{error:#}"),
        };
        self.message =
            Some(IrProviderUiMessage { provider_index: Some(index), target, ok, text: message });
        ok
    }

    /// 先にキューに入った設定保存が認証後の状態を上書きしないよう、
    /// 認証の変更を確定するときだけ書き込み完了を待つ。
    pub(super) fn poll(
        &mut self,
        profile: &mut ProfileConfig,
        paths: &ProfilePaths,
        text: Localizer,
        flush: impl FnOnce(),
    ) -> bool {
        self.register.poll_terms();
        if let Some((index, target)) = self.pending_logout.take() {
            return self.finish_logout(profile, paths, index, target, text, flush);
        }
        let Some(receiver) = &self.receiver else {
            return false;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(error @ std::sync::mpsc::TryRecvError::Disconnected) => Err(error.to_string()),
        };
        self.receiver = None;
        self.busy = false;
        let registering = std::mem::take(&mut self.registering);
        if registering && self.register.terms_stale.swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            // 規約が更新された。読み込み直して、もう一度同意してもらう。
            self.register.terms = None;
            self.register.agreed = false;
        }
        let form_index = self.busy_form_index.take();
        let target = self.busy_target.take();
        let result = result.and_then(|outcome| {
            let Some(index) = form_index.filter(|&index| {
                outcome.profile_root == paths.root_dir
                    && profile.ir.providers.get(index).is_some_and(|entry| {
                        outcome.target.matches(&entry.provider, &entry.base_url)
                    })
            }) else {
                return Err("IR provider settings changed during login".into());
            };
            validate_login_origin(
                &profile.ir,
                Some(index),
                &outcome.credentials.provider,
                &outcome.credentials.origin,
            )
            .map_err(|error| format!("{error:#}"))?;
            let credentials = &outcome.credentials;
            let mut next = profile.clone();
            let entry = &mut next.ir.providers[index];
            let was_primary = entry.role == IrProviderRoleConfig::Primary
                && next.ir.primary_provider == entry.provider_key;
            entry.enabled = true;
            entry.provider_key = credentials.provider.clone();
            entry.account_id = credentials.account_id.clone();
            entry.account_display_name = credentials.display_name.clone();
            entry.last_login_at = Some(now_unix_seconds());
            if !crate::ir::bokutachi::is_config(entry)
                && (next.ir.primary_provider.is_empty() || was_primary)
            {
                next.ir.primary_provider = credentials.provider.clone();
                entry.role = IrProviderRoleConfig::Primary;
            }
            sync_ir_provider_roles(&mut next.ir);
            flush();
            commit_login(paths, &next, credentials).map_err(|error| format!("{error:#}"))?;
            *profile = next;
            Ok((index, outcome))
        });
        match result {
            Ok((index, outcome)) => {
                self.invalidate_credential_status();
                if let Some(form) = self.provider_forms.get_mut(index) {
                    form.password.clear();
                }
                if registering {
                    self.register.clear_after_success();
                }
                self.message = Some(IrProviderUiMessage {
                    provider_index: Some(index),
                    target: outcome.target,
                    ok: true,
                    text: if registering {
                        tr!(
                            text,
                            "profile-ir-register-success",
                            "display_name" => outcome.credentials.display_name,
                        )
                    } else {
                        tr!(
                            text,
                            "profile-ir-login-success",
                            "display_name" => outcome.credentials.display_name,
                        )
                    },
                });
                true
            }
            Err(error) => {
                if registering {
                    self.register.message = Some((false, error.clone()));
                }
                self.message = target.and_then(|target| {
                    form_index.map(|form_index| IrProviderUiMessage {
                        provider_index: Some(form_index),
                        target,
                        ok: false,
                        text: error,
                    })
                });
                false
            }
        }
    }

    /// ログインタスクを起動する。
    pub(super) fn start_login(
        &mut self,
        form_index: usize,
        profile_root: std::path::PathBuf,
        provider: String,
        base_url: String,
    ) {
        let Some(form) = self.provider_forms.get(form_index) else {
            return;
        };
        let email = form.email.clone();
        let password = form.password.clone();
        let api_key = form.api_key.clone();
        self.provider_forms[form_index].api_key.clear();
        let (sender, receiver) = std::sync::mpsc::channel();
        self.receiver = Some(receiver);
        self.busy = true;
        self.busy_form_index = Some(form_index);
        self.busy_target = Some(IrProviderUiTarget::new(provider.clone(), base_url.clone()));
        self.message = None;
        tokio::spawn(async move {
            let outcome = async {
                let origin = credential_origin(&base_url)?;
                let tokens = if crate::ir::bokutachi::is_provider(&provider) {
                    crate::ir::bokutachi::BokutachiClient::new(&base_url)?
                        .validate_key(&api_key)
                        .await?
                } else if crate::ir::bms_ir::is_bms_ir_provider(&provider) {
                    crate::ir::bms_ir::BmsIrClient::new(&base_url)?.login(&email, &password).await?
                } else if crate::ir::rian_ir::is_rian_ir_provider(&provider) {
                    crate::ir::rian_ir::RianIrClient::new(&base_url)?
                        .login(&email, &password)
                        .await?
                } else {
                    crate::ir::bmz_official::BmzOfficialIrClient::anonymous(&base_url)?
                        .login(&email, &password)
                        .await?
                };
                anyhow::Ok(IrLoginOutcome {
                    target: IrProviderUiTarget::new(provider, base_url),
                    profile_root,
                    credentials: IrStoredCredentials {
                        provider: tokens.provider_key,
                        origin,
                        account_id: tokens.player.id,
                        display_name: tokens.player.display_name.unwrap_or(email),
                        access_token: tokens.access_token,
                        refresh_token: tokens.refresh_token,
                        expires_at: tokens.expires_at,
                    },
                })
            }
            .await
            .map_err(|error| format!("{error:#}"));
            let _ = sender.send(outcome);
        });
    }
}

impl IrRegisterState {
    pub(super) fn clear_after_success(&mut self) {
        self.name.clear();
        self.password.clear();
        self.confirm.clear();
        self.agreed = false;
        self.message = None;
    }

    fn poll_terms(&mut self) {
        let Some(receiver) = &self.terms_receiver else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(error @ std::sync::mpsc::TryRecvError::Disconnected) => Err(error.to_string()),
        };
        self.terms_receiver = None;
        self.terms_busy = false;
        match result {
            Ok(terms) => {
                // 版が変わったら、前の同意は引き継がない。
                if self.terms.as_ref().is_some_and(|old| old.version != terms.version) {
                    self.agreed = false;
                }
                self.terms = Some(terms);
                self.message = None;
            }
            Err(error) => {
                self.terms = None;
                self.agreed = false;
                self.message = Some((false, error));
            }
        }
    }

    /// 入力を確かめる。送れないときは表示する文。
    pub(super) fn input_error(&self, text: Localizer) -> Option<String> {
        use crate::ir::bms_ir::{
            BmsIrRegisterError, validate_register_name, validate_register_password,
        };
        if self.name.trim().is_empty() || self.password.is_empty() || self.confirm.is_empty() {
            return Some(tr!(text, "ir-register-error-input-missing"));
        }
        if let Err(error) = validate_register_name(&self.name) {
            return Some(register_error_text(text, &error));
        }
        if let Err(error) = validate_register_password(&self.password) {
            return Some(register_error_text(text, &error));
        }
        if self.password != self.confirm {
            return Some(tr!(text, "ir-register-error-password-mismatch"));
        }
        if self.terms.is_none() {
            return Some(register_error_text(
                text,
                &BmsIrRegisterError::TermsRequired { current: None },
            ));
        }
        if !self.agreed {
            return Some(tr!(text, "ir-register-error-terms-not-agreed"));
        }
        None
    }
}

/// 登録のエラーを、言語ごとの表示の文にする。サーバーの文もパスワードも載せない。
pub(crate) fn register_error_text(
    text: Localizer,
    error: &crate::ir::bms_ir::BmsIrRegisterError,
) -> String {
    match error.retry_after_minutes() {
        Some(minutes) => {
            let mut args = FluentArgs::new();
            args.set("minutes", minutes);
            text.format(error.message_key(), &args)
        }
        None => text.text(error.message_key()),
    }
}

fn register_failure_text(text: Localizer, error: &anyhow::Error) -> String {
    match crate::ir::bms_ir::register_error_from(error) {
        Some(known) => register_error_text(text, known),
        None => tr!(text, "ir-register-error-other"),
    }
}

impl IrLoginUiState {
    /// 規約を取りにいく。実行中なら何もしない。
    pub(super) fn start_fetch_terms(&mut self, base_url: String, text: Localizer) {
        if self.register.terms_busy {
            return;
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        self.register.terms_receiver = Some(receiver);
        self.register.terms_busy = true;
        self.register.message = None;
        tokio::spawn(async move {
            let result =
                async { crate::ir::bms_ir::BmsIrClient::new(&base_url)?.fetch_terms().await }
                    .await
                    .map_err(|_| tr!(text, "ir-register-terms-failed"));
            let _ = sender.send(result);
        });
    }

    /// 新しく登録して、そのままログインする。送れない入力のときは何もせず false。
    /// パスワードはここで取り出して入力欄から消す。
    pub(super) fn start_register(
        &mut self,
        form_index: usize,
        profile_root: std::path::PathBuf,
        provider: String,
        base_url: String,
        text: Localizer,
    ) -> bool {
        let client = crate::ir::bms_ir::BmsIrClient::new(&base_url);
        self.start_register_with(form_index, profile_root, provider, base_url, text, client)
    }

    /// `start_register` の本体。`client` は呼び出し側が作る（テストは偽のサーバーへつなぐ）。
    pub(super) fn start_register_with(
        &mut self,
        form_index: usize,
        profile_root: std::path::PathBuf,
        provider: String,
        base_url: String,
        text: Localizer,
        client: anyhow::Result<crate::ir::bms_ir::BmsIrClient>,
    ) -> bool {
        if self.busy {
            return false;
        }
        if let Some(error) = self.register.input_error(text) {
            self.register.message = Some((false, error));
            return false;
        }
        let Some(terms_version) = self.register.terms.as_ref().map(|terms| terms.version.clone())
        else {
            return false;
        };
        let name = self.register.name.trim().to_string();
        let password = std::mem::take(&mut self.register.password);
        self.register.confirm.clear();
        self.register.message = None;
        let stale = self.register.terms_stale.clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        self.receiver = Some(receiver);
        self.busy = true;
        self.registering = true;
        self.busy_form_index = Some(form_index);
        self.busy_target = Some(IrProviderUiTarget::new(provider.clone(), base_url.clone()));
        self.message = None;
        tokio::spawn(async move {
            let outcome = async {
                let client = client?;
                register_and_login(
                    &client,
                    &name,
                    password,
                    &terms_version,
                    IrProviderUiTarget::new(provider, base_url),
                    profile_root,
                )
                .await
            }
            .await
            .map_err(|error| {
                if let Some(crate::ir::bms_ir::BmsIrRegisterError::TermsRequired { .. }) =
                    crate::ir::bms_ir::register_error_from(&error)
                {
                    stale.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                register_failure_text(text, &error)
            });
            let _ = sender.send(outcome);
        });
        true
    }
}

/// 登録して、そのままログインした結果（保存する認証情報）にする。
async fn register_and_login(
    client: &crate::ir::bms_ir::BmsIrClient,
    name: &str,
    password: String,
    terms_version: &str,
    target: IrProviderUiTarget,
    profile_root: std::path::PathBuf,
) -> anyhow::Result<IrLoginOutcome> {
    let origin = credential_origin(&target.base_url)?;
    let registration = client.register(name, &password, terms_version).await?;
    drop(password);
    let player_id = registration.player_id.to_string();
    // 登録できたら、そのままログインして確かめる。確認に失敗しても
    // トークンは応答にしか出ないので、登録の結果を保存する。
    let tokens = match client.login(&player_id, &registration.game_token).await {
        Ok(tokens) => tokens,
        Err(error) => {
            tracing::warn!(%error, "BMS-IR login right after register failed; saving the registered token");
            crate::ir::types::IrAuthTokens {
                provider_key: crate::ir::bms_ir::BMS_IR_PROVIDER.to_string(),
                access_token: registration.game_token.clone(),
                refresh_token: String::new(),
                expires_at: None,
                player: crate::ir::types::IrPlayerInfo {
                    id: player_id,
                    email: None,
                    display_name: None,
                },
            }
        }
    };
    Ok(IrLoginOutcome {
        target,
        profile_root,
        credentials: IrStoredCredentials {
            provider: tokens.provider_key,
            origin,
            account_id: tokens.player.id,
            display_name: registration.player_name,
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
            expires_at: tokens.expires_at,
        },
    })
}

fn shifted_index_after_removal(current: Option<usize>, removed: usize) -> Option<usize> {
    current.and_then(|current| {
        if current == removed {
            None
        } else if current > removed {
            Some(current - 1)
        } else {
            Some(current)
        }
    })
}

pub(super) fn now_unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub(super) fn short_public_key(public_key: &str) -> String {
    if public_key.len() <= 16 {
        return public_key.to_string();
    }
    format!("{}…{}", &public_key[..8], &public_key[public_key.len() - 8..])
}
use super::*;
use std::path::{Path, PathBuf};

use crate::config::profile_config::IrCredentialStoreConfig;
use crate::ir::credentials::{
    IrStoredCredentials, commit_login, commit_logout, credential_origin, load_credentials,
    validate_login_origin,
};
use crate::paths::ProfilePaths;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bootstrap::profile_tests::ProfileTestDir;
    use crate::config::load::load_profile_config;

    fn completed_login(paths: &ProfilePaths, account: &str) -> IrLoginUiState {
        let entry = IrProviderConfig::bms_ir();
        let target = IrProviderUiTarget::new(entry.provider, entry.base_url);
        let (sender, receiver) = std::sync::mpsc::channel();
        let outcome = IrLoginOutcome {
            profile_root: paths.root_dir.clone(),
            target: target.clone(),
            credentials: IrStoredCredentials {
                provider: crate::ir::bms_ir::BMS_IR_PROVIDER.into(),
                origin: credential_origin(&target.base_url).unwrap(),
                account_id: account.into(),
                display_name: account.into(),
                access_token: "test".into(),
                refresh_token: "refresh".into(),
                expires_at: None,
            },
        };
        sender.send(Ok(outcome)).unwrap();
        IrLoginUiState {
            busy: true,
            busy_form_index: Some(0),
            busy_target: Some(target),
            receiver: Some(receiver),
            ..Default::default()
        }
    }

    #[test]
    fn auth_waits_for_queued_saves_and_only_updates_the_ui_after_commit() {
        let data = ProfileTestDir::new();
        let mut boot = data.boot();
        let paths = &boot.profile_paths;
        let profile = &mut boot.profile_config;
        let text = Localizer::new(profile.ui.locale());
        let mut state = completed_login(paths, "first");
        let target = state.busy_target.clone().unwrap();
        let mut queued = profile.clone();
        queued.updated_at += 1;
        let mut flushed = false;
        assert!(state.poll(profile, paths, text, || {
            crate::config::save::save_profile_config(&paths.profile_toml, &queued).unwrap();
            flushed = true;
        }));
        assert!(flushed);
        assert_eq!(profile.ir.primary_provider, crate::ir::bms_ir::BMS_IR_PROVIDER);
        assert_eq!(profile.ir.providers[0].account_id, "first");
        assert_eq!(load_profile_config(&paths.profile_toml).unwrap().ir, profile.ir);
        state.pending_logout = Some((0, target.clone()));
        assert!(state.poll(profile, paths, text, || {}));
        assert!(profile.ir.primary_provider.is_empty());
        assert!(!profile.ir.providers[0].enabled);
        assert!(profile.ir.providers[0].account_id.is_empty());
        assert!(
            load_credentials(&paths.root_dir, crate::ir::bms_ir::BMS_IR_PROVIDER, &target.base_url)
                .unwrap()
                .is_none()
        );
        assert_eq!(load_profile_config(&paths.profile_toml).unwrap().ir, profile.ir);
    }

    #[test]
    fn stale_settings_cannot_replace_or_remove_a_later_login() {
        let data = ProfileTestDir::new();
        let mut boot = data.boot();
        let paths = &boot.profile_paths;
        let profile = &mut boot.profile_config;
        let text = Localizer::new(profile.ui.locale());
        assert!(completed_login(paths, "first").poll(profile, paths, text, || {}));
        let mut stale = load_profile_config(&paths.profile_toml).unwrap();
        assert!(completed_login(paths, "winner").poll(profile, paths, text, || {}));
        let mut state = completed_login(paths, "late");
        let target = state.busy_target.clone().unwrap();
        assert!(!state.poll(&mut stale, paths, text, || {}));
        assert!(!state.message.take().unwrap().ok);
        state.pending_logout = Some((0, target.clone()));
        assert!(!state.poll(&mut stale, paths, text, || {}));
        assert!(!state.message.take().unwrap().ok);
        assert_eq!(stale.ir.providers[0].account_id, "first");
        let saved =
            load_credentials(&paths.root_dir, crate::ir::bms_ir::BMS_IR_PROVIDER, &target.base_url)
                .unwrap()
                .unwrap();
        assert_eq!(saved.account_id, "winner");
        assert_eq!(load_profile_config(&paths.profile_toml).unwrap().ir, profile.ir);
    }

    // ---- 新しく登録 ----

    const TEST_PASSWORD: &str = "pw-for-test-only";

    fn ready_register() -> IrLoginUiState {
        let mut state = IrLoginUiState::default();
        state.register.name = "Taro".into();
        state.register.password = TEST_PASSWORD.into();
        state.register.confirm = TEST_PASSWORD.into();
        state.register.agreed = true;
        state.register.terms = Some(crate::ir::bms_ir::BmsIrTerms {
            version: "2026-12".into(),
            url: "https://example.invalid/terms".into(),
            summary: "summary".into(),
            summary_ja: String::new(),
        });
        state
    }

    fn start_with_fake_server(
        state: &mut IrLoginUiState,
        paths: &ProfilePaths,
        base_url: &str,
        text: Localizer,
    ) -> bool {
        let entry = IrProviderConfig::bms_ir();
        state.provider_form_mut(0);
        state.start_register_with(
            0,
            paths.root_dir.clone(),
            entry.provider,
            entry.base_url,
            text,
            crate::ir::bms_ir::BmsIrClient::for_test(base_url),
        )
    }

    async fn finish(
        state: &mut IrLoginUiState,
        profile: &mut ProfileConfig,
        paths: &ProfilePaths,
        text: Localizer,
    ) -> bool {
        for _ in 0..500 {
            let done = state.poll(profile, paths, text, || {});
            if !state.busy {
                return done;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("the registration did not finish");
    }

    fn files_under(root: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    files.push(path);
                }
            }
        }
        files
    }

    #[tokio::test]
    async fn register_saves_the_token_logs_in_and_stays_logged_in_until_logout() {
        use crate::ir::bms_ir::test_server::{Reply, spawn_server};
        let (base_url, requests) = spawn_server(vec![
            Reply {
                status: "201 Created",
                headers: &[],
                body: r#"{"ok":true,"player_id":777,"player_name":"Taro","game_token":"tok-test"}"#,
            },
            Reply { status: "200 OK", headers: &[], body: r#"{"ok":true,"player_id":777}"# },
        ]);
        let data = ProfileTestDir::new();
        let mut boot = data.boot();
        let paths = &boot.profile_paths;
        let profile = &mut boot.profile_config;
        let text = Localizer::new(crate::i18n::AppLocale::En);
        let mut state = ready_register();

        assert!(start_with_fake_server(&mut state, paths, &base_url, text));
        assert!(
            state.register.password.is_empty(),
            "the password leaves memory when sending starts"
        );
        assert!(state.register.confirm.is_empty());
        assert!(finish(&mut state, profile, paths, text).await);

        // 登録の次に、同じトークンでそのままログインしている。
        let register_request = requests.recv().unwrap();
        assert!(register_request.starts_with("POST /api/bmz-player/v1/register "));
        let login_request = requests.recv().unwrap();
        assert!(login_request.starts_with("POST /api/bmz-player/v1/login "));
        let login_json: serde_json::Value =
            serde_json::from_str(login_request.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(login_json["player_id"], 777);
        assert!(login_json["game_token"] == "tok-test");

        // ログインの状態になり、入力は消えている。
        let message = state.message.as_ref().unwrap();
        assert!(message.ok, "{}", message.text);
        assert!(message.text.contains("Taro"), "{}", message.text);
        assert_eq!(profile.ir.primary_provider, crate::ir::bms_ir::BMS_IR_PROVIDER);
        assert_eq!(profile.ir.providers[0].account_id, "777");
        assert_eq!(profile.ir.providers[0].account_display_name, "Taro");
        assert!(state.register.name.is_empty() && !state.register.agreed);

        // 起動し直しても（ディスクから読み直しても）ログインしたまま。
        let base = IrProviderConfig::bms_ir().base_url;
        let provider = crate::ir::bms_ir::BMS_IR_PROVIDER;
        let saved = load_credentials(&paths.root_dir, provider, &base).unwrap().unwrap();
        assert_eq!(saved.account_id, "777");
        assert!(saved.access_token == "tok-test");
        let reloaded = load_profile_config(&paths.profile_toml).unwrap();
        assert_eq!(reloaded.ir, profile.ir);
        let store = reloaded.ir.credential_store;
        let mut fresh = IrLoginUiState::default();
        assert!(fresh.is_signed_in(0, &paths.root_dir, provider, &base, store));

        // パスワードはどのファイルにも残らない。
        for file in files_under(&paths.root_dir) {
            let bytes = std::fs::read(&file).unwrap();
            assert!(
                !bytes.windows(TEST_PASSWORD.len()).any(|w| w == TEST_PASSWORD.as_bytes()),
                "the password must not be written to {file:?}"
            );
        }

        // ログアウトで初めて外れる。
        state.pending_logout =
            Some((0, IrProviderUiTarget::new(IrProviderConfig::bms_ir().provider, base.clone())));
        assert!(state.poll(profile, paths, text, || {}));
        assert!(load_credentials(&paths.root_dir, provider, &base).unwrap().is_none());
        assert!(profile.ir.providers[0].account_id.is_empty());
        assert!(
            load_profile_config(&paths.profile_toml).unwrap().ir.providers[0].account_id.is_empty()
        );
    }

    #[tokio::test]
    async fn register_failures_show_their_own_text_and_save_nothing() {
        use crate::ir::bms_ir::test_server::{Reply, spawn_server};
        let text = Localizer::new(crate::i18n::AppLocale::En);
        let cases: [(&str, &str, &[(&str, &str)], &str); 4] = [
            (
                "429 Too Many Requests",
                r#"{"ok":false,"error":"rate_limited","retry_after":125}"#,
                &[("Retry-After", "125")],
                "3 more minute",
            ),
            ("403 Forbidden", r#"{"ok":false,"error":"registration_closed"}"#, &[], "closed"),
            ("503 Service Unavailable", r#"{"ok":false,"error":"db_busy"}"#, &[], "busy"),
            (
                "400 Bad Request",
                r#"{"ok":false,"error":"invalid_name"}"#,
                &[],
                "name cannot be used",
            ),
        ];
        for (status, body, headers, expected) in cases {
            let (base_url, _requests) = spawn_server(vec![Reply { status, headers, body }]);
            let data = ProfileTestDir::new();
            let mut boot = data.boot();
            let paths = &boot.profile_paths;
            let profile = &mut boot.profile_config;
            let mut state = ready_register();
            assert!(start_with_fake_server(&mut state, paths, &base_url, text));
            assert!(!finish(&mut state, profile, paths, text).await);
            let (ok, message) = state.register.message.clone().unwrap();
            assert!(!ok);
            assert!(message.contains(expected), "{message}");
            assert!(!message.contains(TEST_PASSWORD));
            assert!(profile.ir.providers[0].account_id.is_empty(), "not logged in");
            let base = IrProviderConfig::bms_ir().base_url;
            assert!(
                load_credentials(&paths.root_dir, crate::ir::bms_ir::BMS_IR_PROVIDER, &base)
                    .unwrap()
                    .is_none()
            );
            assert!(state.register.agreed, "other failures keep the agreement");
            assert!(state.register.password.is_empty(), "the password is never kept");
        }
    }

    #[tokio::test]
    async fn outdated_terms_drop_the_agreement_so_the_user_agrees_again() {
        use crate::ir::bms_ir::test_server::{Reply, spawn_server};
        let text = Localizer::new(crate::i18n::AppLocale::En);
        let (base_url, _requests) = spawn_server(vec![Reply {
            status: "400 Bad Request",
            headers: &[],
            body: r#"{"ok":false,"error":"terms_required","current_terms_version":"2027-01"}"#,
        }]);
        let data = ProfileTestDir::new();
        let mut boot = data.boot();
        let paths = &boot.profile_paths;
        let profile = &mut boot.profile_config;
        let mut state = ready_register();
        assert!(start_with_fake_server(&mut state, paths, &base_url, text));
        assert!(!finish(&mut state, profile, paths, text).await);
        assert!(state.register.terms.is_none(), "the old terms are dropped");
        assert!(!state.register.agreed, "an old agreement does not carry over");
        assert!(state.register.message.as_ref().unwrap().1.contains("terms"));
    }

    #[test]
    fn register_input_is_checked_before_anything_is_sent() {
        let text = Localizer::new(crate::i18n::AppLocale::En);
        assert!(ready_register().register.input_error(text).is_none());

        let mut state = ready_register();
        state.register.confirm = "different".into();
        assert!(state.register.input_error(text).unwrap().contains("do not match"));

        let mut state = ready_register();
        state.register.agreed = false;
        assert!(state.register.input_error(text).unwrap().contains("agree"));

        let mut state = ready_register();
        state.register.terms = None;
        assert!(state.register.input_error(text).unwrap().contains("terms"));

        let mut state = ready_register();
        state.register.password = "12345".into();
        state.register.confirm = "12345".into();
        assert!(state.register.input_error(text).unwrap().contains("6 to 1024"));

        let mut state = ready_register();
        state.register.name = "  ".into();
        assert!(state.register.input_error(text).is_some());
    }

    #[test]
    fn agreement_resets_when_the_terms_version_changes() {
        let mut state = ready_register();
        let (sender, receiver) = std::sync::mpsc::channel();
        sender
            .send(Ok(crate::ir::bms_ir::BmsIrTerms {
                version: "2027-01".into(),
                url: String::new(),
                summary: String::new(),
                summary_ja: String::new(),
            }))
            .unwrap();
        state.register.terms_receiver = Some(receiver);
        state.register.terms_busy = true;
        state.register.poll_terms();
        assert_eq!(state.register.terms.as_ref().unwrap().version, "2027-01");
        assert!(!state.register.agreed);
    }
}
