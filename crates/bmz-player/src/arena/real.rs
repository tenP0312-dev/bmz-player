//! Arena の箱（feature `arena` が ON のとき）。
//!
//! 空のあいだ（既定）は `Option::None` を 1 つ持つだけで、スレッド・runtime・ソケット・
//! タイマー・チャンネルのどれも作りません。BMS-IR のログイン情報も、`open` まで読みません。

use std::path::Path;

use bmz_bmsir_arena::session::ChartCheckRequest;
use bmz_bmsir_arena::{
    ArenaController, ArenaHandle, ArenaLogin, ArenaPanelState, Hello, LoginError, RulesetProfile,
    ScreenState,
};
use bmz_gameplay::rule::RuleMode;

use super::ArenaScreen;

/// `open` が開けなかった理由。画面に出す。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// BMS-IR にログインしていない（または保存されたログインが読めない）。
    NoCredentials,
    /// このルール（DX）には Arena のルールがない。
    UnsupportedRule,
    /// 接続先が BMS-IR ではない、または URL が作れない。
    EndpointRefused,
    /// スレッドを作れなかった。
    StartFailed,
}

/// 開いているあいだだけ存在する中身。
struct Running {
    controller: ArenaController,
    profile_id: String,
    rule_mode: RuleMode,
    /// 最後に Arena へ渡した選曲カーソルの譜面と、答えた `chart_check`（それぞれ 1 回だけ送る）。
    selected_md5: Option<String>,
    answered_check: Option<ChartCheckRequest>,
}

#[derive(Default)]
pub struct ArenaSlot {
    running: Option<Running>,
    /// 閉じているあいだも覚えておく画面（`open` の最初の `state` に使う）。1 byte。
    screen: ArenaScreen,
    last_error: Option<OpenError>,
}

fn screen_state(screen: ArenaScreen) -> ScreenState {
    match screen {
        ArenaScreen::Select => ScreenState::Select,
        ArenaScreen::Decide => ScreenState::Decide,
        ArenaScreen::Play => ScreenState::Play,
        ArenaScreen::Result => ScreenState::Result,
        ArenaScreen::Course => ScreenState::Course,
        ArenaScreen::Practice => ScreenState::Practice,
        ArenaScreen::Autoplay => ScreenState::Autoplay,
        ArenaScreen::Replay => ScreenState::Replay,
    }
}

/// `Lr2Oraja` は `lr2`、`Beatoraja` は `oraja`。`Dx`・`Lr2`・`NantokaMania` に Arena のルールはない。
pub(crate) fn ruleset_profile(rule_mode: RuleMode) -> Option<RulesetProfile> {
    match rule_mode {
        RuleMode::Lr2Oraja => Some(RulesetProfile::Lr2),
        RuleMode::Beatoraja => Some(RulesetProfile::Oraja),
        RuleMode::Dx | RuleMode::Lr2 | RuleMode::NantokaMania => None,
    }
}

impl ArenaSlot {
    pub fn is_open(&self) -> bool {
        self.running.is_some()
    }

    /// 最後に `open` が失敗した理由。成功するか `close` で消える。
    pub fn last_error(&self) -> Option<&OpenError> {
        self.last_error.as_ref()
    }

    /// 接続の状態。閉じているときは `None`。
    pub fn panel(&self) -> Option<ArenaPanelState> {
        self.running.as_ref().map(|running| running.controller.panel())
    }

    /// 画面の操作（ルーム・推薦）を送るためのハンドル。閉じているときは `None`。
    pub fn handle(&self) -> Option<ArenaHandle> {
        self.running.as_ref().map(|running| running.controller.handle())
    }

    /// 選曲画面で呼ぶ。開いているときだけ、カーソルの譜面を Arena に渡し、`chart_check` に
    /// 曲 DB（読み取りのみ）で答える。閉じているときは `selected` も呼ばず、何もしない。
    pub fn sync_select(&mut self, library_db: &Path, selected: impl FnOnce() -> Option<String>) {
        let Some(running) = &mut self.running else {
            return;
        };
        let handle = running.controller.handle();
        let selected = selected();
        if selected != running.selected_md5 {
            handle.set_selected_chart(selected.clone());
            running.selected_md5 = selected;
        }
        let Some(request) = handle.panel().pending_chart_check else {
            running.answered_check = None;
            return;
        };
        if running.answered_check.as_ref() == Some(&request) {
            return;
        }
        running.answered_check = Some(request.clone());
        let library_db = library_db.to_path_buf();
        // 答えを引くあいだだけの短いスレッド（確認が来たときだけ作る）。
        std::thread::spawn(move || {
            let answer = super::chart_lookup::check_chart(&library_db, &request.md5);
            handle.report_chart_check(
                request.match_id,
                request.md5,
                answer.available,
                answer.totalnotes,
                answer.play_mode,
            );
        });
    }

    /// 結果画面の通常の IR 送信が済んだか（`ready` の条件）。閉じているときは何もしない。
    pub fn set_result_settled(&self, settled: bool) {
        if let Some(running) = &self.running {
            running.controller.handle().set_result_settled(settled);
        }
    }

