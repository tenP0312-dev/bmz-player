use super::*;
use crate::app::arena_flow::session::ExitPress;

impl WinitApp {
    /// 選曲・モード選択での終了/戻る操作を1回分だけ取り出す。
    ///
    /// - クイックメニューの「終了」確認 → 終了。
    /// - Escape長押しの完了、または長押し時間0のEscape → モード選択へ戻る。
    ///   Viewerだけはモード選択を持たないので、従来どおり終了する。
    pub(super) fn take_select_exit_action(&mut self) -> Option<SelectExitAction> {
        // The Escape that left an arena room has to be released first.
        let exit = ExitPress {
            escape_held: self.input.keyboard_key_held("Escape"),
            requested: &mut self.select.select_exit_requested,
            started_at: &mut self.select.select_exit_hold_started_at,
        };
        if self.arena.swallows_exit(exit) {
            return None;
        }
        let view = self.view_state();
        let in_select_view = matches!(view, AppViewState::Select);
        let quit_requested = self.select.select_exit_requested;
        let back_requested = std::mem::take(&mut self.select.mode_select_requested);
        let confirmed = std::mem::take(&mut self.select.exit_confirmed);
        let due = select_exit_due(
            &mut self.select.select_exit_requested,
            &mut self.select.select_exit_hold_started_at,
            view,
            self.select.select_option_panel,
            self.input.keyboard_key_held("Escape"),
            Instant::now(),
            Duration::from_millis(u64::from(self.boot.profile_config.select.exit_hold_ms)),
        );
        let in_select = in_select_view && self.select.select_option_panel == 0;
        if due && quit_requested {
            return Some(if confirmed {
                SelectExitAction::ConfirmedQuit
            } else {
                SelectExitAction::Quit
            });
        }
        if due || (back_requested && in_select) {
            return Some(if self.viewer_mode || self.viewer_waiting {
                SelectExitAction::Quit
            } else {
                SelectExitAction::ModeSelect
            });
        }
        None
    }

    /// 選曲画面で偶数鍵（戻る）の長押しを数えてよい状態か。
    /// Viewer・設定フォルダ・検索・各メニュー・キー設定の入力待ちの間は数えない。
    fn select_back_hold_eligible(&self) -> bool {
        matches!(self.view_state(), AppViewState::Select)
            && self.select.select_option_panel == 0
            && !self.viewer_mode
            && !self.viewer_waiting
            && self.jobs.profile_change.is_none()
            && !in_settings_stack(&self.select.folder_stack)
            && self.select.key_config_edit.is_none()
            && self.select.settings_edit.is_none()
            && !self.select.search.is_active()
            && !self.ui.quick_menu.is_open()
            && !self.ui.egui.as_ref().is_some_and(|egui| egui.is_menu_visible())
    }

    /// 数えている偶数鍵が物理的に離されていれば捨てる。捨てたら true。
    fn discard_released_select_back_hold(&mut self) -> bool {
        let input = &self.input;
        self.select
            .select_back_hold
            .discard_if_released(|source| input.source_held(source.device, &source.control))
    }

    /// 短押しの「戻る」。フォルダ・コース作成・IR対戦の中は1つ戻る。
    /// ルートでは、長押し時間が0のときだけ（押した時点で）モード選択へ戻り、
    /// 0より大きいときは何もしない（モード選択へ戻るのは長押しだけ）。
    fn select_back_in_nested(&self) -> bool {
        !self.select.folder_stack.is_empty()
            || self.select.course_builder.is_some()
            || self.select.ir_battle.active
    }

    fn select_back_short_press(&mut self) {
        let in_nested = self.select_back_in_nested();
        match select_back_short_press_action(
            in_nested,
            self.boot.profile_config.select.exit_hold_ms,
        ) {
            SelectBackShortPress::ExitFolder => {
                self.apply_select_action(SelectAction::ExitFolder, None);
            }
            SelectBackShortPress::ModeSelect => self.select.mode_select_requested = true,
            SelectBackShortPress::None => {}
        }
    }

    /// 選曲画面の偶数鍵（戻る。E2は含まない）。押し続けるとモード選択へ戻り、
    /// 押し切る前に離したときは短押しの「戻る」。処理したら true。
    pub(super) fn route_select_back_hold(&mut self, input: &ResolvedInput) -> bool {
        let control = input.scene();
        if !control.is_back()
            || control.is_e2()
            || !(input.is_keyboard() || input.is_button_input())
        {
            return false;
        }
        let Some(source) = input.source() else {
            return false;
        };
        if !input.pressed() {
            return match self.select.select_back_hold.release_is_short_press(source) {
                Some(short) => {
                    if short {
                        self.select_back_short_press();
                    }
                    true
                }
                None => false,
            };
        }
        if !self.select_back_hold_eligible() {
            return false;
        }
        // 数えている鍵の Release を取りこぼした（選曲リスト読込中の入力やbounce経路で
        // 捨てられた等）なら、古い開始時刻を引き継がず今回の押下から数え直す。
        self.discard_released_select_back_hold();
        if self.select.select_back_hold.is_active() || input.repeat() {
            return true;
        }
        // 長押しはルートでだけ数える。フォルダ・コース作成・IR対戦の中は、押した時点で1つ戻る。
        if !select_back_hold_counts(
            self.select_back_in_nested(),
            self.boot.profile_config.select.exit_hold_ms,
        ) {
            self.select_back_short_press();
        } else {
            self.select.select_back_hold.press(source.clone(), Instant::now());
        }
        true
    }

    /// 毎フレーム: 偶数鍵を押し切ったらモード選択へ戻る要求を出す。
    /// 数えられない状態になったら、数えていた長押しを捨てる。
    pub(super) fn tick_select_back_hold(&mut self) {
        if !self.select.select_back_hold.is_active() {
            return;
        }
        if !self.select_back_hold_eligible() || self.select_back_in_nested() {
            self.select.select_back_hold.clear();
            return;
        }
        // 物理状態を正とする。数えている鍵がもう押されていないなら、Release を
        // 受け取れなかったものとして捨てる（押し切り扱いにしない）。
        if self.discard_released_select_back_hold() {
            return;
        }
        let hold = Duration::from_millis(u64::from(self.boot.profile_config.select.exit_hold_ms));
        if self.select.select_back_hold.poll_due(Instant::now(), hold) {
            tracing::info!("mode select requested by holding an even key on select");
            self.select.mode_select_requested = true;
        }
    }

    pub(super) fn select_exit_hold_snapshot(&self) -> ExitHoldSnapshot {
        ExitHoldSnapshot {
            // In an arena room the press does not close the application: the room lines show
            // its progress.
            elapsed_ms: self
                .select
                .select_exit_hold_started_at
                .or_else(|| self.select.select_back_hold.progress_started_at())
                .filter(|_| !self.arena_blocks_ordinary_play())
                .map(|started| started.elapsed().as_millis().min(i32::MAX as u128) as i32),
            duration_ms: self.boot.profile_config.select.exit_hold_ms.min(i32::MAX as u32) as i32,
        }
    }

