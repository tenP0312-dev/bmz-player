use super::*;
use crate::config::key_config::key_button_rejection;
use std::time::Instant;
use winit::event::ElementState;
use winit::keyboard::{Key, KeyCode, PhysicalKey};

/// 設定パネルの出力デバイス選択 ComboBox 用キャッシュ。
#[derive(Default)]
pub(super) struct AudioDevicePickerState {
    /// 列挙済み出力デバイス名(ASIO ならドライバ名)。
    pub(super) names: Vec<String>,
    /// `names` を列挙したときのバックエンド。変化したら再列挙する。
    pub(super) backend: Option<AudioBackend>,
}

impl EguiLayer {
    /// `show_fps` は右上 FPS オーバーレイの初期表示状態。
    pub fn new(
        window: &Window,
        show_fps: bool,
        font_search_paths: Vec<PathBuf>,
        ir_manual: crate::ir::manual_job::IrManualHandle,
    ) -> Self {
        let ctx = egui::Context::default();
        // 倍率はプロファイル設定で管理し、egui 標準ショートカットとの競合を避ける。
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        let font_coverage = bmz_render::FontCoverage::Japanese;
        install_cjk_fonts(&ctx, font_coverage, &font_search_paths);
        let state = egui_winit::State::new(
            ctx.clone(),
            ViewportId::ROOT,
            window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        Self {
            ctx,
            state,
            text_focus: false,
            #[cfg(windows)]
            deferred_editor: Vec::new(),
            #[cfg(windows)]
            raw_keys: Default::default(),
            font_coverage,
            font_search_paths,
            visible: false,
            fullscreen_menu: false,
            last_menu_page: None,
            settings_diff: SettingsDiffTracker::default(),
            result_panel: ResultPanelState::default(),
            merge_folders: Default::default(),
            download_list: Default::default(),
            debug_log_filter: DebugLogFilter::default(),
            debug_log_autoscroll: true,
            show_fps,
            key_config: EguiKeyConfigUiState::default(),
            course_editor: CourseEditorUiState::default(),
            skin_ui_path_cache: SkinUiPathCache::default(),
            license_notice_text: None,
            update_dialog_active: false,
            delete_score_dialog_active: false,
            ir_hint: IrConnectHint::default(),
            settings_new_root_path: String::new(),
            settings_add_root_error: String::new(),
            settings_new_table_url: String::new(),
            settings_add_table_error: String::new(),
            score_import_path: String::new(),
            score_import_kind: ScoreImportKind::default(),
            score_import_device_type: InputDeviceKind::Keyboard,
            score_import_status: String::new(),
            score_import_error: String::new(),
            replay_import_path: String::new(),
            replay_import_device_type: InputDeviceKind::Keyboard,
            replay_import_overwrite: false,
            replay_import_status: String::new(),
            replay_import_error: String::new(),
            replay_import_progress: None,
            song_import: SongImportUi::default(),
            audio_device_picker: AudioDevicePickerState::default(),
            obs_scene_picker: ObsScenePickerState::default(),
            hand_camera_picker: HandCameraPickerState::default(),
            ir_login: IrLoginUiState::default(),
            ir_manual: IrManualUi::new(ir_manual),
            profile_manager: ProfileManagerUiState::default(),
            directory_open_status: None,
            storage_description: None,
            cache_cleanup: None,
            textures_lost: false,
        }
    }

    /// The new renderer has no egui textures. egui sends textures only as
    /// deltas, so the next frame carries the whole font atlas again.
    pub fn restore_textures_after_renderer_recreation(&mut self) {
        self.textures_lost = true;
    }

    /// Fonts exist only after `run_ui`, so this runs on that frame's output.
    fn resend_lost_textures(&mut self, delta: &mut egui::TexturesDelta) {
        if std::mem::take(&mut self.textures_lost) {
            prepend_full_font_texture(&self.ctx, delta);
        }
    }

    fn open_bmz_menu(&mut self) {
        // IR のページのタブは、メニューを開いている間だけ覚える。
        if !self.visible {
            self.ir_login.tab = Default::default();
        }
        open_menu_window(&self.ctx, &mut self.visible);
        self.last_menu_page = None;
        self.profile_manager.summaries.invalidate();
    }

    fn reset_menu_session_caches(&mut self) {
        self.last_menu_page = None;
        self.profile_manager.summaries.invalidate();
        self.settings_diff.clear();
    }

    /// BMZ メニューの表示状態を反転する (F1)。
    pub fn toggle(&mut self) {
        if self.visible {
            self.visible = false;
            self.fullscreen_menu = false;
            self.cancel_key_config_listening();
            self.reset_menu_session_caches();
        } else {
            self.open_bmz_menu();
            self.result_panel.request_raise();
        }
        tracing::info!(visible = self.visible, "egui menu toggled");
    }

    /// ESC で BMZ メニューを閉じる。
    ///
    /// 文字入力中など egui が ESC を消費したときと、プルダウン等のポップアップを
    /// 表示中は、egui 側の「入力・ポップアップを閉じる」を優先してメニューは残す。
    /// ポップアップはキーボードフォーカスを持たず egui-winit が未消費と報告するため、
    /// その ESC は [`MenuEscape::KeptForPopup`] として画面側へ渡さない。
    pub fn close_on_escape(&mut self, egui_consumed: bool) -> MenuEscape {
        let action = menu_escape_action(&self.ctx, self.visible, egui_consumed);
        if action == MenuEscape::ClosedMenu {
            self.toggle();
        }
        action
    }

    /// BMZ メニューを表示中か。
    pub fn is_menu_visible(&self) -> bool {
        self.visible
    }

    /// BMZ メニューを閉じる（コントローラーのE4短押し）。
    pub fn close_menu(&mut self) {
        if self.visible {
            self.toggle();
        }
    }

    /// 選曲画面の「詳細設定」から BMZ メニューを開く。表示中のページは維持する。
    pub fn open_advanced_settings(&mut self) {
        self.open_bmz_menu();
        tracing::info!("egui advanced settings opened from select");
    }

    /// モード選択の「設定」から、BMZ メニューを全画面の設定画面として開く。
    /// 閉じる操作（Escape・戻るボタン・コントローラーの戻る）はオーバーレイと同じ。
    pub fn open_settings_scene(&mut self) {
        self.open_bmz_menu();
        self.fullscreen_menu = true;
        tracing::info!("egui settings scene opened from mode select");
    }

    /// モード選択のノンストップミックスから、編集画面を全画面の専用画面として開く。
    /// 設定の専用画面と同じ入れ物で、最初に出すページが編集画面。閉じる操作も同じ。
    pub fn open_nonstop_editor_scene(&mut self) {
        self.open_bmz_menu();
        self.fullscreen_menu = true;
        SettingsNavigation::select(&self.ctx, SettingsPage::NonstopEditor);
        tracing::info!("egui nonstop editor scene opened from mode select");
    }

    pub(crate) fn ir_hint_wanted(&self, profile: &ProfileConfig) -> bool {
        !self.visible && self.ir_hint.wanted(profile)
    }

    /// BMZ メニューの IR タブを開く（未接続の案内のボタン）。
    fn open_ir_settings(&mut self) {
        self.open_bmz_menu();
        SettingsNavigation::select(&self.ctx, SettingsPage::Ir);
        self.ir_login.tab = IrTab::Account;
        tracing::info!("egui IR settings opened from the connect hint");
    }

    /// 全画面の設定画面として出しているか。
    pub fn is_settings_scene(&self) -> bool {
        self.visible && self.fullscreen_menu
    }

    /// 試聴・試奏のあと、BMZ メニューをノンストップミックスの編集画面で開く。
    pub fn open_nonstop_editor(&mut self) {
        self.open_bmz_menu();
        SettingsNavigation::select(&self.ctx, SettingsPage::NonstopEditor);
        tracing::info!("egui nonstop editor opened after a trial");
    }

    /// 選曲画面の設定フォルダから、BMZ メニューの「曲・難易度表」タブのデータ移行（スコアのインポート）を開く。
    pub fn open_data_migration(&mut self) {
        self.open_bmz_menu();
        SettingsNavigation::select_section(&self.ctx, SettingsPage::Songs, "settings_score_import");
        tracing::info!("egui data migration opened from select");
    }

    /// 選曲画面の設定フォルダから BMS-IR のログインを始める。
    /// 始められないとき（実行中・BMS-IR の枠がない）は false。
    pub fn start_settings_ir_login(
        &mut self,
        profile: &ProfileConfig,
        profile_root: &Path,
        login_id: &str,
        password: &str,
    ) -> bool {
        if self.ir_login.busy {
            return false;
        }
        let Some((index, provider)) = profile
            .ir
            .providers
            .iter()
            .enumerate()
            .find(|(_, provider)| crate::ir::bms_ir::is_bms_ir_config(provider))
        else {
            return false;
        };
        let form = self.ir_login.provider_form_mut(index);
        form.email = login_id.to_string();
        form.password = password.to_string();
        self.ir_login.start_login(
            index,
            profile_root.to_path_buf(),
            provider.provider.clone(),
            provider.base_url.clone(),
            Localizer::new(profile.ui.locale()),
        );
        true
    }

    /// 保存してあるログイン情報が変わったときに、画面の状態を読み直す。
    pub(crate) fn invalidate_ir_credential_status(&mut self) {
        self.ir_login.invalidate_credential_status();
    }

    /// ログインの実行中か。
    pub fn ir_login_busy(&self) -> bool {
        self.ir_login.busy
    }

    /// 直近のログイン結果（成功か、表示する文）。
    pub fn ir_login_result(&self) -> Option<(bool, String)> {
        self.ir_login.message.as_ref().map(|message| (message.ok, message.text.clone()))
    }

    /// 設定フォルダの「新しく登録」の入力の状態（表示用。パスワードの中身は出さない）。
    pub fn ir_register_snapshot(
        &self,
        locale: crate::i18n::AppLocale,
    ) -> crate::screens::settings_model::IrRegisterExtras {
        let register = &self.ir_login.register;
        crate::screens::settings_model::IrRegisterExtras {
            name: register.name.clone(),
            password_typed: !register.password.is_empty(),
            confirm_typed: !register.confirm.is_empty(),
            terms_version: register
                .terms
                .as_ref()
                .map(|terms| terms.version.clone())
                .unwrap_or_default(),
            terms_summary: register
                .terms
                .as_ref()
                .map(|terms| terms.summary_for(locale == crate::i18n::AppLocale::Ja).to_string())
                .unwrap_or_default(),
            agreed: register.agreed,
            busy: self.ir_login.busy || register.terms_busy,
        }
    }

    pub fn set_ir_register_name(&mut self, value: &str) {
        self.ir_login.register.name = value.to_string();
    }

    pub fn set_ir_register_password(&mut self, value: &str) {
        self.ir_login.register.password = value.to_string();
    }

    pub fn set_ir_register_confirm(&mut self, value: &str) {
        self.ir_login.register.confirm = value.to_string();
    }

    /// 規約に同意する／しないを切り替える。規約を読み込む前は同意できず false。
    pub fn toggle_ir_register_agree(&mut self) -> bool {
        let register = &mut self.ir_login.register;
        if register.terms.is_none() {
            return false;
        }
        register.agreed = !register.agreed;
        true
    }

    /// 規約の全文の URL（読み込み済みのとき）。
    pub fn ir_register_terms_url(&self) -> Option<String> {
        self.ir_login.register.terms.as_ref().map(|terms| terms.url.clone())
    }

    /// 規約の取得中か。
    pub fn ir_register_terms_busy(&self) -> bool {
        self.ir_login.register.terms_busy
    }

    /// 直近の規約取得・入力確認・登録の失敗の文。
    pub fn ir_register_message(&self) -> Option<String> {
        self.ir_login.register.message.as_ref().map(|(_, text)| text.clone())
    }

    /// BMS-IR の枠（ログイン用の枠と同じもの）を探す。
    fn bms_ir_row(profile: &ProfileConfig) -> Option<(usize, String, String)> {
        profile.ir.providers.iter().enumerate().find_map(|(index, provider)| {
            crate::ir::bms_ir::is_bms_ir_config(provider)
                .then(|| (index, provider.provider.clone(), provider.base_url.clone()))
        })
    }

    /// 設定フォルダから規約を取りにいく。始められないとき（実行中・枠がない）は false。
    pub fn start_settings_ir_fetch_terms(&mut self, profile: &ProfileConfig) -> bool {
        let Some((_, _, base_url)) = Self::bms_ir_row(profile) else {
            return false;
        };
        if self.ir_login.busy || self.ir_login.register.terms_busy {
            return false;
        }
        let text = Localizer::new(profile.ui.locale());
        self.ir_login.start_fetch_terms(base_url, text);
        true
    }

    /// 設定フォルダから新しく登録して、そのままログインする。
    /// 始められないときは、表示する文を返す。
    pub fn start_settings_ir_register(
        &mut self,
        profile: &ProfileConfig,
        profile_root: &Path,
    ) -> Result<(), String> {
        let text = Localizer::new(profile.ui.locale());
        let Some((index, provider, base_url)) = Self::bms_ir_row(profile) else {
            return Err(tr!(text, "toast-settings-ir-login-unavailable"));
        };
        if self.ir_login.busy {
            return Err(tr!(text, "toast-settings-ir-login-unavailable"));
        }
        self.ir_login.provider_form_mut(index);
        if self.ir_login.start_register(index, profile_root.to_path_buf(), provider, base_url, text)
        {
            Ok(())
        } else {
            Err(self
                .ir_login
                .register
                .message
                .as_ref()
                .map(|(_, text)| text.clone())
                .unwrap_or_else(|| tr!(text, "toast-settings-ir-login-unavailable")))
        }
    }

    /// 選曲スキンの beatoraja event 14 からスキン設定を直接開く。
    pub fn open_skin_settings(&mut self) {
        self.open_bmz_menu();
        SettingsNavigation::select(&self.ctx, SettingsPage::Skin);
        tracing::info!("egui skin settings opened from select");
    }

    pub fn open_random_trainer(&mut self) {
        self.open_bmz_menu();
        SettingsNavigation::select(&self.ctx, SettingsPage::RandomTrainer);
    }

    /// profile側からFPS表示設定が変更されたとき、eguiのcheckbox状態も揃える。
    pub fn set_show_fps(&mut self, show_fps: bool) {
        self.show_fps = show_fps;
    }

    pub fn set_score_import_status(&mut self, status: String, error: bool) {
        if error {
            self.score_import_error = status;
            self.score_import_status.clear();
        } else {
            self.score_import_status = status;
            self.score_import_error.clear();
        }
    }

    pub fn set_replay_import_status(&mut self, status: String, error: bool) {
        if error {
            self.replay_import_error = status;
            self.replay_import_status.clear();
        } else {
            self.replay_import_status = status;
            self.replay_import_error.clear();
        }
    }

    pub fn set_replay_import_progress(&mut self, progress: Option<ReplayImportProgress>) {
        self.replay_import_progress = progress;
    }

    pub fn begin_song_import(&mut self, mode: SongImportMode) {
        self.song_import.begin(mode);
    }

    pub fn set_song_import_progress(&mut self, done: u64, total: u64) {
        self.song_import.set_progress(done, total);
    }

    pub fn finish_song_import_preview(
        &mut self,
        report: crate::storage::beatoraja_song_import::ImportReport,
    ) {
        self.song_import.finish_preview(report);
    }

    pub fn finish_song_import(
        &mut self,
        report: crate::storage::beatoraja_song_import::WriteReport,
    ) {
        self.song_import.finish_import(report);
    }

    pub fn finish_song_import_cancelled(&mut self) {
        self.song_import.finish_cancelled();
    }

    pub fn fail_song_import(&mut self, message: String) {
        self.song_import.fail(message);
    }

    /// 要求を断る（スキャン中など）。確認の結果は残す。
    pub fn reject_song_import(&mut self, message: String) {
        self.song_import.reject(message);
    }

    pub(crate) fn sync_midi(&mut self, capture: &mut crate::input::midi::MidiCapture) {
        if std::mem::take(&mut self.key_config.reconnect_midi) {
            capture.reconnect();
        }
        self.key_config.midi = capture.status();
    }

    pub(crate) fn editing_text(&self) -> bool {
        self.text_focus && !self.key_config_listening()
    }

    #[cfg(windows)]
    pub(crate) fn keyboard_target(&self) -> Option<EguiKeyConfigSlot> {
        self.key_config.listening
    }

    #[cfg(windows)]
    pub(crate) fn defer_editor_event(
        &mut self,
        window: &Window,
        event: &WindowEvent,
        queue: &crate::input::keyboard::KeyboardUi,
    ) {
        // Translate with the current modifiers and clipboard, but keep the
        // resulting events out of egui until raw ownership is known.
        let first = self.state.egui_input().events.len();
        let _ = self.state.on_window_event(window, event);
        let events = &mut self.state.egui_input_mut().events;
        if events.len() > first {
            if self.deferred_editor.len() + events.len() - first > 4096 {
                self.deferred_editor.clear();
                events.truncate(first);
                return;
            }
            self.deferred_editor.extend(events.drain(first..));
            queue.defer_editor();
        }
    }

    #[cfg(windows)]
    pub(crate) fn has_deferred_editor_events(&self) -> bool {
        !self.deferred_editor.is_empty()
    }

    #[cfg(windows)]
    pub(crate) fn finish_editor_events(&mut self, ready: bool, blocked: bool) {
        if self.deferred_editor.is_empty() {
            return;
        }
        if blocked || !self.editing_text() {
            self.deferred_editor
                .retain(|event| matches!(event, egui::Event::Key { pressed: false, .. }));
        } else if !ready {
            return;
        }
        self.state.egui_input_mut().events.append(&mut self.deferred_editor);
    }

    #[cfg(windows)]
    pub(crate) fn reset_raw_keys(&mut self) {
        self.finish_editor_events(false, true);
        let input = self.state.egui_input_mut();
        for key in self.raw_keys.drain() {
            input.events.push(egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed: false,
                repeat: false,
                modifiers: input.modifiers,
            });
        }
    }

