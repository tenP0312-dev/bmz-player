//! IR の「サイトの設定」の画面の状態。通信は tokio タスクで行い、
//! 結果は次のフレーム以降に [`IrSiteSettingsUi::poll`] で反映する。

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use serde_json::Value;

use crate::ir::bms_ir::BmsIrClient;
use crate::ir::bms_ir::site_settings::{
    SiteSettings, SiteSettingsError, SiteSettingsSaved, apply_changes, changes,
};

/// どのアカウントの設定を出しているか。変わったら読み直す。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct IrSiteAccount {
    pub(super) profile_root: PathBuf,
    pub(super) provider_key: String,
    pub(super) base_url: String,
    pub(super) account_id: String,
}

#[derive(Default)]
pub(super) enum IrSitePhase {
    #[default]
    NotLoaded,
    Loading,
    Unsupported,
    Failed(SiteSettingsError),
    Loaded(Box<IrSiteForm>),
}

pub(super) struct IrSiteForm {
    /// サーバーの今の値と選択肢。
    pub(super) server: SiteSettings,
    /// 画面で変えている値。
    pub(super) draft: Value,
    pub(super) saving: bool,
    /// 保存の前にサイトの値が変わっていた。利用者がどちらにするか選ぶ。
    pub(super) conflict: bool,
    pub(super) notice: Option<IrSiteNotice>,
}

impl IrSiteForm {
    fn new(server: SiteSettings) -> Self {
        let draft = server.settings.clone();
        Self { server, draft, saving: false, conflict: false, notice: None }
    }

    pub(super) fn changes(&self) -> Option<Value> {
        changes(&self.server.settings, &self.draft)
    }