    pub(super) fn select_time(&self) -> TimeUs {
        if !self.select.select_scene_timer_armed {
            return TimeUs::default();
        }
        let micros =
            self.select.select_scene_started_at.elapsed().as_micros().min(i64::MAX as u128) as i64;
        TimeUs(micros)
    }

    pub(super) fn select_bar_time(&self) -> TimeUs {
        if !self.select.select_scene_timer_armed {
            return TimeUs::default();
        }
        let micros =
            self.select.select_bar_started_at.elapsed().as_micros().min(i64::MAX as u128) as i64;
        TimeUs(micros)
    }

    pub(super) fn restart_select_bar_timer_without_scroll(&mut self, now: Instant) {
        self.select.select_bar_started_at = now;
        self.select.select_bar_scroll.reset();
    }

    pub(super) fn select_bar_scroll_remaining(&self) -> f64 {
        if !self.select.select_scene_timer_armed {
            return 0.0;
        }
        self.select.select_bar_scroll.remaining_at(Instant::now())
    }

    pub(super) fn restart_select_bar_timer_with_scroll(&mut self, rows: i32, duration: Duration) {
        let now = Instant::now();
        self.select.select_bar_started_at = now;
        if rows == 0 {
            self.select.select_bar_scroll.reset();
        } else {
            self.select.select_bar_scroll.move_by(rows, now, duration);
        }
    }

    pub(super) fn select_scroll_duration_low(&self) -> Duration {
        Duration::from_millis(u64::from(select_scroll_duration_low_ms(&self.boot.app_config)))
    }

    pub(super) fn select_scroll_duration_high(&self) -> Duration {
        Duration::from_millis(u64::from(select_scroll_duration_high_ms(&self.boot.app_config)))
    }

    pub(super) fn play_elapsed_time(&self) -> TimeUs {
        if self.viewer_mode
            && self.viewer_paused
            && let Some(elapsed) = self.viewer_paused_play_elapsed
        {
            return elapsed;
        }
        let micros =
            self.play.play_scene_started_at.elapsed().as_micros().min(i64::MAX as u128) as i64;
        TimeUs(micros)
    }

    pub(super) fn decide_snapshot(&self, decide: &DecideTransition) -> RenderSnapshot {
        let mut snapshot = decide.snapshot_for_render();
        let exit_duration = self.decide_exit_duration(decide.exit);
        let elapsed = match decide.fadeout_started_at {
            Some(fadeout_started_at) => {
                let fadeout_elapsed = fadeout_started_at.elapsed().min(exit_duration);
                let scene_elapsed = decide_fadeout_scene_elapsed(
                    fadeout_started_at.duration_since(decide.started_at),
                    fadeout_elapsed,
                    self.decide_scene_duration(),
                    exit_duration,
                    self.decide_fadeout_scene_timing(),
                );
                TimeUs(scene_elapsed.as_micros().min(i64::MAX as u128) as i64)
            }
            None => elapsed_since(decide.started_at),
        };
        snapshot.play_elapsed_time = elapsed;
        let exit_elapsed_ms = decide.fadeout_started_at.map(|started_at| {
            let exit_ms = exit_duration.as_millis().min(i32::MAX as u128) as i32;
            elapsed_since_ms(started_at).min(exit_ms)
        });
        // Timer 2 is the fadeout; an LR2 skip runs timer 3 (close) instead.
        match decide.exit {
            DecideExit::Fadeout => snapshot.fadeout_elapsed_ms = exit_elapsed_ms,
            DecideExit::Lr2Close => snapshot.failed_elapsed_ms = exit_elapsed_ms,
        }
        snapshot
    }

    pub(super) fn option_panel_time(&self) -> TimeUs {
        if !self.select.select_scene_timer_armed {
            return TimeUs::default();
        }
        let micros =
            self.select.option_panel_started_at.elapsed().as_micros().min(i64::MAX as u128) as i64;
        TimeUs(micros)
    }

    /// 押下中の入力元を現在の設定でそれぞれ解決し、E1〜E4 の保持状態を集約する。
    pub(super) fn reconcile_select_holds_from_pressed_controls(&mut self) {
        // E4（システムボタン）を押している間は、E1〜E3の本来の意味を止める。
        let (start_held, select_held, e_action_holds) =
            crate::app::system_button::suppress_e_holds_while_system_button(
                self.input.system_button.held() || self.ui.quick_menu.is_open(),
                select_hold_state_from_resolved(self.pressed_scene_controls()),
            );
        self.input.select_e_action_holds = e_action_holds;
        self.input.start_held = start_held;
        self.input.select_held = select_held;
    }

    pub(super) fn sync_select_holds_from_pressed_controls(&mut self) {
        self.reconcile_select_holds_from_pressed_controls();
        self.release_select_hold_without_pressed_control();
        self.update_select_option_panel();
    }

    pub(super) fn select_e_action_held(&self) -> bool {
        self.input.select_e_action_held()
    }

    pub(super) fn update_select_option_panel(&mut self) {
        let unavailable = !matches!(self.view_state(), AppViewState::Select)
            || self.select_navigation_pending()
            || in_settings_stack(&self.select.folder_stack)
            || !self.input_focused()
            || self.select.search.is_active()
            || self.select.ir_battle.active
            || self.select.key_config_edit.is_some()
            || self.viewer_waiting
            || self.ui.egui.as_ref().is_some_and(|ui| ui.blocks_game_input(false));
        let now = Instant::now();
        // START / SELECT の短押しに別の動作を割り当てているときは、長押しが成立するまで
        // オプションを開かない。詳細オプション（実験）は従来の押し方のまま。
        let detail_options = !unavailable && self.detail_options_enabled();
        let (start_held, select_held) = if detail_options {
            self.select.button_gestures.cancel();
            (self.input.start_held, self.input.select_held)
        } else {
            self.update_select_button_gestures(!unavailable, now)
        };
        let panel = if unavailable {
            self.reset_option_session_for_modal();
            0
        } else if detail_options {
            self.select.option_session.panel
        } else if self.select.option_session.opened_by_click
            || self.lr2_select_active()
            || self.owned_key_filter_active()
        {
            self.select.option_session.lr2_panel_for_holds(start_held, select_held)
        } else {
            self.reset_option_session_for_modal();
            match select_option_panel_for_holds(start_held, select_held) {
                // These skins have no third panel: the one opened first stays.
                3 if self.select_skin_has_setting_menu() => {
                    self.select.select_option_panel.clamp(1, 2)
                }
                panel => panel,
            }
        };
        let previous_panel = self.select.select_option_panel;
        let closing = if panel == 2 || !self.detail_options_available() {
            None
        } else if previous_panel == 2 {
            self.capture_detail_options_close()
        } else {
            // Keep the outgoing E2 across 3 -> 1/0 until its original timer expires.
            self.detail_options_closing_snapshot()
        };
        if transition_select_option_panel(
            &mut self.select.select_option_panel,
            &mut self.select.option_panel_started_at,
            &mut self.select.option_panel_off_started_at,
            &mut self.select.select_exit_hold_started_at,
            panel,
            now,
        ) {
            self.reset_detail_options_input();
            if previous_panel == 2 {
                self.save_detail_options_if_dirty();
            }
            if panel == 2 || previous_panel == 2 {
                self.sync_selected_play_mode();
            }
            if panel == 2 && self.select_skin_has_setting_menu() {
                self.open_setting_menu();
            }
            if let Some(sound_type) = select_option_panel_sound_for_scene_transition(
                self.current_scene_kind(),
                previous_panel,
                panel,
            ) {
                self.play_system_sound(sound_type);
            }
        }
        self.select.detail_options.closing = closing;
        self.reconcile_select_ir_battle_hold();
    }