    #[cfg(windows)]
    pub(crate) fn raw_keyboard(
        &mut self,
        event: &crate::input::keyboard::Stroke,
        owns: bool,
        practice: bool,
        course: bool,
    ) -> bool {
        let pressed = event.state == ElementState::Pressed;
        if (!pressed || (!self.editing_text() && !owns))
            && let Some(bmz_gameplay::input::backend::PhysicalControl::KeyboardKey(name)) =
                crate::input::winit::physical_key_to_control(event.physical_key)
            && let Some(key) = egui::Key::from_name(name.strip_prefix("Numpad").unwrap_or(&name))
            && (if !pressed {
                self.raw_keys.remove(&key)
            } else if event.repeat {
                self.raw_keys.contains(&key)
            } else {
                self.raw_keys.insert(key)
            })
        {
            let input = self.state.egui_input_mut();
            input.events.push(egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: event.repeat,
                modifiers: input.modifiers,
            });
        }
        egui_consumed_game_input(
            self.visible,
            practice,
            course,
            self.update_dialog_active || self.delete_score_dialog_active,
            self.profile_manager.busy,
            self.ctx.egui_wants_keyboard_input()
                || event.physical_key == PhysicalKey::Code(KeyCode::Tab),
        )
    }

    #[cfg(all(test, windows))]
    pub(crate) fn stage_editor_text_for_test(
        &mut self,
        queue: &crate::input::keyboard::KeyboardUi,
    ) {
        self.text_focus = true;
        self.deferred_editor.push(egui::Event::Text("1".into()));
        queue.defer_editor();
    }

    #[cfg(all(test, windows))]
    pub(crate) fn has_editor_text_for_test(&self) -> bool {
        self.state.egui_input().events.iter().any(|e| matches!(e, egui::Event::Text(_)))
    }

    #[cfg(all(test, windows))]
    pub(crate) fn listen_for_test(&mut self, key_mode: KeyMode, button: KeyButton, index: usize) {
        self.key_config.listening = Some(EguiKeyConfigSlot { key_mode, button, index });
    }

    pub fn key_config_listening(&self) -> bool {
        self.key_config.listening.is_some()
    }

    pub fn cancel_key_config_listening(&mut self) {
        self.key_config.listening = None;
    }

    /// フォーカスを失ったときなど、押下状態を受け取れなくなった場合に捨てる。
    pub(crate) fn release_key_config_inputs(&mut self) {
        self.key_config.monitor.release_all();
    }

    pub(crate) fn observe_key_config_input(
        &mut self,
        device: DeviceId,
        control: PhysicalControl,
        pressed: bool,
        player: Option<u32>,
    ) {
        self.key_config.monitor.observe(device, control, pressed, player);
    }

    pub fn capture_key_config_keyboard(&mut self, control: &str) -> EguiKeyConfigInput {
        self.key_config.capture_keyboard(control)
    }

    /// コントローラー / MIDI の押下と軸の回転。回り続けている軸は、止まるまで1回の操作にする。
    pub(crate) fn capture_key_config_button(
        &mut self,
        device: DeviceId,
        control: &str,
        midi: bool,
    ) -> EguiKeyConfigInput {
        let fresh =
            midi || self.key_config.monitor.is_new_movement(device, control, Instant::now());
        self.key_config.capture_button(control, midi, fresh)
    }

    pub fn set_key_config_status(&mut self, message: String, error: bool) {
        self.key_config.status = Some(EguiKeyConfigStatus { message, error });
    }

    pub(crate) fn menu_or_modal_open(&self) -> bool {
        self.visible || self.blocks_game_input(false)
    }

    pub(crate) fn uses_system_cursor(&self) -> bool {
        self.menu_or_modal_open() || self.ctx.egui_wants_pointer_input()
    }

    pub fn course_editor_visible(&self) -> bool {
        self.visible && SettingsNavigation::load(&self.ctx).page == SettingsPage::CourseEditor
    }

    pub fn course_editor_search_query(&self) -> &str {
        &self.course_editor.search_query
    }

    pub(crate) fn course_editor_entries(&self) -> &[bmz_core::course::CourseEntry] {
        self.course_editor.draft.as_ref().map_or(&[], |draft| draft.entries.as_slice())
    }

    pub fn finish_course_editor_action(&mut self, result: CourseEditorResult) {
        self.course_editor.finish(result);
    }

    pub(crate) fn refresh_course_editor_selection(&mut self, data: &CourseEditorData) {
        self.course_editor.refresh_selected(data);
    }

    /// winit イベントを egui へ供給する。
    ///
    /// 戻り値が true のとき、その入力は egui が消費したのでゲーム側へ伝播させない。
    /// メニュー非表示中は egui に状態は渡すが消費とは扱わず、ゲーム操作を妨げない。
    pub fn on_window_event(
        &mut self,
        window: &Window,
        event: &WindowEvent,
        practice_overlay: bool,
        select_course_builder: bool,
        search_active: bool,
    ) -> (bool, Option<String>) {
        let first_new_event = self.state.egui_input().events.len();
        let response = self.state.on_window_event(window, event);
        // 案内の上のクリック・ホイールは、下の曲一覧へ渡さない。
        let on_ir_hint =
            matches!(event, WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. })
                && self.ir_hint.contains(self.ctx.pointer_latest_pos());
        let consumed = on_ir_hint
            || egui_consumed_game_input(
                self.visible,
                practice_overlay,
                select_course_builder,
                self.update_dialog_active || self.delete_score_dialog_active,
                self.profile_manager.busy,
                response.consumed,
            );
        let paste = if search_active
            && !consumed
            && !self.blocks_game_input(practice_overlay)
            && let WindowEvent::KeyboardInput { event, is_synthetic: false, .. } = event
            && event.state == ElementState::Pressed
        {
            let input = self.state.egui_input_mut();
            if input.modifiers.alt {
                // AltGr can appear as Ctrl+Alt and still be ordinary text input.
                None
            } else {
                take_paste_event(&mut input.events, first_new_event).or_else(|| {
                    // egui-winit emits no event when the clipboard has no text.
                    // Consume Ctrl/Cmd+V even if winit supplies a literal "v".
                    (input.events.len() == first_new_event
                        && input.modifiers.command
                        && (event.physical_key == PhysicalKey::Code(KeyCode::KeyV)
                            || matches!(&event.logical_key, Key::Character(key)
                                if key.eq_ignore_ascii_case("v"))))
                    .then(String::new)
                })
            }
        } else {
            None
        };
        (consumed, paste)
    }

    /// egui のモーダル状態が、画面側の入力を専有するか。
    ///
    /// F1 メニューは表示中でも入力を一律には専有せず、各 window event の consumed 状態で伝播を決める。
    pub fn blocks_game_input(&self, practice_overlay: bool) -> bool {
        blocks_game_input_for_modal_state(
            practice_overlay,
            self.update_dialog_active || self.delete_score_dialog_active,
            self.profile_manager.busy,
        )
    }

    /// 設定 metadata や profile 差分検出を含む完全な egui frame が必要かを返す。
    ///
    /// F1 menu 等が閉じている場合は、winit/egui の入力状態と texture delta だけを
    /// 進める idle frame へ切り替えられる。
    pub fn needs_full_frame(
        &self,
        scene: &str,
        practice_overlay: bool,
        select_course_builder: bool,
        has_update_dialog: bool,
        plugin_mode_badge: bool,
        ir_hint: bool,
    ) -> bool {
        ir_hint
            || self.profile_manager.busy
            || self.profile_operations_busy()
            || SettingsFeedback::has_pending(&self.ctx)
            || egui_frame_needs_full_state(
                self.visible,
                practice_overlay,
                select_course_builder,
                has_update_dialog,
                plugin_mode_badge,
                scene,
            )
    }

    pub(crate) fn cancel_select_navigation_input(&mut self) {
        self.state.egui_input_mut().events.retain(|event| {
            matches!(
                event,
                egui::Event::PointerMoved(_)
                    | egui::Event::PointerGone
                    | egui::Event::WindowFocused(_)
            )
        });
        self.ctx.stop_dragging();
        self.ctx.input_mut(|input| {
            input.pointer = Default::default();
            input.keys_down.clear();
        });
    }

    /// UI が非表示のフレームを最小構成で進める。
    ///
    /// `take_egui_input` と `textures_delta` の消費は継続し、F1 で再表示したときに
    /// 入力状態や managed texture が不整合にならないようにする。
    pub fn run_idle_frame(
        &mut self,
        window: &Window,
        font_coverage: bmz_render::FontCoverage,
    ) -> EguiFrame {
        if font_coverage != self.font_coverage {
            install_cjk_fonts(&self.ctx, font_coverage, &self.font_search_paths);
            self.font_coverage = font_coverage;
        }
        self.update_dialog_active = false;
        self.delete_score_dialog_active = false;
        self.ir_hint.hide();
        self.reset_menu_session_caches();
        let raw_input = self.state.take_egui_input(window);
        let full_output = self.ctx.run_ui(raw_input, |_| {});
        self.text_focus = full_output.platform_output.ime.is_some();
        self.state.handle_platform_output(window, full_output.platform_output);
        let primitives = self.ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
        let mut textures_delta = full_output.textures_delta;
        self.resend_lost_textures(&mut textures_delta);
        EguiFrame { primitives, textures_delta, pixels_per_point: full_output.pixels_per_point }
    }

    /// 終了時の「今日のリザルト」だけを描く1フレーム。ほかの重ね表示は含めない。
    pub(crate) fn run_daily_result_frame(
        &mut self,
        window: &Window,
        font_coverage: bmz_render::FontCoverage,
        panel: &crate::daily_result_ui::DailyResultPanel,
    ) -> (EguiFrame, crate::daily_result_ui::DailyResultUiOutput) {
        if font_coverage != self.font_coverage {
            install_cjk_fonts(&self.ctx, font_coverage, &self.font_search_paths);
            self.font_coverage = font_coverage;
        }
        let raw_input = self.state.take_egui_input(window);
        let mut output = Default::default();
        let ctx = self.ctx.clone();
        let full_output = ctx.run_ui(raw_input, |ui| {
            output = crate::daily_result_ui::build_daily_result(ui.ctx(), panel);
        });
        self.text_focus = false;
        self.state.handle_platform_output(window, full_output.platform_output);
        let primitives = self.ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
        let mut textures_delta = full_output.textures_delta;
        self.resend_lost_textures(&mut textures_delta);
        (
            EguiFrame {
                primitives,
                textures_delta,
                pixels_per_point: full_output.pixels_per_point,
            },
            output,
        )
    }

    /// 1 フレーム分の UI を構築し、描画データと要求されたアクションを返す。
    pub fn run(&mut self, window: &Window, context: EguiRunContext<'_, '_>) -> EguiOutput {
        let EguiRunContext {
            downloads,
            download_preview,
            download_scope,
            info,
            log_buffer,
            app_config,
            profile_config,
            random_trainer,
            skin_meta,
            skin_catalog,
            course_result,
            play_result,
            result_started_at,
            course_stage_result,
            course_preview,
            chart_tool_target,
            chart_tool_profile,
            video_export,
            course_editor,
            nonstop_editor,
            mut select_course_builder,
            mut practice,
            quick_menu,
            front_menu,
            front_exit_hold,
            ir_hint_allowed,
            soft_keyboard,
            mut result_ir,
            profile_root,
            app_paths,
            difficulty_tables,
            song_scan_status,
            non_recursive_empty_roots,
            table_fetch_status,
            update_dialog,
            mut delete_score_dialog,
            obs_connection_status,
            bmsir_arena,
            connected_gamepads,
            active_keyboard_backend,
            active_gamepad_backend,
            audio_stream_info,
            audio_open_error,
        } = context;
        let font_coverage = profile_config.ui.locale().font_coverage();
        if font_coverage != self.font_coverage {
            install_cjk_fonts(&self.ctx, font_coverage, &self.font_search_paths);
            self.font_coverage = font_coverage;
        }
        let text = Localizer::new(profile_config.ui.locale());
        self.ctx.set_zoom_factor(profile_config.ui.zoom_factor());
        let raw_input = self.state.take_egui_input(window);
        let ctx = self.ctx.clone();
        SettingsFeedback::profile_changed(&ctx, &profile_config.id);
        let mut download_commands = Vec::new();
        let show_fps = &mut self.show_fps;
        let license_notice_text = &mut self.license_notice_text;
        let mut obs_enabled_changed = false;
        let mut table_sources_changed = false;
        let mut save_app_config = false;
        let mut save_profile_config = false;
        let ir_site_settings_saved = self.ir_login.site.poll();
        let mut key_config_action = None;
        let mut profile_action = None;
        let profile_change_busy = self.profile_manager.busy;
        let mut reset_skin_config = false;
        let mut skin_reload_request = SkinReloadRequest::default();
        let mut trigger_song_rescan = false;
        let mut trigger_full_song_rescan = false;
        let mut song_scan_requests = Vec::new();
        if let Some(path) = self.merge_folders.poll() {
            song_scan_requests.push(SongScanRequest {
                roots: vec![PathEntry {
                    disable_ir: false,
                    path: crate::paths::normalize_library_path(&path.to_string_lossy()),
                    enabled: true,
                    recursive: true,
                }],
                force: false,
                label: text.text("merge-title"),
            });
        }
        let mut table_fetch_urls = Vec::new();
        let mut score_import_request = None;
        let mut replay_import_request = None;
        let mut cancel_replay_import = false;
        let mut song_import_request = None;
        let mut cancel_song_import = false;
        let mut cancel_song_scan = false;
        let mut apply_audio_output = false;
        let mut check_for_update = false;
        let mut update_dialog_action = None;
        let mut request_open_delete_score_dialog = false;
        let mut delete_score_dialog_action = None;
        let mut practice_start = false;
        let mut soft_keyboard_actions = Vec::new();
        let mut front_menu_output = crate::front_menu_ui::FrontMenuUiOutput::default();
        let mut practice_leave = false;
        let mut course_editor_action = None;
        let mut select_course_builder_action = None;
        let settings_editable = !course_stage_result && !scene_restricts_settings(info.scene);
        let fullscreen_menu = self.fullscreen_menu;
        let show_ir_hint = ir_hint_allowed && !self.visible && self.ir_hint.wanted(profile_config);
        if !show_ir_hint {
            self.ir_hint.hide();
        }
        let ir_hint = &mut self.ir_hint;
        let mut open_ir_settings = false;
        let visible_flag = &mut self.visible;
        let ir_login = &mut self.ir_login;
        let directory_open_status = &mut self.directory_open_status;
        let update_dialog_allowed =
            update_dialog.is_some() && (info.scene == "Select" || *visible_flag);
        self.update_dialog_active = update_dialog_allowed;
        let delete_score_dialog_allowed = delete_score_dialog.is_some() && info.scene == "Select";
        self.delete_score_dialog_active = delete_score_dialog_allowed;
        let full_output = ctx.run_ui(raw_input, |ui| {
            if crate::cli::latency_validation_enabled() {
                egui::Area::new(egui::Id::new("latency_test_banner"))
                    .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 8.0))
                    .interactable(false)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.label(tr!(text, "latency-test-no-save"));
                        });
                    });
            }
            // Next to the scan progress shown at the top left of Select.
            if info.scene == "Select" && song_scan_status.is_some_and(|status| !status.is_empty()) {
                egui::Area::new(egui::Id::new("song_scan_cancel"))
                    .anchor(egui::Align2::LEFT_TOP, egui::vec2(12.0, 36.0))
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                if ui.button(tr!(text, "settings-song-scan-cancel")).clicked() {
                                    cancel_song_scan = true;
                                }
                            });
                        });
                    });
            }
            if profile_change_busy {
                egui::Window::new(tr!(text, "profile-manager-title"))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .show(ui.ctx(), |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(tr!(text, "profile-manager-switching"));
                        });
                    });
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
                return;
            }
            if update_dialog_allowed && let Some(dialog) = update_dialog {
                update_dialog_action =
                    build_update_dialog(ui.ctx(), dialog, &app_paths.data_dir, text);
            }
            if delete_score_dialog_allowed && let Some(dialog) = delete_score_dialog.as_deref_mut()
            {
                delete_score_dialog_action = build_delete_score_dialog(ui.ctx(), dialog, text);
            }
            if let Some(practice_ctx) = practice.as_mut() {
                let panel = build_practice_panel(ui.ctx(), practice_ctx, text);
                practice_start |= panel.start_play;
                practice_leave |= panel.leave;
            }
            if let Some(panel) = front_menu {
                front_menu_output = crate::front_menu_ui::build_front_menu_panel(ui.ctx(), panel);
            }
            if let Some(panel) = front_exit_hold {
                crate::front_menu_ui::build_front_exit_hold(ui.ctx(), panel);
            }
            if let Some(panel) = quick_menu {
                build_quick_menu_panel(ui.ctx(), panel);
            }
            if let Some(panel) = soft_keyboard {
                soft_keyboard_actions = super::soft_keyboard::draw_soft_keyboard(
                    ui.ctx(),
                    &panel.keyboard,
                    panel.e1_held,
                    text,
                )
                .actions;
            }
            if let Some(builder) = select_course_builder.as_mut() {
                select_course_builder_action =
                    build_select_course_builder_panel(ui.ctx(), builder, text);
            }
            if info.scene == "Select"
                && let Some(plugin) = profile_config.play.active_judge_plugin.as_deref()
            {
                let mut args = FluentArgs::new();
                args.set("name", plugin);
                crate::front_menu_ui::build_plugin_mode_badge(
                    ui.ctx(),
                    &text.format("plugin-mode-badge", &args),
                );
            }
            if show_ir_hint {
                open_ir_settings = ir_hint.show(ui.ctx(), text);
            }
            if info.scene == "Select" || info.scene == "Result" {
                build_arena_select_panel(ui.ctx(), bmsir_arena, text, info.scene == "Result");
            }
            if !*visible_flag && info.scene != "Play" {
                video_export.progress_overlay(ui.ctx(), text);
            }
            if *visible_flag {
                let ctx = ui.ctx();
                if let Some(preview) = course_preview {
                    build_course_preview_panel(ctx, preview, text);
                }
                let profile_name = profile_config.display_name.clone();
                let last_menu_page = &mut self.last_menu_page;
                let build_contents = |ui: &mut egui::Ui, page| {
                    if *last_menu_page != Some(page) {
                        *last_menu_page = Some(page);
                        self.storage_description = None;
                        self.profile_manager.summaries.invalidate();
                    }
                    match page {
                        SettingsPage::VideoExport => {
                            let changed = video_export.show(
                                ui,
                                chart_tool_target,
                                app_paths,
                                profile_config,
                                chart_tool_profile,
                                &mut self.profile_manager.summaries,
                                text,
                            );
                            SettingsFeedback::changed(ui.ctx(), false, changed);
                        }
                        SettingsPage::SongMerge => self.merge_folders.show(
                            ui,
                            app_paths,
                            app_config,
                            info.scene == "Select" && song_scan_status.is_none(),
                            text,
                        ),
                        SettingsPage::Downloads => {
                            ui.add_enabled_ui(settings_editable, |ui| {
                                save_app_config |= ui
                                    .checkbox(
                                        &mut app_config.downloads.merge_existing,
                                        text.text("merge-download-setting"),
                                    )
                                    .changed();
                                save_app_config |= downloads::build_archive_setting(
                                    ui,
                                    &mut app_config.downloads.http_keep_archive,
                                    text,
                                );
                            });
                            ui.separator();
                            download_commands.extend(downloads::build_download_page(
                                ui,
                                downloads,
                                &mut self.download_list,
                                download_preview,
                                download_scope.as_ref(),
                                info.scene == "Select",
                                difficulty_tables,
                                text,
                            ));
                        }
                        SettingsPage::CourseEditor => {
                            course_editor_action = build_course_editor_page(
                                ui,
                                &mut self.course_editor,
                                course_editor,
                                profile_root,
                                info.scene == "Select",
                                text,
                            );
                        }
                        SettingsPage::NonstopEditor => {
                            build_nonstop_editor_page(
                                ui,
                                nonstop_editor,
                                info.scene != "Play",
                                text,
                            );
                        }
                        SettingsPage::RandomTrainer => {
                            build_random_trainer_page(ui, random_trainer, text);
                        }
                        SettingsPage::Debug => build_debug_page(
                            ui,
                            info,
                            log_buffer,
                            &mut self.debug_log_filter,
                            &mut self.debug_log_autoscroll,
                            text,
                        ),
                        _ => {
                            self.settings_diff.sync_before(app_config, profile_config);
                            let profile_settings_actions = build_profile_settings_panel(
                                ui,
                                ProfileSettingsPanelContext {
                                    app_paths,
                                    profile: profile_config,
                                    app_config,
                                    show_fps,
                                    ir_login,
                                    ir_manual: &mut self.ir_manual,
                                    profile_manager: &mut self.profile_manager,
                                    key_config: &mut self.key_config,
                                    profile_root,
                                    unrestricted: settings_editable,
                                    text,
                                },
                            );
                            save_profile_config |= profile_settings_actions.save;
                            save_app_config |= profile_settings_actions.save_app_config;
                            key_config_action = profile_settings_actions.key_config_action;
                            profile_action = profile_settings_actions.profile_action;
                            let settings_actions = build_settings_panel(
                                ui,
                                window,
                                app_config,
                                settings_editable,
                                difficulty_tables,
                                text,
                                SettingsPanelState {
                                    new_root_path: &mut self.settings_new_root_path,
                                    add_root_error: &mut self.settings_add_root_error,
                                    new_table_url: &mut self.settings_new_table_url,
                                    add_table_error: &mut self.settings_add_table_error,
                                    score_import_path: &mut self.score_import_path,
                                    score_import_kind: &mut self.score_import_kind,
                                    score_import_device_type: &mut self.score_import_device_type,
                                    score_import_status: &self.score_import_status,
                                    score_import_error: &self.score_import_error,
                                    replay_import_path: &mut self.replay_import_path,
                                    replay_import_device_type: &mut self.replay_import_device_type,
                                    replay_import_overwrite: &mut self.replay_import_overwrite,
                                    replay_import_status: &self.replay_import_status,
                                    replay_import_error: &self.replay_import_error,
                                    replay_import_progress: self.replay_import_progress,
                                    song_import: &mut self.song_import,
                                    song_scan_status,
                                    non_recursive_empty_roots,
                                    table_fetch_status,
                                    audio_device_picker: &mut self.audio_device_picker,
                                    obs_scene_picker: &mut self.obs_scene_picker,
                                    obs_connection_status,
                                    connected_gamepads,
                                    active_keyboard_backend,
                                    active_gamepad_backend,
                                    key_config: &mut self.key_config,
                                    audio_stream_info,
                                    audio_open_error,
                                    data_dir: &app_paths.data_dir,
                                },
                            );
                            obs_enabled_changed |= settings_actions.obs_enabled_changed;
                            save_app_config |= settings_actions.save;
                            save_profile_config |= settings_actions.save_profile;
                            check_for_update |= settings_actions.check_update;
                            trigger_song_rescan |= settings_actions.rescan;
                            trigger_full_song_rescan |= settings_actions.full_rescan;
                            song_scan_requests.extend(settings_actions.song_scan_requests);
                            table_fetch_urls.extend(settings_actions.table_fetch_urls);
                            apply_audio_output |= settings_actions.apply_audio;
                            score_import_request = settings_actions.score_import_request;
                            replay_import_request = settings_actions.replay_import_request;
                            cancel_replay_import = settings_actions.cancel_replay_import;
                            song_import_request = settings_actions.song_import_request;
                            cancel_song_import = settings_actions.cancel_song_import;
                            cancel_song_scan |= settings_actions.cancel_song_scan;
                            // 映像タブは、描画の後に BGA・手元カメラ、その後に言語と UI の順。
                            build_profile_bga_section(ui, profile_config, settings_editable, text);
                            build_hand_camera_section(
                                ui,
                                app_config,
                                text,
                                &mut self.hand_camera_picker,
                            );
                            // アプリ設定のセクションの後に並べるプロファイル設定
                            // （入力デバイスの後の入力、データ移行の後の IR、映像の後の言語と UI）。
                            let late_actions = build_profile_settings_panel_late(
                                ui,
                                ProfileSettingsPanelContext {
                                    app_paths,
                                    profile: profile_config,
                                    app_config,
                                    show_fps,
                                    ir_login,
                                    ir_manual: &mut self.ir_manual,
                                    profile_manager: &mut self.profile_manager,
                                    key_config: &mut self.key_config,
                                    profile_root,
                                    unrestricted: settings_editable,
                                    text,
                                },
                            );
                            save_profile_config |= late_actions.save;
                            save_app_config |= late_actions.save_app_config;
                            // Decide / Play 中は IR 設定と同様に、一括操作・再送信を開かない。
                            if settings_editable {
                                build_arena_section(
                                    ui,
                                    bmsir_arena,
                                    profile_config,
                                    profile_root,
                                    text,
                                );
                                if ir_login.tab == IrTab::Send {
                                    build_ir_queue_section(
                                        ui,
                                        &profile_config.ir,
                                        &mut self.ir_manual,
                                        text,
                                    );
                                }
                            }
                            SettingsSection::new(
                                SettingsPage::Ir,
                                tr!(text, "delete-score-section-title"),
                            )
                            .scope(tr!(text, "settings-scope-profile"))
                            .id_salt("select_delete_local_score")
                            .show(ui, |ui| {
                                ui.small(tr!(text, "delete-score-section-help"));
                                ui.add_space(4.0);
                                let selected_chart = (info.scene == "Select")
                                    .then_some(chart_tool_target)
                                    .flatten()
                                    .filter(|row| row.score_sha256().is_some());
                                if let Some(row) = selected_chart {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.strong(tr!(text, "delete-score-target-chart"));
                                        ui.label(row.display_title());
                                    });
                                    ui.add_space(4.0);
                                    let button_label = text.text("delete-score-open-button");
                                    if ui.add(widgets::danger_button(ui, &button_label)).clicked() {
                                        request_open_delete_score_dialog = true;
                                    }
                                } else {
                                    ui.small(tr!(text, "delete-score-chart-required"));
                                    let button_label = text.text("delete-score-open-button");
                                    ui.add_enabled(
                                        false,
                                        widgets::danger_button(ui, &button_label),
                                    );
                                }
                            });
                            SettingsSection::new(SettingsPage::General, tr!(text, "menu-storage"))
                                .info(tr!(text, "menu-storage"), "settings-info-directories")
                                .scope(tr!(text, "settings-scope-app"))
                                .id_salt("settings_general_directories")
                                .show(ui, |ui| {
                                    build_storage_section(
                                        ui,
                                        app_paths,
                                        profile_root,
                                        directory_open_status,
                                        &mut self.storage_description,
                                        &mut self.cache_cleanup,
                                        text,
                                    );
                                });
                            build_third_party_notice_page(ui, app_paths, license_notice_text);
                            let skin_actions = build_skin_panel(
                                ui,
                                &mut profile_config.skin,
                                skin_meta,
                                skin_catalog,
                                app_paths,
                                &mut self.skin_ui_path_cache,
                                text,
                            );
                            save_profile_config |= skin_actions.save;
                            reset_skin_config |= skin_actions.reset;
                            skin_reload_request.union(skin_actions.reload);
                            let diff = self.settings_diff.finish(app_config, profile_config);
                            SettingsFeedback::changed(ctx, diff.app, diff.profile);
                            obs_enabled_changed |= diff.obs;
                            table_sources_changed |= diff.table_sources;
                        }
                    }
                };
                let menu_expanded = build_menu_window_as(
                    ctx,
                    visible_flag,
                    fullscreen_menu,
                    &profile_name,
                    text,
                    course_stage_result,
                    build_contents,
                );
                if !*visible_flag {
                    self.fullscreen_menu = false;
                    self.last_menu_page = None;
                    self.profile_manager.summaries.invalidate();
                    self.settings_diff.clear();
                }
                let result_details = course_result.map(ResultPanelDetails::Course).or_else(|| {
                    play_result.map(|play| match &play.nonstop {
                        Some(mix) => ResultPanelDetails::Mix(mix, play.displayed_lanes()),
                        None => ResultPanelDetails::Play(play.displayed_lanes()),
                    })
                });
                if let Some(details) = result_details.filter(|_| *visible_flag) {
                    self.result_panel.show(
                        ctx,
                        details,
                        result_ir
                            .as_deref_mut()
                            .filter(|_| play_result.is_none_or(|play| play.comparison().is_none())),
                        play_result
                            .and_then(|play| play.displayed_summary().judge_plugin.as_deref()),
                        play_result.and_then(|play| play.ir_backing.as_ref()),
                        result_started_at,
                        text,
                    );
                }
                if settings_editable {
                    build_ir_confirm_modal(ctx, &profile_config.ir, &mut self.ir_manual, text);
                }
                let navigation = SettingsNavigation::load(ctx);
                if !menu_expanded
                    || navigation.page != SettingsPage::Ir
                    || !settings_editable
                    || ir_login.tab != IrTab::Send
                {
                    self.ir_manual.queue_hidden();
                }
                if !menu_expanded || !navigation.accepts_key_capture() {
                    self.key_config.listening = None;
                }
            }
        });
        if open_ir_settings {
            self.open_ir_settings();
        }
        SettingsFeedback::changed(&self.ctx, save_app_config, save_profile_config);
        let pending = SettingsFeedback::autosave(&self.ctx, !self.visible);
        save_app_config = pending.0;
        save_profile_config = pending.1;
        self.text_focus = full_output.platform_output.ime.is_some();
        self.state.handle_platform_output(window, full_output.platform_output);
        let primitives = self.ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
        let mut textures_delta = full_output.textures_delta;
        self.resend_lost_textures(&mut textures_delta);
        EguiOutput {
            download_commands,
            profile_action,
            frame: EguiFrame {
                primitives,
                textures_delta,
                pixels_per_point: full_output.pixels_per_point,
            },
            obs_enabled_changed,
            save_app_config,
            save_profile_config,
            key_config_action,
            reset_skin_config,
            skin_reload_request,
            trigger_song_rescan,
            trigger_full_song_rescan,
            song_scan_requests,
            merged_songs_changed: std::mem::take(&mut self.merge_folders.batch_changed),
            table_sources_changed,
            table_fetch_urls,
            ir_site_settings_saved,
            score_import_request,
            replay_import_request,
            cancel_replay_import,
            song_import_request,
            cancel_song_import,
            cancel_song_scan,
            apply_audio_output,
            check_for_update,
            update_dialog_action,
            request_open_delete_score_dialog,
            delete_score_dialog_action,
            practice_start,
            practice_leave,
            course_editor_action,
            select_course_builder_action,
            soft_keyboard_actions,
            front_menu: front_menu_output,
        }
    }
}