    /// 自分の変更を捨てて、サーバーの値に戻す。
    pub(super) fn discard(&mut self) {
        self.draft = self.server.settings.clone();
        self.conflict = false;
        self.notice = None;
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum IrSiteNotice {
    Saved { pending: bool },
    Failed(SiteSettingsError),
}

enum IrSiteReply {
    Loaded(Result<Option<SiteSettings>, SiteSettingsError>),
    Saved(Result<SiteSettingsSaved, SiteSettingsError>),
}

#[derive(Default)]
pub(super) struct IrSiteSettingsUi {
    account: Option<IrSiteAccount>,
    pub(super) phase: IrSitePhase,
    /// 「サイトの設定に合わせる」を ON にする前の確認を出している。
    pub(super) confirm_follow: bool,
    receiver: Option<Receiver<IrSiteReply>>,
}

impl IrSiteSettingsUi {
    /// アカウントが変わったら、前の内容と実行中の結果を捨てる。
    pub(super) fn sync_account(&mut self, account: &IrSiteAccount) {
        if self.account.as_ref() != Some(account) {
            *self = Self { account: Some(account.clone()), ..Self::default() };
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.receiver.is_some()
    }

    pub(super) fn start_load(&mut self) {
        let Some(account) = self.account.clone() else { return };
        let client = BmsIrClient::new(&account.base_url);
        self.start_load_with(client);
    }

    /// `start_load` の本体。テストは偽のサーバーへつなぐ `client` を渡す。
    fn start_load_with(&mut self, client: anyhow::Result<BmsIrClient>) {
        if self.busy() {
            return;
        }
        let Some(account) = self.account.clone() else { return };
        let (sender, receiver) = std::sync::mpsc::channel();
        self.receiver = Some(receiver);
        self.phase = IrSitePhase::Loading;
        self.confirm_follow = false;
        tokio::spawn(async move {
            let result = async {
                let client = client.map_err(|_| SiteSettingsError::Network)?;
                let token = game_token(&account).await?;
                client.load_site_settings(&account.account_id, &token).await
            }
            .await;
            let _ = sender.send(IrSiteReply::Loaded(result));
        });
    }

    /// 変えた項目があるときだけ、1回だけ送る。
    pub(super) fn start_save(&mut self) {
        let Some(account) = self.account.clone() else { return };
        let client = BmsIrClient::new(&account.base_url);
        self.start_save_with(client);
    }

    fn start_save_with(&mut self, client: anyhow::Result<BmsIrClient>) {
        if self.busy() {
            return;
        }
        let Some(account) = self.account.clone() else { return };
        let IrSitePhase::Loaded(form) = &mut self.phase else { return };
        let Some(changes) = form.changes() else { return };
        if form.server.version.is_empty() {
            return;
        }
        let version = form.server.version.clone();
        form.saving = true;
        form.notice = None;
        let (sender, receiver) = std::sync::mpsc::channel();
        self.receiver = Some(receiver);
        tokio::spawn(async move {
            let result = async {
                let client = client.map_err(|_| SiteSettingsError::Network)?;
                let token = game_token(&account).await?;
                client.update_site_settings(&account.account_id, &token, &version, &changes).await
            }
            .await;
            let _ = sender.send(IrSiteReply::Saved(result));
        });
    }

    /// 終わった通信を反映する。保存に成功したら、作り直し中かどうかを返す。
    pub(super) fn poll(&mut self) -> Option<bool> {
        let reply = match self.receiver.as_ref()?.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                self.receiver = None;
                match &mut self.phase {
                    IrSitePhase::Loaded(form) => {
                        form.saving = false;
                        form.notice = Some(IrSiteNotice::Failed(SiteSettingsError::Network));
                    }
                    phase => *phase = IrSitePhase::Failed(SiteSettingsError::Network),
                }
                return None;
            }
        };
        self.receiver = None;
        self.apply(reply)
    }

    fn apply(&mut self, reply: IrSiteReply) -> Option<bool> {
        match reply {
            IrSiteReply::Loaded(result) => {
                self.phase = match result {
                    Ok(Some(settings)) => IrSitePhase::Loaded(Box::new(IrSiteForm::new(settings))),
                    Ok(None) | Err(SiteSettingsError::Unsupported) => IrSitePhase::Unsupported,
                    Err(error) => IrSitePhase::Failed(error),
                };
                None
            }
            IrSiteReply::Saved(result) => {
                let IrSitePhase::Loaded(form) = &mut self.phase else { return None };
                form.saving = false;
                match result {
                    Ok(saved) => {
                        form.server.version = saved.version;
                        form.server.settings = saved.settings.unwrap_or_else(|| form.draft.clone());
                        form.discard();
                        form.notice = Some(IrSiteNotice::Saved { pending: saved.pending });
                        return Some(saved.pending);
                    }
                    Err(SiteSettingsError::Conflict { version, settings: Some(settings) }) => {
                        // 自分が変えた項目だけを、サイトの新しい値の上へ置き直す。
                        let mine = form.changes();
                        form.server.version = version;
                        form.server.settings = settings;
                        form.draft = form.server.settings.clone();
                        if let Some(mine) = mine {
                            apply_changes(&mut form.draft, &mine);
                        }
                        form.conflict = true;
                    }
                    Err(SiteSettingsError::Unsupported) => self.phase = IrSitePhase::Unsupported,
                    Err(error) => form.notice = Some(IrSiteNotice::Failed(error)),
                }
                None
            }
        }
    }
}

async fn game_token(account: &IrSiteAccount) -> Result<String, SiteSettingsError> {
    crate::ir::sync::ensure_fresh_credentials(
        &account.profile_root,
        &account.provider_key,
        &account.base_url,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs() as i64),
    )
    .await
    .map(|credentials| credentials.access_token)
    .map_err(|_| SiteSettingsError::SignIn)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str) -> IrSiteAccount {
        IrSiteAccount {
            profile_root: PathBuf::new(),
            provider_key: "bms-ir".into(),
            base_url: "https://www.bms-ir.org".into(),
            account_id: id.into(),
        }
    }

    fn settings(version: &str, value: Value) -> SiteSettings {
        SiteSettings { version: version.into(), settings: value, options: Default::default() }
    }

    fn loaded(value: Value) -> IrSiteSettingsUi {
        let mut ui = IrSiteSettingsUi::default();
        ui.sync_account(&account("42"));
        ui.apply(IrSiteReply::Loaded(Ok(Some(settings("v1", value)))));
        ui
    }

    fn form(ui: &mut IrSiteSettingsUi) -> &mut IrSiteForm {
        match &mut ui.phase {
            IrSitePhase::Loaded(form) => form,
            _ => panic!("not loaded"),
        }
    }

    #[test]
    fn unsupported_server_has_no_form() {
        for result in [Ok(None), Err(SiteSettingsError::Unsupported)] {
            let mut ui = IrSiteSettingsUi::default();
            ui.sync_account(&account("42"));
            ui.apply(IrSiteReply::Loaded(result));
            assert!(matches!(ui.phase, IrSitePhase::Unsupported));
        }
    }

    #[test]
    fn saved_settings_replace_the_draft_and_report_pending() {
        let mut ui = loaded(serde_json::json!({"folders": {"dan": false}}));
        form(&mut ui).draft["folders"]["dan"] = Value::Bool(true);

        let event = ui.apply(IrSiteReply::Saved(Ok(SiteSettingsSaved {
            version: "v2".into(),
            settings: None,
            pending: true,
        })));

        assert_eq!(event, Some(true));
        let form = form(&mut ui);
        assert_eq!(form.server.version, "v2");
        assert_eq!(form.changes(), None);
        assert_eq!(form.draft["folders"]["dan"], Value::Bool(true));
    }

    #[test]
    fn conflict_keeps_my_changes_on_top_of_the_site_values() {
        let mut ui = loaded(serde_json::json!({"folders": {"dan": false, "popular": false}}));
        form(&mut ui).draft["folders"]["dan"] = Value::Bool(true);

        let event = ui.apply(IrSiteReply::Saved(Err(SiteSettingsError::Conflict {
            version: "v5".into(),
            settings: Some(serde_json::json!({"folders": {"dan": false, "popular": true}})),
        })));

        assert_eq!(event, None);
        assert!(!ui.busy(), "no automatic resend");
        let form = form(&mut ui);
        assert!(form.conflict);
        assert_eq!(form.server.version, "v5");
        assert_eq!(form.changes(), Some(serde_json::json!({"folders": {"dan": true}})));
        assert_eq!(form.draft["folders"]["popular"], Value::Bool(true));
        form.discard();
        assert_eq!(form.changes(), None);
    }

    #[test]
    fn failed_save_keeps_the_draft() {
        for error in [
            SiteSettingsError::SignIn,
            SiteSettingsError::RateLimited { retry_after_seconds: Some(60) },
            SiteSettingsError::Busy,
        ] {
            let mut ui = loaded(serde_json::json!({"folders": {"dan": false}}));
            form(&mut ui).draft["folders"]["dan"] = Value::Bool(true);
            assert_eq!(ui.apply(IrSiteReply::Saved(Err(error.clone()))), None);
            let form = form(&mut ui);
            assert_eq!(form.notice, Some(IrSiteNotice::Failed(error)));
            assert!(form.changes().is_some());
        }
    }

    #[test]
    fn nothing_is_sent_without_changes() {
        let mut ui = loaded(serde_json::json!({"folders": {"dan": false}}));
        // tokio の無いテストなので、送ろうとすれば panic する。
        ui.start_save_with(Err(anyhow::anyhow!("unused")));
        assert!(!ui.busy());
    }

    #[test]
    fn another_account_drops_the_form() {
        let mut ui = loaded(serde_json::json!({}));
        ui.sync_account(&account("42"));
        assert!(matches!(ui.phase, IrSitePhase::Loaded(_)));
        ui.sync_account(&account("43"));
        assert!(matches!(ui.phase, IrSitePhase::NotLoaded));
    }
}