    pub(super) fn begin_settings_edit(&mut self, entry_id: SettingsEntryId) {
        if !settings_entry_editable(&self.boot.profile_config, entry_id) {
            tracing::debug!(?entry_id, "settings edit ignored: setting is not applied");
            return;
        }
        self.select.settings_edit = Some(SelectSettingsEditSession::Profile(
            SettingsEditSession::capture(&self.boot.profile_config, entry_id),
        ));
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
        tracing::info!(?entry_id, "settings edit mode started");
    }

    pub(super) fn begin_app_settings_edit(&mut self, entry_id: AppSettingsEntryId) {
        let choices = self.app_settings_choices(entry_id);
        self.select.settings_edit = Some(SelectSettingsEditSession::App(
            AppSettingsEditSession::capture(&self.boot.app_config, entry_id, choices),
        ));
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
        tracing::info!(?entry_id, "app settings edit mode started");
    }

    fn app_settings_choices(&self, entry_id: AppSettingsEntryId) -> AppSettingsChoices {
        match entry_id {
            AppSettingsEntryId::AudioBackend => {
                AppSettingsChoices::AudioBackends(crate::audio::available_audio_backends())
            }
            AppSettingsEntryId::AudioOutputDevice | AppSettingsEntryId::AudioAsioDriver => {
                let mut names = vec![String::new()];
                names
                    .extend(crate::audio::list_output_devices(&self.boot.app_config.audio.backend));
                let configured = if entry_id == AppSettingsEntryId::AudioAsioDriver {
                    &self.boot.app_config.audio.asio_driver
                } else {
                    &self.boot.app_config.audio.output_device
                };
                if !configured.is_empty() && !names.contains(configured) {
                    names.push(configured.clone());
                }
                names.dedup();
                AppSettingsChoices::Text(names)
            }
            AppSettingsEntryId::VideoMonitor => {
                let mut names = vec![String::new()];
                if let Some(window) = self.window.as_ref() {
                    names.extend(
                        describe_monitors(window.available_monitors())
                            .into_iter()
                            .map(|monitor| monitor.facts.config_value()),
                    );
                }
                if !self.boot.app_config.video.monitor_name.is_empty()
                    && !names.contains(&self.boot.app_config.video.monitor_name)
                {
                    names.push(self.boot.app_config.video.monitor_name.clone());
                }
                names.dedup();
                AppSettingsChoices::Text(names)
            }
            AppSettingsEntryId::InputKeyboardBackend => AppSettingsChoices::KeyboardBackends(
                crate::input::availability::BackendAvailability::current().keyboards().collect(),
            ),
            AppSettingsEntryId::InputGamepadBackend => AppSettingsChoices::GamepadBackends(
                crate::input::availability::BackendAvailability::current().gamepads().collect(),
            ),
            AppSettingsEntryId::VideoRenderer => {
                let values = bmz_render::available_wgpu_backends()
                    .into_iter()
                    .map(|backend| match backend {
                        bmz_render::WgpuBackend::Auto => {
                            crate::config::app_config::RendererBackend::Auto
                        }
                        bmz_render::WgpuBackend::Vulkan => {
                            crate::config::app_config::RendererBackend::Vulkan
                        }
                        bmz_render::WgpuBackend::Metal => {
                            crate::config::app_config::RendererBackend::Metal
                        }
                        bmz_render::WgpuBackend::Dx12 => {
                            crate::config::app_config::RendererBackend::Dx12
                        }
                        bmz_render::WgpuBackend::Gl => {
                            crate::config::app_config::RendererBackend::Gl
                        }
                    })
                    .collect();
                AppSettingsChoices::Renderers(values)
            }
            _ => AppSettingsChoices::None,
        }
    }

    pub(super) fn cancel_settings_edit(&mut self) {
        let Some(session) = self.select.settings_edit.take() else {
            return;
        };
        match session {
            SelectSettingsEditSession::Profile(session) => {
                let entry_id = session.entry_id();
                let before = ProfileSettingsSnapshot::capture(&self.boot.profile_config);
                session.restore(&mut self.boot.profile_config);
                self.apply_profile_settings_changes(&before, Some(entry_id));
                tracing::info!(?entry_id, "settings edit cancelled");
            }
            SelectSettingsEditSession::App(session) => {
                let entry_id = session.entry_id;
                session.restore(&mut self.boot.app_config);
                tracing::info!(?entry_id, "app settings edit cancelled");
            }
            SelectSettingsEditSession::Choice(session) => self.cancel_settings_choice_edit(session),
        }
        self.play_system_sound(crate::system_sound::SoundType::FolderClose);
    }

    pub(super) fn commit_settings_edit(&mut self) {
        let Some(session) = self.select.settings_edit.take() else {
            return;
        };
        match session {
            SelectSettingsEditSession::Profile(session) => {
                self.commit_profile_settings_edit(session);
            }
            SelectSettingsEditSession::App(session) => {
                self.commit_app_settings_edit(session);
            }
            SelectSettingsEditSession::Choice(session) => self.commit_settings_choice_edit(session),
        }
    }

    fn commit_profile_settings_edit(&mut self, session: SettingsEditSession) {
        let entry_id = session.entry_id();
        let before = ProfileSettingsSnapshot::capture(&self.boot.profile_config);
        self.boot.profile_config.updated_at = now_unix_seconds();
        match self.save_profile_config_now() {
            Ok(()) => {
                self.apply_profile_settings_changes(&before, Some(entry_id));
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
                tracing::info!(?entry_id, "settings edit saved");
            }
            Err(error) => {
                tracing::error!(%error, ?entry_id, "failed to save settings");
                let before = ProfileSettingsSnapshot::capture(&self.boot.profile_config);
                session.restore(&mut self.boot.profile_config);
                self.apply_profile_settings_changes(&before, Some(entry_id));
            }
        }
    }