fn take_paste_event(events: &mut Vec<egui::Event>, first_new_event: usize) -> Option<String> {
    let offset = events[first_new_event..]
        .iter()
        .position(|event| matches!(event, egui::Event::Paste(_)))?;
    match events.remove(first_new_event + offset) {
        egui::Event::Paste(text) => Some(text),
        _ => unreachable!(),
    }
}

#[cfg(test)]
#[test]
fn search_takes_only_the_paste_for_the_current_key() {
    let earlier = vec![egui::Event::Paste("menu text".into()), egui::Event::Copy];
    let mut events = earlier.clone();
    assert_eq!(take_paste_event(&mut events, earlier.len()), None);
    events.push(egui::Event::Paste("楽曲".into()));
    assert_eq!(take_paste_event(&mut events, earlier.len()).as_deref(), Some("楽曲"));
    assert_eq!(events, earlier);
}

pub(super) fn egui_consumed_game_input(
    menu_visible: bool,
    practice_overlay: bool,
    select_course_builder: bool,
    update_dialog_active: bool,
    profile_manager_busy: bool,
    event_consumed: bool,
) -> bool {
    (menu_visible
        || select_course_builder
        || blocks_game_input_for_modal_state(
            practice_overlay,
            update_dialog_active,
            profile_manager_busy,
        ))
        && event_consumed
}