    /// 切断・`replaced` のあとの手動の再接続。閉じているときは何もしない。
    pub fn reconnect(&self) {
        if let Some(running) = &self.running {
            running.controller.reconnect();
        }
    }

    /// 画面が変わったときに呼ぶ。閉じているあいだは値を覚えるだけ。
    pub fn set_screen(&mut self, screen: ArenaScreen) {
        if self.screen == screen {
            return;
        }
        self.screen = screen;
        if let Some(running) = &self.running {
            running.controller.set_screen(screen_state(screen));
        }
    }

    /// モード選択の「アリーナ」で選んだとき: `open` と同じ処理で接続する。
    /// 開けなければ、モード選択に出す理由の翻訳キーを返す（何も作られていない）。
    pub fn enter_mode(
        &mut self,
        profile_root: &Path,
        profile_id: &str,
        rule_mode: RuleMode,
    ) -> Result<(), &'static str> {
        self.open(profile_root, profile_id, rule_mode).map_err(|error| match error {
            OpenError::NoCredentials => "arena-status-no-credentials",
            OpenError::UnsupportedRule => "arena-status-unsupported-rule",
            OpenError::EndpointRefused => "arena-open-endpoint-refused",
            OpenError::StartFailed => "arena-open-start-failed",
        })
    }

    /// Arena を開く。ここで初めて BMS-IR のログインを読み、接続スレッドを作る。
    pub fn open(
        &mut self,
        profile_root: &Path,
        profile_id: &str,
        rule_mode: RuleMode,
    ) -> Result<(), OpenError> {
        self.close();
        let result = Self::prepare(profile_root, rule_mode)
            .and_then(|(url, hello)| self.start(url, hello, profile_id, rule_mode));
        self.last_error = result.clone().err();
        result
    }

    fn prepare(profile_root: &Path, rule_mode: RuleMode) -> Result<(String, Hello), OpenError> {
        let ruleset_profile = ruleset_profile(rule_mode).ok_or(OpenError::UnsupportedRule)?;
        let base_url = crate::ir::bms_ir::BMS_IR_DEFAULT_BASE_URL;
        let credentials = match crate::ir::credentials::load_credentials(
            profile_root,
            crate::ir::bms_ir::BMS_IR_PROVIDER,
            base_url,
        ) {
            Ok(Some(credentials)) => credentials,
            Ok(None) => return Err(OpenError::NoCredentials),
            Err(error) => {
                tracing::warn!(%error, "arena: failed to read the BMS-IR login");
                return Err(OpenError::NoCredentials);
            }
        };
        let hello = bmz_bmsir_arena::build_hello(ArenaLogin {
            account_id: &credentials.account_id,
            game_token: &credentials.access_token,
            ruleset_profile,
            build_hash: env!("BMZ_BUILD_COMMIT"),
            body_version: env!("CARGO_PKG_VERSION"),
        })
        .map_err(|LoginError::NoCredentials| OpenError::NoCredentials)?;
        let url = bmz_bmsir_arena::arena_ws_url(base_url).map_err(|error| {
            tracing::error!(%error, "arena: no connection URL");
            OpenError::EndpointRefused
        })?;
        Ok((url, hello))
    }

    /// 接続先が BMS-IR であることを確かめてから、スレッドを作る唯一の場所。
    fn start(
        &mut self,
        url: String,
        hello: Hello,
        profile_id: &str,
        rule_mode: RuleMode,
    ) -> Result<(), OpenError> {
        if let Err(error) = crate::fork_policy::ensure_arena_url_allowed(&url) {
            tracing::error!(%error, "arena: connection refused by the BMS-IR-only policy");
            return Err(OpenError::EndpointRefused);
        }
        let controller =
            ArenaController::spawn(url, hello, screen_state(self.screen)).map_err(|error| {
                tracing::error!(%error, "arena: failed to start");
                OpenError::StartFailed
            })?;
        tracing::info!("BMS-IR Arena opened");
        self.running = Some(Running {
            controller,
            profile_id: profile_id.to_owned(),
            rule_mode,
            selected_md5: None,
            answered_check: None,
        });
        Ok(())
    }

    /// Arena を閉じる。スレッドを止めて、ソケットを閉じる（待たずに返る）。
    pub fn close(&mut self) {
        self.last_error = None;
        if self.running.take().is_some() {
            tracing::info!("BMS-IR Arena closed");
        }
    }

    /// 開いたときと別のプロファイル・ルールになっていたら閉じる。
    pub fn close_if_stale(&mut self, profile_id: &str, rule_mode: RuleMode) {
        if self.running.as_ref().is_some_and(|running| {
            running.profile_id != profile_id || running.rule_mode != rule_mode
        }) {
            self.close();
        }
    }

    /// 終了時: スレッドの終了まで待つ。
    pub fn shutdown(&mut self) {
        self.last_error = None;
        if let Some(running) = self.running.take() {
            running.controller.shutdown();
        }
    }
}

#[cfg(test)]
mod tests;