    fn commit_app_settings_edit(&mut self, session: AppSettingsEditSession) {
        let entry_id = session.entry_id;
        match self.save_app_config_now() {
            Ok(()) => {
                self.apply_committed_app_setting(&session);
                self.reload_select_items();
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
                tracing::info!(?entry_id, "app settings edit saved");
            }
            Err(error) => {
                tracing::error!(%error, ?entry_id, "failed to save app settings");
                session.restore(&mut self.boot.app_config);
            }
        }
    }

    pub(super) fn apply_select_audio_settings(&mut self) {
        if let Err(error) = self.save_app_config_now() {
            tracing::error!(%error, "failed to save audio settings before apply");
            let text = Localizer::new(self.boot.profile_config.ui.locale());
            self.show_left_overlay_toast(text.text("settings-audio-apply-failed"));
            return;
        }
        let applied = self.reopen_audio_output();
        self.reload_select_items();
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        if applied {
            self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            self.show_left_overlay_toast(text.text("settings-audio-apply-success"));
        } else {
            self.show_left_overlay_toast(text.text("settings-audio-apply-failed"));
        }
    }

    pub(super) fn begin_key_config_edit(
        &mut self,
        key_mode: bmz_core::lane::KeyMode,
        target: KeyBindingTarget,
    ) {
        self.select.key_config_edit =
            Some(KeyConfigEditSession::begin(key_mode, target, &self.boot.profile_config));
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
        tracing::info!(?key_mode, ?target, "key config listen started");
    }

    pub(super) fn cancel_key_config_edit(&mut self) {
        let Some(session) = self.select.key_config_edit.take() else {
            return;
        };
        let target = session.target;
        session.cancel(&mut self.boot.profile_config);
        self.suppress_select_analog_until_idle();
        self.play_system_sound(crate::system_sound::SoundType::FolderClose);
        tracing::info!(?target, "key config cancelled");
    }

    pub(super) fn commit_key_config_edit(&mut self) {
        let Some(session) = self.select.key_config_edit.take() else {
            return;
        };
        let target = session.target;
        if self.persist_key_config_change(session.snapshot()) {
            self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            tracing::info!(?target, "key config saved");
        } else {
            self.suppress_select_analog_until_idle();
        }
    }

    pub(super) fn apply_key_config_control(&mut self, control: &str) {
        let Some(session) = self.select.key_config_edit.as_ref() else {
            return;
        };
        if !session.listening {
            return;
        }
        if let Some(key) =
            session.target.slot().device_mismatch_hint_key(KeyConfigDeviceKind::Keyboard)
        {
            self.show_key_config_device_hint(key);
            return;
        }
        let target = session.target;
        let key_mode = session.key_mode;
        if crate::config::key_config::is_reserved_keyboard_control(control) {
            self.show_key_config_device_hint("profile-key-config-reserved");
            return;
        }
        if let Err(error) =
            apply_play_binding(&mut self.boot.profile_config.input, key_mode, target, control)
        {
            tracing::warn!(%error, ?key_mode, ?target, control, "failed to apply key binding");
            return;
        }
        self.commit_key_config_edit();
    }

    pub(super) fn apply_key_config_button(&mut self, control: &str, midi: bool) {
        let Some(session) = self.select.key_config_edit.as_ref() else {
            return;
        };
        if !session.listening {
            return;
        }
        if !session.target.slot().accepts_button(midi) {
            if !midi
                && let Some(key) =
                    session.target.slot().device_mismatch_hint_key(KeyConfigDeviceKind::Controller)
            {
                // アナログ軸の動きでは案内しない（押した時だけ）。
                if !control.starts_with("Axis") {
                    self.show_key_config_device_hint(key);
                }
            }
            return;
        }
        let target = session.target;
        let key_mode = session.key_mode;
        if let Err(error) =
            apply_play_binding(&mut self.boot.profile_config.input, key_mode, target, control)
        {
            tracing::warn!(%error, ?key_mode, ?target, control, "failed to apply controller binding");
            return;
        }
        self.commit_key_config_edit();
    }

    fn show_key_config_device_hint(&mut self, key: &str) {
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        // 通知は1件を置き換えるため、連打しても積み重ならない。
        self.show_left_overlay_toast(text.text(key));
    }

    pub(super) fn clear_key_config_binding(&mut self) {
        let Some(session) = self.select.key_config_edit.as_ref() else {
            return;
        };
        if !session.listening {
            return;
        }
        let target = session.target;
        let key_mode = session.key_mode;
        if let Err(error) =
            clear_play_binding(&mut self.boot.profile_config.input, key_mode, target)
        {
            tracing::warn!(%error, ?key_mode, ?target, "failed to clear key binding");
            return;
        }
        self.commit_key_config_edit();
    }