/// BMZ メニュー表示中の ESC の扱い。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuEscape {
    /// メニューを閉じた。画面側へは渡さない。
    ClosedMenu,
    /// メニュー内のポップアップを閉じるために egui へ残す。画面側へは渡さない。
    KeptForPopup,
    /// メニューは関与しない。
    NotHandled,
}

impl MenuEscape {
    /// 画面側 (フォルダを閉じる等) へ ESC を渡してはいけないか。
    pub fn handled(self) -> bool {
        self != Self::NotHandled
    }
}

pub(super) fn menu_escape_action(
    ctx: &egui::Context,
    menu_visible: bool,
    egui_consumed: bool,
) -> MenuEscape {
    // The winit event arrives between egui passes. Popup memory can already
    // contain an open popup before the current pass has registered it.
    if !menu_visible || egui_consumed {
        MenuEscape::NotHandled
    } else if egui::Popup::is_any_open(ctx)
        || ctx.any_popup_open()
        || ctx.memory(|memory| memory.top_modal_layer().is_some())
    {
        MenuEscape::KeptForPopup
    } else {
        MenuEscape::ClosedMenu
    }
}

pub(super) fn blocks_game_input_for_modal_state(
    practice_overlay: bool,
    update_dialog_active: bool,
    profile_manager_busy: bool,
) -> bool {
    practice_overlay || update_dialog_active || profile_manager_busy
}