    pub(super) fn adjust_settings_edit(&mut self, direction: i32) {
        if direction == 0 {
            return;
        }
        let Some(session) = self.select.settings_edit.as_ref() else {
            return;
        };
        let profile_entry = match session {
            SelectSettingsEditSession::Profile(session) => Some(session.entry_id()),
            SelectSettingsEditSession::App(_) => None,
            SelectSettingsEditSession::Choice(_) => {
                self.adjust_settings_choice_edit(direction);
                return;
            }
        };
        let before =
            profile_entry.map(|_| ProfileSettingsSnapshot::capture(&self.boot.profile_config));
        let changed = match session {
            SelectSettingsEditSession::Profile(session) => {
                let delta = direction
                    * crate::config::settings_registry::settings_adjust_step(session.entry_id());
                adjust_settings_draft(&mut self.boot.profile_config, session, delta)
            }
            SelectSettingsEditSession::App(session)
                if session.entry_id == AppSettingsEntryId::MidiPort =>
            {
                self.midi.status().cycle_port(&mut self.boot.app_config.input.midi.port, direction)
            }
            SelectSettingsEditSession::App(session) => {
                session.adjust(&mut self.boot.app_config, direction)
            }
            SelectSettingsEditSession::Choice(_) => unreachable!("handled above"),
        };
        if !changed {
            return;
        }
        if let Some(before) = &before {
            let freq_before = before.freq_semitones();
            if self.arena_limit_freq(freq_before)
                && self.boot.profile_config.play.freq_semitones == freq_before
            {
                return;
            }
        }
        if let Some(entry_id) = profile_entry {
            self.apply_profile_settings_changes(
                before.as_ref().expect("profile edit captured settings"),
                Some(entry_id),
            );
        }
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    /// The select input device takes effect immediately, whichever UI changed it.
    pub(super) fn sync_changed_select_input_mode_from_profile(
        &mut self,
        before: &ProfileInputConfig,
    ) {
        if before.select_input_mode != self.boot.profile_config.input.select_input_mode {
            self.rebuild_select_key_bindings();
        }
    }

    fn rebuild_select_key_bindings(&mut self) {
        self.cancel_select_ir_battle_hold();
        self.select.select_keys = SceneInputResolver::from_profile(&self.boot.profile_config.input);
        self.sync_select_holds_from_pressed_controls();
    }

    pub(super) fn sync_changed_gamepad_analog_config_from_profile(
        &mut self,
        before: &ProfileInputConfig,
    ) {
        let after = &self.boot.profile_config.input;
        if before.gamepad1 == after.gamepad1 && before.gamepad2 == after.gamepad2 {
            return;
        }
        self.apply_gamepad_analog_config();
    }

    pub(super) fn apply_gamepad_analog_config(&mut self) {
        let configs = gamepad_scratch_configs(&self.boot.profile_config.input);
        let slots =
            resolve_gamepad_runtime_slots(&self.boot.app_config.input, self.gamepad.as_ref());
        if let Some(gamepad) = &mut self.gamepad {
            gamepad.set_analog_config(
                configs,
                crate::input::gamepad::GamepadSlotMap::from_device_ids(slots),
            );
        }
        self.reset_select_analog_scroll();
        self.reset_play_analog_scroll();
        self.clear_result_ir_scroll_input();
    }

    pub(super) fn sync_select_play_options_from_profile(&mut self) {
        let options = select_play_options_from_profile(&self.boot.profile_config.play);
        self.set_select_play_options(options);
    }

    pub(in crate::app) fn sync_changed_select_score_context(&mut self, before: SelectScoreContext) {
        let after = SelectScoreContext::from_profile(&self.boot.profile_config);
        if before == after {
            return;
        }

        // An edit to a non-selected mode leaves the cursor's IR context
        // unchanged, but RANDOM SELECT can still start a chart from that mode.
        self.select.select_ir.clear();
        self.select.details.get_mut().invalidate();
        // 同じフォルダの難易度ランプ・クリアオプション履歴は、読んだ記録先（判定ルール）のものを
        // 譜面・フォルダごとに覚えている。判定ルールやプラグインが変わったら、別の記録の値を
        // 見せないよう捨てる。
        *self.select.lr2_select_cache.get_mut() = Default::default();
        let score_source = crate::judge_plugins::select_score_source(
            &self.boot.app_paths,
            &self.boot.profile_paths,
            &self.boot.profile_config,
        );
        if before.judge_plugin != after.judge_plugin
            || before.plugin_gauge_kind != after.plugin_gauge_kind
        {
            // 成績の読み先の DB が変わるので、フォルダの集計の作業スレッドを作り直す。
            match SelectFolderSummaryRuntime::new(
                self.boot.app_paths.library_db.clone(),
                score_source.score_db.clone(),
                self.boot.profile_paths.root_dir.clone(),
                &self.select.folder_stack,
                score_source.ln,
                score_source.modes,
            ) {
                Ok(runtime) => self.select.select_folder_summaries = runtime,
                Err(error) => tracing::warn!(%error, "failed to rebuild folder summaries"),
            }
            *self.select.plugin_view_db.borrow_mut() = None;
            if let Some(id) =
                after.judge_plugin.as_ref().filter(|_| before.judge_plugin != after.judge_plugin)
            {
                let mut args = FluentArgs::new();
                args.set("name", id.clone());
                let text = Localizer::new(self.boot.profile_config.ui.locale());
                self.show_left_overlay_toast(text.format("toast-select-judge-plugin", &args));
            }
        }
        self.select.replay_slot_cache.replace(None);
        for item in &mut self.select.select_items {
            if let SelectItem::Chart(row) = item {
                row.replay_slots = [false; 4];
            }
        }
        self.select.select_folder_summaries.sync_score_context(
            &mut self.select.select_items,
            score_source.ln,
            score_source.modes,
        );
        self.reload_select_items();
        self.invalidate_play_preload();
        if let Some(cache) = &mut self.play.play_media_cache {
            // Rule or LN edits in any slot can invalidate the prepared chart's
            // ScoreKey. BGA assets and decoders are independent of both.
            cache.prepared_chart = None;
        }
        tracing::info!(
            modes = ?after.modes,
            fallback_ln = after.fallback_ln.display_label(),
            "applied profile score context to select"
        );
    }

    pub(super) fn current_select_play_options(&self) -> CurrentPlayOptions {
        CurrentPlayOptions {
            arrange: self.select.arrange_option,
            arrange_2p: self.select.arrange_option_2p,
            target: self.select.target_option,
            gauge: self.select.gauge_option,
            gauge_auto_shift: self.select.gauge_auto_shift_option,
            bottom_shiftable_gauge: self.select.bottom_shiftable_gauge_option,
            double_option: self.select.double_option,
            hs_fix: self.select.hs_fix_option,
            session_mode: self.select.session_mode,
        }
    }

    pub(super) fn set_select_play_options(&mut self, options: CurrentPlayOptions) {
        self.select.arrange_option = options.arrange;
        self.select.arrange_option_2p = options.arrange_2p;
        self.select.target_option = options.target;
        self.select.gauge_option = options.gauge;
        self.select.gauge_auto_shift_option = options.gauge_auto_shift;
        self.select.bottom_shiftable_gauge_option = options.bottom_shiftable_gauge;
        self.select.double_option = options.double_option;
        self.select.hs_fix_option = options.hs_fix;
        self.select.session_mode = options.session_mode;
    }

    pub(super) fn route_settings_control(&mut self, input: &ResolvedInput) -> bool {
        let control = input.scene();
        let bindings = control.settings_input();

        if input.synthesized_analog_axis() && (control.is_scratch_up() || control.is_scratch_down())
        {
            return true;
        }

        if self.select.key_config_edit.is_some() {
            if bindings.back {
                self.cancel_key_config_edit();
            }
            return true;
        }

        if self.select.settings_edit.is_some() {
            if bindings.confirm {
                self.commit_settings_edit();
                return true;
            }
            if bindings.back {
                self.cancel_settings_edit();
                return true;
            }
            if bindings.increase {
                self.adjust_settings_edit(1);
                return true;
            }
            if bindings.decrease {
                self.adjust_settings_edit(-1);
                return true;
            }
            return true;
        }

        if bindings.back {
            self.exit_folder();
            return true;
        }
        if let Some(select_move) = settings_browse_move_control(control) {
            self.move_selection(select_move);
            if let Some(source) = input.source() {
                self.start_select_hold_move(SelectHoldMove::List(select_move), source.clone());
            }
            return true;
        }
        if bindings.confirm {
            return match self.select.select_items.get(self.select.selected_index) {
                Some(SelectItem::Config(row)) => {
                    self.begin_settings_edit(row.entry_id);
                    true
                }
                Some(SelectItem::AppConfig(row)) => {
                    self.begin_app_settings_edit(row.entry_id);
                    true
                }
                Some(SelectItem::KeyBinding(row)) => {
                    self.begin_key_config_edit(row.key_mode, row.target);
                    true
                }
                Some(SelectItem::Folder { .. }) => {
                    self.enter_or_play_selected();
                    true
                }
                Some(SelectItem::SettingsBack | SelectItem::SettingsClose) => {
                    self.exit_folder();
                    true
                }
                Some(SelectItem::AdvancedSettings) => {
                    self.open_advanced_settings_from_select();
                    true
                }
                Some(SelectItem::ApplyAudioSettings) => {
                    self.apply_select_audio_settings();
                    true
                }
                Some(SelectItem::SettingsChoice(_) | SelectItem::SettingsAction(_)) => {
                    self.activate_selected_settings_row();
                    true
                }
                _ => false,
            };
        }
        false
    }

    pub(super) fn cycle_bga_option(&mut self) {
        self.boot.profile_config.play.bga = cycle_bga_option(self.boot.profile_config.play.bga);
        tracing::info!(
            bga = bga_mode_as_str(self.boot.profile_config.play.bga),
            "bga option changed"
        );
    }

    pub(super) fn toggle_gauge_auto_shift(&mut self) {
        self.select.gauge_auto_shift_option =
            cycle_gauge_auto_shift_option(self.select.gauge_auto_shift_option);
        self.boot.profile_config.play.gauge_auto_shift = self.select.gauge_auto_shift_option;
        self.finish_selected_play_mode_edit();
        tracing::info!(
            gauge_auto_shift = gauge_auto_shift_as_str(self.select.gauge_auto_shift_option),
            "gauge auto shift changed"
        );
    }

    pub(super) fn toggle_visual_offset_auto_adjust(&mut self) {
        if !self.begin_judge_timing_edit() {
            return;
        }
        self.boot.profile_config.judge.visual_offset_auto_adjust =
            !self.boot.profile_config.judge.visual_offset_auto_adjust;
        self.boot.profile_config.sync_active_play_mode();
        self.boot.profile_config.updated_at = now_unix_seconds();
        self.sync_realtime_profile_settings();
        tracing::info!(
            visual_offset_auto_adjust = self.boot.profile_config.judge.visual_offset_auto_adjust,
            "visual offset auto adjust changed"
        );
    }

    /// 選曲 PLAY OPTION パネルの操作。KEY1 / KEY2 は入力元の側の配置、KEY3〜KEY7 は
    /// 側に依存しない共通操作。
    pub(super) fn apply_play_option_input(&mut self, control: &ResolvedControl) -> bool {
        // `bmzSkinProfiles` panels keep the standard key legends of this screen.
        if self.owned_key_filter_active() && !self.select_skin_uses_skin_profiles() {
            // Match the panel's key legends. The skin event plays the change sound.
            let (event, direction) = match control.ui_key() {
                Some(1) => (42, 1),
                Some(2) => (42, -1),
                Some(3) => (40, 1),
                Some(4) => (54, 1),
                Some(5) => (55, 1),
                Some(6) => (43, 1),
                Some(7) => (43, -1),
                _ => return false,
            };
            self.execute_select_skin_event(event, direction);
            return false;
        }
        if self.lr2_select_active() {
            // The LR2 button plays the option sound itself, only when a value changes.
            if let Some(lane) = control.option_lane() {
                self.apply_lr2_option_lane(lane);
            }
            return false;
        }
        if let Some((side, forward)) = control.arrange_input() {
            let lane = match (side, forward) {
                (PlayerSide::P1, true) => Lane::Key1,
                (PlayerSide::P1, false) => Lane::Key2,
                (PlayerSide::P2, true) => Lane::Key8,
                (PlayerSide::P2, false) => Lane::Key9,
            };
            return self.apply_arrange_option_lane(lane);
        }
        if control.ui_key() == Some(4) && self.select_skin_uses_skin_profiles() {
            return self.cycle_select_skin_profile(1);
        }
        match control.ui_key() {
            Some(3) => {
                if self.cycle_plugin_gauge_kind(1) {
                    return true;
                }
                self.select.gauge_option = cycle_gauge_option(self.select.gauge_option);
                tracing::info!(gauge = ?self.select.gauge_option, "gauge option changed");
                true
            }
            Some(4) => {
                if self.cycle_plugin_gauge_kind(-1) {
                    return true;
                }
                self.select.gauge_option = cycle_gauge_option_prev(self.select.gauge_option);
                tracing::info!(gauge = ?self.select.gauge_option, "gauge option changed");
                true
            }
            Some(5) => {
                if !self.begin_selected_play_mode_edit() {
                    return false;
                }
                self.select.hs_fix_option = self.select.hs_fix_option.cycle();
                self.boot.profile_config.play.hs_fix =
                    hs_fix_config_from_option(self.select.hs_fix_option);
                self.finish_selected_play_mode_edit();
                tracing::info!(
                    hs_fix = self.select.hs_fix_option.as_str(),
                    "HS-FIX option changed"
                );
                true
            }
            Some(6) => {
                self.select.double_option = self.select.double_option.cycle();
                if matches!(
                    self.select.double_option,
                    DoubleOption::Battle | DoubleOption::BattleAutoScratch
                ) && self.boot.profile_config.play.key_mode_conversion
                    != KeyModeConversionConfig::Off
                {
                    self.boot.profile_config.play.key_mode_conversion =
                        KeyModeConversionConfig::Off;
                    self.boot.profile_config.updated_at = now_unix_seconds();
                    self.invalidate_play_preload();
                    self.play.play_media_cache = None;
                }
                tracing::info!(
                    double_option = self.select.double_option.as_str(),
                    "double option changed"
                );
                true
            }
            Some(7) => {
                self.cycle_select_session_mode(1);
                true
            }
            _ => false,
        }
    }

    fn apply_arrange_option_lane(&mut self, lane: Lane) -> bool {
        let lane = self.selected_arrange_option_lane(lane);
        let (arrange, forward) = match lane {
            Lane::Key1 => (&mut self.select.arrange_option, true),
            Lane::Key2 => (&mut self.select.arrange_option, false),
            Lane::Key8 => (&mut self.select.arrange_option_2p, true),
            Lane::Key9 => (&mut self.select.arrange_option_2p, false),
            _ => return false,
        };
        *arrange = if forward { arrange.cycle() } else { arrange.cycle_prev() };
        tracing::info!(?lane, arrange = arrange.as_str(), "arrange option changed");
        true
    }

    /// 旧3パネル方式のアシストパネル。
    pub(super) fn apply_legacy_assist_input(&mut self, control: &ResolvedControl) {
        if let Some(event_id) = control.legacy_assist_event() {
            self.execute_select_skin_event(event_id, 1);
        }
    }

    pub(super) fn cycle_select_session_mode(&mut self, arg: i32) {
        let next = match arg.cmp(&0) {
            std::cmp::Ordering::Greater => self.select.session_mode.cycle(),
            std::cmp::Ordering::Less => self.select.session_mode.cycle_prev(),
            std::cmp::Ordering::Equal => return,
        };
        self.set_session_mode(next);
        tracing::info!(session_mode = next.as_str(), "session mode changed");
    }

    pub(super) fn set_session_mode(&mut self, session_mode: SessionMode) {
        self.select.session_mode = session_mode;
        self.boot.profile_config.play.session_mode = Some(session_mode);
        self.boot.profile_config.play.auto_play = session_mode.primary_autoplay();
    }

    pub(super) fn apply_target_option_cycle(&mut self, cycle: TargetCycle) {
        if self.select_skin_lists_rival_targets() {
            self.step_target_list(cycle == TargetCycle::Next);
            return;
        }
        self.select.target_option = match cycle {
            TargetCycle::Previous => self.select.target_option.cycle_prev(),
            TargetCycle::Next => self.select.target_option.cycle(),
        };
        self.boot.profile_config.play.target = target_config_from_option(self.select.target_option);
        self.finish_selected_play_mode_edit();
        tracing::info!(target = self.select.target_option.as_str(), "target option changed");
    }

    pub(super) fn apply_detail_option_control(&mut self, control: &ResolvedControl) -> bool {
        if self.owned_key_filter_active() {
            let (event, direction) = match control.ui_key() {
                Some(1) => (72, 1),
                Some(2) => (78, 1),
                Some(3) => (75, 1),
                Some(5) => (74, -1),
                Some(7) => (74, 1),
                _ => return false,
            };
            self.execute_select_skin_event(event, direction);
            return false;
        }
        if control.is_ui_key(1) {
            self.cycle_bga_option();
            true
        } else if let Some(delta) = green_number_delta_control(control) {
            self.adjust_select_green_number(delta)
        } else if let Some(delta_ms) = visual_offset_delta_control(control) {
            self.adjust_visual_offset_ms(delta_ms)
        } else {
            false
        }
    }

    pub(super) fn adjust_select_green_number(&mut self, delta: i32) -> bool {
        if !self.begin_selected_play_mode_edit() {
            return false;
        }
        if self.boot.profile_config.lane.floating_policy == FloatingPolicyConfig::Disabled {
            return false;
        }
        let current = self.boot.profile_config.lane.target_green_number.max(1);
        let next = adjusted_green_number(current, delta);
        if current == next {
            return false;
        }
        self.boot.profile_config.lane.target_green_number = next;
        self.finish_selected_play_mode_edit();
        self.sync_realtime_profile_settings();
        tracing::info!(target_green_number = next, "select green number changed");
        true
    }

    fn begin_judge_timing_edit(&mut self) -> bool {
        let runtime_mode = crate::app::select_flow_mode_config::play_config_key_mode_for_runtime(
            self.play.active_play.as_ref().map(|active| active.running.session.key_modes().input()),
            self.play.pending_play_start.as_ref().map(|pending| pending.key_modes.input()),
        );
        if let Some(key_mode) = runtime_mode {
            self.boot.profile_config.activate_input_mode(key_mode);
            true
        } else {
            self.begin_selected_play_mode_edit()
        }
    }

    pub(super) fn adjust_visual_offset_ms(&mut self, delta_ms: i32) -> bool {
        if !self.begin_judge_timing_edit() {
            return false;
        }
        let changed = crate::config::settings_registry::adjust_settings_value(
            &mut self.boot.profile_config,
            SettingsEntryId::VisualOffsetMs,
            delta_ms,
        );
        if changed {
            // visual offsetはpreload一致条件に含まれず、install時にprofileから適用される。
            // LOAD中にpreloadを無効化するとPlay開始が止まるため、ここでは無効化しない。
            self.boot.profile_config.sync_active_play_mode();
            self.boot.profile_config.updated_at = now_unix_seconds();
            self.sync_realtime_profile_settings();
            tracing::info!(
                visual_offset_ms = self.boot.profile_config.judge.visual_offset_us / 1_000,
                "visual judge offset changed"
            );
        }
        changed
    }

    pub(super) fn apply_select_action(
        &mut self,
        action: SelectAction,
        hold_control: Option<&InputSource>,
    ) {
        if self.jobs.profile_change.is_some() || self.select_navigation_pending() {
            return;
        }
        if self.select.ir_battle.active {
            match action {
                SelectAction::EnterOrPlay => self.start_selected_battle(),
                SelectAction::ExitFolder => {
                    self.close_select_ir_battle();
                }
                SelectAction::OpenFolder => self.handle_select_open_folder_action(),
                SelectAction::Reload => self.reload_from_select_context(),
                SelectAction::AutoplayFolder => self.start_autoplay_folder_selected(),
                SelectAction::ExportVideo => {}
                SelectAction::OpenPrimaryIr => self.open_primary_ir_for_selected(),
                SelectAction::OpenKeyConfig => self.execute_select_skin_event(13, 0),
                SelectAction::CycleRival => self.cycle_active_rival(1),
                SelectAction::OpenDocuments => self.open_selected_chart_documents(),
                SelectAction::Move(select_move) => {
                    self.move_selection(select_move);
                    if matches!(
                        select_move,
                        SelectMove::Previous
                            | SelectMove::Next
                            | SelectMove::PagePrevious
                            | SelectMove::PageNext
                            | SelectMove::JumpPrevious
                            | SelectMove::JumpNext
                    ) && let Some(control) = hold_control
                    {
                        self.start_select_hold_move(
                            SelectHoldMove::List(select_move),
                            control.clone(),
                        );
                    }
                }
                SelectAction::FavoriteSong
                | SelectAction::FavoriteChart
                | SelectAction::SameFolder
                | SelectAction::ModeFilter
                | SelectAction::Sort
                | SelectAction::LnMode
                | SelectAction::DifficultyFilter
                | SelectAction::ReplayCycle
                | SelectAction::ReplayPlay => {}
            }
            return;
        }
        match action {
            SelectAction::EnterOrPlay => self.enter_or_play_selected(),
            SelectAction::ExitFolder => self.exit_folder(),
            SelectAction::OpenFolder => self.handle_select_open_folder_action(),
            SelectAction::Reload => self.reload_from_select_context(),
            SelectAction::AutoplayFolder => self.start_autoplay_folder_selected(),
            SelectAction::ExportVideo => {
                match self.select.select_items.get(self.select.selected_index) {
                    Some(SelectItem::Chart(row)) if row.chart.is_some() => {
                        let profile = select_video_export_profile(
                            &self.boot.profile_config,
                            self.selected_source_key_mode(),
                            self.selected_play_config_key_mode(),
                            self.current_select_play_options(),
                        );
                        if let Err(error) = self.ui.video_export.start(
                            crate::ui::chart_tools::VideoExportTarget::Select(row),
                            &self.boot.app_paths,
                            &profile,
                            false,
                        ) {
                            self.show_left_overlay_toast(format!("{error:#}"));
                        }
                    }
                    _ => self.show_left_overlay_toast(
                        Localizer::new(self.boot.profile_config.ui.locale())
                            .text("chart-tools-select-chart"),
                    ),
                }
                self.select.select_exit_hold_started_at = None;
            }
            SelectAction::OpenPrimaryIr => self.open_primary_ir_for_selected(),
            SelectAction::OpenKeyConfig => self.execute_select_skin_event(13, 0),
            SelectAction::CycleRival => self.cycle_active_rival(1),
            SelectAction::OpenDocuments => self.open_selected_chart_documents(),
            SelectAction::FavoriteSong => self.toggle_favorite_song_selected(),
            SelectAction::FavoriteChart => self.toggle_favorite_chart_selected(),
            SelectAction::SameFolder => self.open_same_folder_for_selected(),
            SelectAction::ModeFilter => self.cycle_select_mode_filter(1),
            SelectAction::Sort => self.cycle_select_sort(1),
            SelectAction::LnMode => self.cycle_select_ln_mode(1),
            SelectAction::DifficultyFilter => self.cycle_select_difficulty_filter(1),
            SelectAction::ReplayCycle => {
                self.cycle_selected_replay_slot(1);
            }
            SelectAction::ReplayPlay => {
                self.start_selected_replay_slot();
            }
            SelectAction::Move(select_move) => {
                self.move_selection(select_move);
                if matches!(
                    select_move,
                    SelectMove::Previous
                        | SelectMove::Next
                        | SelectMove::PagePrevious
                        | SelectMove::PageNext
                        | SelectMove::JumpPrevious
                        | SelectMove::JumpNext
                ) && let Some(control) = hold_control
                {
                    self.start_select_hold_move(SelectHoldMove::List(select_move), control.clone());
                }
            }
        }
    }

    pub(super) fn apply_result_action(&mut self, action: ResultAction, course_result: bool) {
        match (course_result, action) {
            (false, ResultAction::Retry) => {
                self.begin_result_exit(ResultExitAction::Retry(ResultRetryMode::SameArrange))
            }
            (true, ResultAction::Retry) => {
                self.begin_result_exit(ResultExitAction::RetryCourseSameArrange)
            }
            (_, ResultAction::Leave) => self.begin_result_exit(ResultExitAction::Leave),
        }
    }
}

/// 選曲・モード選択で取り出した終了/戻る操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum SelectExitAction {
    Quit,
    /// 終了の確認で「はい」を選んだ。先に今日のリザルトを出すことがある。
    ConfirmedQuit,
    ModeSelect,
}