impl EguiKeyConfigUiState {
    fn capture_keyboard(&mut self, control: &str) -> EguiKeyConfigInput {
        let Some(slot) = self.listening else {
            return EguiKeyConfigInput::NotHandled;
        };
        match control {
            "Escape" => {
                self.listening = None;
                EguiKeyConfigInput::Consumed
            }
            // 枠は選んだまま、次の入力を待つ。
            "Delete" | "Backspace" => {
                EguiKeyConfigInput::Action(EguiKeyConfigAction::Clear { slot })
            }
            _ => Self::capture(slot, CapturedKey::Keyboard(control.to_string())),
        }
    }

    fn capture_button(&mut self, control: &str, midi: bool, fresh: bool) -> EguiKeyConfigInput {
        let Some(slot) = self.listening else {
            return EguiKeyConfigInput::NotHandled;
        };
        if !fresh {
            return EguiKeyConfigInput::Consumed;
        }
        let control = control.to_string();
        let key = if midi { CapturedKey::Midi(control) } else { CapturedKey::Controller(control) };
        Self::capture(slot, key)
    }

    fn capture(slot: EguiKeyConfigSlot, key: CapturedKey) -> EguiKeyConfigInput {
        match key_button_rejection(slot.button, &key) {
            Some(rejection) => EguiKeyConfigInput::Rejected(rejection),
            None => EguiKeyConfigInput::Action(EguiKeyConfigAction::Assign { slot, key }),
        }
    }
}