fn select_exit_due(
    requested: &mut bool,
    started_at: &mut Option<Instant>,
    view: AppViewState,
    option_panel: u8,
    escape_held: bool,
    now: Instant,
    duration: Duration,
) -> bool {
    let allowed = matches!(view, AppViewState::Select) && option_panel == 0;
    // 終了の確認は、モード選択（パネルなし）からも受ける。
    let request_allowed = allowed || matches!(view, AppViewState::ModeSelect);
    let requested = std::mem::take(requested);
    let hold_due = select_exit_hold_due_after(started_at, allowed && escape_held, now, duration);
    (request_allowed && requested) || hold_due
}

#[cfg(test)]
mod exit_tests {
    use super::*;

    #[test]
    fn zero_duration_requests_are_discarded_while_a_panel_or_other_scene_is_open() {
        let now = Instant::now();
        for (view, panel) in [
            (AppViewState::Select, 1),
            (AppViewState::Select, 2),
            (AppViewState::Select, 3),
            (AppViewState::Decide, 0),
            (AppViewState::Play, 0),
            (AppViewState::Result, 0),
        ] {
            let mut requested = true;
            let mut started = Some(now);
            assert!(!select_exit_due(
                &mut requested,
                &mut started,
                view,
                panel,
                true,
                now,
                Duration::ZERO,
            ));
            assert!(!requested);
            assert!(started.is_none());
            assert!(!select_exit_due(
                &mut requested,
                &mut started,
                AppViewState::Select,
                0,
                false,
                now,
                Duration::ZERO,
            ));
        }
    }