pub(super) fn egui_frame_needs_full_state(
    visible: bool,
    practice_overlay: bool,
    select_course_builder: bool,
    has_update_dialog: bool,
    plugin_mode_badge: bool,
    scene: &str,
) -> bool {
    // プラグインモードの表示（`build_plugin_mode_badge`）は完全な frame でしか描かれない。
    // idle frame は UI を何も構築しないので、選曲では完全な frame を使い続ける。
    visible
        || practice_overlay
        || select_course_builder
        || ((has_update_dialog || plugin_mode_badge) && scene == "Select")
}

/// egui のデフォルトフォントは CJK グリフを含まないため、locale の地域別字形を
/// 優先した全 CJK face を各フォントファミリの末尾 fallback として登録する。
pub(super) fn install_cjk_fonts(
    ctx: &egui::Context,
    preferred: bmz_render::FontCoverage,
    font_search_paths: &[PathBuf],
) {
    let started_at = std::time::Instant::now();
    let fallbacks = bmz_render::renderer::load_cjk_font_fallback_data(preferred, font_search_paths);
    let font_count = fallbacks.len();
    ctx.set_fonts(super::fonts::cjk_font_definitions(fallbacks));
    tracing::info!(
        ?preferred,
        font_count,
        font_load_ms = started_at.elapsed().as_millis(),
        "egui font fallbacks loaded"
    );
}

#[cfg(test)]
mod key_config_capture_tests {
    use super::*;
    use crate::config::profile_config::{InputActionConfig, LaneConfig};

    fn listening(button: KeyButton) -> EguiKeyConfigUiState {
        EguiKeyConfigUiState {
            listening: Some(EguiKeyConfigSlot { key_mode: KeyMode::K7, button, index: 2 }),
            ..Default::default()
        }
    }

    fn assigned(input: EguiKeyConfigInput) -> Option<CapturedKey> {
        match input {
            EguiKeyConfigInput::Action(EguiKeyConfigAction::Assign { key, .. }) => Some(key),
            _ => None,
        }
    }

    #[test]
    fn any_device_is_assigned_and_the_slot_stays_selected() {
        let mut state = listening(KeyButton::Key(LaneConfig::Key1));
        assert_eq!(assigned(state.capture_keyboard("Q")), Some(CapturedKey::Keyboard("Q".into())));
        assert_eq!(
            assigned(state.capture_button("Axis1+", false, true)),
            Some(CapturedKey::Controller("Axis1+".into()))
        );
        assert_eq!(
            assigned(state.capture_button("Note40", true, true)),
            Some(CapturedKey::Midi("Note40".into()))
        );
        assert_eq!(state.listening.map(|slot| slot.index), Some(2));
    }