    #[test]
    fn zero_duration_root_press_survives_release_and_is_consumed_once() {
        let mut requested = true;
        let mut started = None;
        for expected in [true, false] {
            assert_eq!(
                select_exit_due(
                    &mut requested,
                    &mut started,
                    AppViewState::Select,
                    0,
                    false,
                    Instant::now(),
                    Duration::ZERO,
                ),
                expected,
            );
        }
    }
}

/// 選曲の偶数鍵の短押しが何を起こすか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SelectBackShortPress {
    ExitFolder,
    ModeSelect,
    None,
}

/// 偶数鍵の長押し（モード選択へ戻る）を数えるか。ルートで`exit_hold_ms`が0より大きいときだけ。
/// フォルダ・コース作成・IR対戦の中は数えず（進捗も出さず）、押した時点で1つ戻る。
fn select_back_hold_counts(in_nested: bool, exit_hold_ms: u32) -> bool {
    !in_nested && exit_hold_ms > 0
}

fn select_back_short_press_action(in_nested: bool, exit_hold_ms: u32) -> SelectBackShortPress {
    if in_nested {
        SelectBackShortPress::ExitFolder
    } else if exit_hold_ms == 0 {
        SelectBackShortPress::ModeSelect
    } else {
        SelectBackShortPress::None
    }
}

#[cfg(test)]
mod back_short_press_tests {
    use super::*;

    #[test]
    fn root_short_press_does_not_return_to_mode_select() {
        assert_eq!(select_back_short_press_action(false, 500), SelectBackShortPress::None);
    }

    #[test]
    fn nested_short_press_still_goes_back_one_level() {
        assert_eq!(select_back_short_press_action(true, 500), SelectBackShortPress::ExitFolder);
        assert_eq!(select_back_short_press_action(true, 0), SelectBackShortPress::ExitFolder);
    }

    #[test]
    fn the_hold_is_counted_only_at_the_root() {
        assert!(select_back_hold_counts(false, 500));
        assert!(!select_back_hold_counts(true, 500), "folders, course builder and IR battle");
        assert!(!select_back_hold_counts(false, 0));
        assert!(!select_back_hold_counts(true, 0));
    }

    #[test]
    fn zero_hold_returns_to_mode_select_on_press_at_root() {
        assert_eq!(select_back_short_press_action(false, 0), SelectBackShortPress::ModeSelect);
    }
}