    #[test]
    fn delete_clears_escape_stops_and_screen_keys_are_refused() {
        let mut state = listening(KeyButton::Key(LaneConfig::Key1));
        assert_eq!(state.capture_button("Axis1+", false, false), EguiKeyConfigInput::Consumed);
        for name in ["Delete", "Backspace"] {
            assert!(matches!(
                state.capture_keyboard(name),
                EguiKeyConfigInput::Action(EguiKeyConfigAction::Clear { .. })
            ));
            assert!(state.listening.is_some());
        }
        for name in ["Enter", "ArrowLeft", "F5"] {
            assert_eq!(
                state.capture_keyboard(name),
                EguiKeyConfigInput::Rejected(CaptureRejection::Reserved),
                "{name}"
            );
            assert!(state.listening.is_some());
        }
        assert_eq!(state.capture_keyboard("Escape"), EguiKeyConfigInput::Consumed);
        assert!(state.listening.is_none());
        assert_eq!(state.capture_keyboard("Q"), EguiKeyConfigInput::NotHandled);
        assert_eq!(state.capture_button("Button1", false, true), EguiKeyConfigInput::NotHandled);
    }

    #[test]
    fn play_shortcut_slots_take_the_keyboard_only() {
        let mut state = listening(KeyButton::Action(InputActionConfig::PlayHispeedUp));
        assert_eq!(
            state.capture_button("Button1", false, true),
            EguiKeyConfigInput::Rejected(CaptureRejection::KeyboardOnly)
        );
    }
}

/// Puts the whole font atlas first in `delta`, replacing this frame's partial
/// updates of it: the atlas image already contains them. BMZ allocates no other
/// managed egui textures; any other one stays missing until egui sends it again.
pub(super) fn prepend_full_font_texture(ctx: &egui::Context, delta: &mut egui::TexturesDelta) {
    let id = egui::TextureId::default();
    let image = ctx.fonts(|fonts| fonts.image());
    delta.set.retain(|(texture, _)| *texture != id);
    delta.set.insert(
        0,
        (id, egui::epaint::ImageDelta::full(image, egui::epaint::TextureAtlas::texture_options())),
    );
    let others =
        ctx.tex_manager().read().allocated().filter(|(texture, _)| **texture != id).count();
    if others > 0 {
        tracing::warn!(others, "egui textures other than the font atlas were not restored");
    }
}

#[cfg(test)]
mod renderer_recreation_tests {
    use super::*;

    #[test]
    fn full_font_atlas_replaces_partial_updates_and_keeps_other_textures() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.label("BMZ");
        });
        let font = egui::TextureId::default();
        let other = egui::TextureId::Managed(9);
        let partial = egui::epaint::ImageDelta::partial(
            [0, 0],
            egui::ColorImage::filled([1, 1], egui::Color32::WHITE),
            egui::TextureOptions::LINEAR,
        );
        let image = egui::epaint::ImageDelta::full(
            egui::ColorImage::filled([2, 2], egui::Color32::RED),
            egui::TextureOptions::NEAREST,
        );
        let mut delta = egui::TexturesDelta {
            set: vec![(other, image), (font, partial)],
            free: vec![egui::TextureId::Managed(3)],
        };
        prepend_full_font_texture(&ctx, &mut delta);
        let (id, full) = &delta.set[0];
        assert_eq!(*id, font);
        assert!(full.pos.is_none());
        assert_eq!(full.image.size(), ctx.fonts(|fonts| fonts.font_image_size()));
        assert_eq!(delta.set.iter().filter(|(id, _)| *id == font).count(), 1);
        assert_eq!(delta.set[1].0, other);
        assert_eq!(delta.free, [egui::TextureId::Managed(3)]);
    }
}
