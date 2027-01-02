use super::*;
use crate::config::profile_config::SevenToNinePattern;
use bmz_render::scene::{
    SKIN_PROFILE_GAUGE, SKIN_PROFILE_IR, SkinProfileIrResult, SkinProfileSwitchSnapshot,
};

impl WinitApp {
    pub(super) fn apply_skin_mixer_change(&mut self) {
        self.boot.profile_config.updated_at = now_unix_seconds();
        self.select.detail_options.mixer_changed_at = Some(Instant::now());
        if let Some(runtime) = &self.audio.audio_runtime {
            runtime.set_mixer(self.boot.profile_config.audio_mix.mixer);
        }
    }

    pub(super) fn owned_key_filter_active(&self) -> bool {
        self.renderer.select_skin_document().is_some_and(|d| d.uses_owned_key_filter())
    }

    pub(super) fn select_skin_uses_skin_profiles(&self) -> bool {
        self.renderer.select_skin_document().is_some_and(|document| document.bmz_skin_profiles)
    }

    pub(super) fn select_skin_lists_rival_targets(&self) -> bool {
        self.renderer.select_skin_document().is_some_and(|document| document.bmz_target_rivals)
    }

    /// TARGET の一覧に続ける、選べるライバルの id。
    fn target_list_rivals(&self) -> (Vec<String>, Option<usize>) {
        let ids = crate::screens::select_ir::selectable_rival_ids(&self.boot.profile_config);
        let active = self.boot.profile_config.rival.active_rival.trim();
        let index = ids.iter().position(|id| id == active);
        (ids, index)
    }

    pub(super) fn select_target_rivals_snapshot(
        &self,
    ) -> Option<Arc<bmz_render::scene::SelectTargetRivalsSnapshot>> {
        self.select_skin_lists_rival_targets().then(|| {
            let (ids, active) = self.target_list_rivals();
            let entries = &self.boot.profile_config.rival.entries;
            let names = ids
                .into_iter()
                .map(|id| match entries.iter().find(|entry| entry.id == id) {
                    Some(entry) if !entry.display_name.is_empty() => entry.display_name.clone(),
                    _ => id,
                })
                .collect();
            Arc::new(bmz_render::scene::SelectTargetRivalsSnapshot { names, active })
        })
    }

    /// 固定の目標とライバルを1つの一覧として進める。ライバルは7キーの選択と同じ相手で、
    /// 固定の目標へ戻ると解除する。相手のスコアがない曲では RIVAL NEXT と比べる。
    pub(super) fn step_target_list(&mut self, forward: bool) {
        use crate::select_options::TargetListRow;
        let (ids, active) = self.target_list_rivals();
        let row = active.map_or(TargetListRow::Fixed(self.select.target_option), |index| {
            TargetListRow::Rival(index)
        });
        let (option, rival) = match row.step(ids.len(), forward) {
            TargetListRow::Fixed(option) => (option, String::new()),
            TargetListRow::Rival(index) => (TargetOption::RivalNext, ids[index].clone()),
        };
        self.select.target_option = option;
        if active.is_some() || !rival.is_empty() {
            self.boot.profile_config.rival.active_rival = rival;
            self.boot.profile_config.updated_at = now_unix_seconds();
            self.queue_profile_config_save("target rival");
            let target = crate::screens::select_ir::SelectRivalFetchTarget::from_profile(
                &self.boot.profile_config,
            );
            self.select.select_ir.update_rival(target, &self.boot.profile_paths.root_dir);
            self.update_local_rival();
        }
        tracing::info!(
            target = self.select.target_option.as_str(),
            rival = %self.boot.profile_config.rival.active_rival,
            "target list changed"
        );
    }

    /// 選択中の曲で使うプレイスキンの設定枠。曲以外の行では7K。
    pub(super) fn selected_play_skin_target(&self) -> crate::ui::Lr2SkinTarget {
        let session = self.select.session_mode;
        let key_mode = self.detail_options_mode().raw();
        crate::ui::Lr2SkinTarget::for_play(
            &self.boot.profile_config.skin,
            key_mode,
            session.uses_battle_skin(),
        )
    }

    pub(super) fn select_skin_profiles_snapshot(
        &self,
    ) -> Option<Arc<bmz_render::scene::SelectSkinProfilesSnapshot>> {
        self.select_skin_uses_skin_profiles().then(|| {
            let target = self.selected_play_skin_target();
            let mut snapshot =
                target.skin_profiles(&self.boot.profile_config.skin, &self.boot.app_paths);
            snapshot.last_switch = self
                .select
                .last_skin_profile_switch
                .as_ref()
                .filter(|last| last.target == target && Some(last.index) == snapshot.active)
                .map(|last| SkinProfileSwitchSnapshot {
                    changed: last.changed,
                    ir: last.ir,
                    elapsed_ms: last.at.elapsed().as_millis().min(i32::MAX as u128) as i32,
                });
            Arc::new(snapshot)
        })
    }

    /// プレイスキンは曲の開始時に設定を比べて読むので、選曲中は読み直さない。
    pub(super) fn cycle_select_skin_profile(&mut self, direction: i32) -> bool {
        let action = crate::ui::SkinProfileAction::Step(direction);
        if !self.apply_skin_profile_action(self.selected_play_skin_target(), action) {
            return false;
        }
        self.queue_profile_config_save("skin profile");
        true
    }

    /// スキンプロファイルの操作。判定・ゲージ・IR を含むプロファイルでは、設定を直接変えたときと
    /// 同じ更新（記録の読み先、IR の再取得、先読みの破棄）も行う。保存は呼び出し側で行う。
    pub(in crate::app) fn apply_skin_profile_action(
        &mut self,
        target: crate::ui::Lr2SkinTarget,
        action: crate::ui::SkinProfileAction,
    ) -> bool {
        let uses_settings = target.skin_profile_uses_settings(
            &self.boot.profile_config.skin,
            &self.boot.app_paths,
            &action,
        );
        if uses_settings && !self.skin_profile_settings_editable() {
            let text = Localizer::new(self.boot.profile_config.ui.locale());
            self.show_left_overlay_toast(text.text("toast-skin-profile-select-only"));
            return false;
        }
        if uses_settings {
            self.sync_selected_play_mode();
            // START のパネルで選んだ値は、プレイ開始まで選曲側だけにある。
            let options = self.current_select_play_options();
            let play = &mut self.boot.profile_config.play;
            play.gauge = options.gauge;
            play.gauge_auto_shift = options.gauge_auto_shift;
            play.bottom_shiftable_gauge = options.bottom_shiftable_gauge;
            play.target = target_config_from_option(options.target);
        }
        let before = ProfileSettingsSnapshot::capture(&self.boot.profile_config);
        let switches = action.is_switch();
        let Some(switch) = target.apply_skin_profile_action(
            &mut self.boot.profile_config,
            &self.boot.app_paths,
            action,
        ) else {
            return false;
        };
        self.boot.profile_config.updated_at = now_unix_seconds();
        if switches {
            self.finish_skin_profile_switch(target, &switch);
        }
        if uses_settings {
            self.apply_profile_settings_changes(&before, None);
        }
        if switch.changed != 0 {
            self.invalidate_play_preload();
        }
        if let Some(key) = switch.unusable_ir {
            let ir = &self.boot.profile_config.ir;
            let name = ir
                .providers
                .iter()
                .find(|entry| entry.provider_key.trim() == key)
                .and_then(crate::ir::provider_key::configured_provider_display_name)
                .or((key == "bms-ir").then_some("BMS-IR"))
                .unwrap_or(&key)
                .to_owned();
            let text = Localizer::new(self.boot.profile_config.ui.locale());
            let mut args = FluentArgs::new();
            args.set("ir", name);
            self.show_left_overlay_toast(text.format("toast-skin-profile-ir-unavailable", &args));
        }
        true
    }

    /// 演奏中・開始待ち・IR対戦の選曲中は、判定やゲージをプロファイルで変えない。
    fn skin_profile_settings_editable(&self) -> bool {
        matches!(self.view_state(), AppViewState::Select | AppViewState::ModeSelect)
            && self.play.active_play.is_none()
            && self.play.pending_play_start.is_none()
            && self.play.pending_decide.is_none()
            && self.play.active_course.is_none()
            && !self.select.ir_battle.active
    }

    fn finish_skin_profile_switch(
        &mut self,
        target: crate::ui::Lr2SkinTarget,
        switch: &crate::ui::SkinProfileSwitch,
    ) {
        // ライバルが続く TARGET の一覧では、固定の目標を選ぶとライバルを外す。
        if switch.contents & SKIN_PROFILE_GAUGE != 0
            && self.select_skin_lists_rival_targets()
            && self.target_list_rivals().1.is_some()
            && self.boot.profile_config.play.target != TargetOptionConfig::RivalNext
        {
            self.boot.profile_config.rival.active_rival.clear();
        }
        let snapshot = target.skin_profiles(&self.boot.profile_config.skin, &self.boot.app_paths);
        self.select.last_skin_profile_switch = snapshot.active.map(|index| LastSkinProfileSwitch {
            target,
            index,
            changed: switch.changed,
            ir: if switch.unusable_ir.is_some() {
                SkinProfileIrResult::Unusable
            } else if switch.contents & SKIN_PROFILE_IR != 0 {
                SkinProfileIrResult::Applied
            } else {
                SkinProfileIrResult::NotIncluded
            },
            at: Instant::now(),
        });
    }

    /// 選んでいる行がまとめた行なら、代表を `next` の譜面へ入れ替える。
    /// 選曲の一覧は組み直さず、行だけを差し替える（oraja の難易度切替と同じ動き）。
    /// 代表の難易度が BEGINNER〜INSANE のときは、難易度段階（`select.difficulty_stage`）も更新し、
    /// 一覧のほかのまとめた行も同じ段階の譜面へ表示し直す（oraja の `lr2DifficultyStageAppliesToEveryGroupedSong`）。
    /// 行の位置・数は変わらないので、カーソルは今の曲のまま。
    fn replace_selected_difficulty_variant(
        &mut self,
        next: crate::screens::select_model::SelectChartRow,
    ) {
        let selected = self.select.selected_index;
        if let Some(stage) = difficulty_stage_of(&next) {
            self.boot.profile_config.select.difficulty_stage = stage;
            apply_difficulty_stage_to_groups(&mut self.select.select_items, stage, Some(selected));
        }
        let Some(slot) = self.select.select_items.get_mut(self.select.selected_index) else {
            return;
        };
        *slot = SelectItem::Chart(next);
        self.select.selection_generation = self.select.selection_generation.wrapping_add(1);
        self.sync_selected_play_mode();
        self.reset_selected_replay_slot();
        self.restart_select_bar_timer_without_scroll(Instant::now());
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    /// 難易度のキー・ボタンが、選んでいるまとめた行の難易度切り替えとして働いたか。
    /// まとめていない行や、まとめた行が無い一覧では `false`（従来の難易度フィルター）。
    fn cycle_selected_difficulty_group(&mut self) -> bool {
        let Some(next) = self.selected_chart_row().and_then(cycle_difficulty_variant) else {
            return false;
        };
        self.replace_selected_difficulty_variant(next);
        true
    }

    /// 選曲のSTART / SELECT短押しの「難易度切替」。
    /// まとめた行を選んでいるときは行の難易度を回し、別々表示のときは難易度順で同じ曲の別譜面へ移る。
    pub(super) fn cycle_select_difficulty_by_button(&mut self) {
        if self.select_navigation_pending() {
            return;
        }
        if self.cycle_selected_difficulty_group() {
            return;
        }
        let Some(index) =
            next_difficulty_chart_index(&self.select.select_items, self.select.selected_index)
        else {
            return;
        };
        let rows = select_row_scroll_rows(
            self.select.selected_index,
            index,
            self.select.select_items.len(),
        );
        self.move_selection_with_scroll(SelectMove::Next, rows, self.select_scroll_duration_low());
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    /// 難易度スロット（1..=5）の指定が、選んでいるまとめた行の中の譜面を選ぶ操作として扱われたか。
    /// まとめた行ならスロットに譜面が無くても `true`（同一曲フォルダを開かない）。
    pub(super) fn select_selected_difficulty_group_slot(&mut self, difficulty: u8) -> bool {
        let Some(row) = self.selected_chart_row().filter(|row| row.difficulty_group.is_some())
        else {
            return false;
        };
        if let Some(next) = difficulty_variant_for_code(row, difficulty) {
            self.replace_selected_difficulty_variant(next);
        } else if (1..=5).contains(&difficulty) {
            // 選んでいる行にその難易度が無い（または今の代表）。段階だけ切り替え、全行を表示し直す。
            let selected = self.select.selected_index;
            let skip = (difficulty_stage_of(row) == Some(difficulty)).then_some(selected);
            self.boot.profile_config.select.difficulty_stage = difficulty;
            if apply_difficulty_stage_to_groups(&mut self.select.select_items, difficulty, skip) {
                self.select.selection_generation = self.select.selection_generation.wrapping_add(1);
                self.sync_selected_play_mode();
                self.reset_selected_replay_slot();
                self.restart_select_bar_timer_without_scroll(Instant::now());
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            }
        }
        true
    }

    fn select_sibling_difficulty(&mut self, difficulty: u8) {
        if self.select_selected_difficulty_group_slot(difficulty) {
            return;
        }
        let Some(chart) = self.selected_chart_row().and_then(|row| row.chart.as_ref()) else {
            return;
        };
        if difficulty_code(&chart.difficulty_name) == difficulty {
            return;
        }
        let (folder, mode) = (&chart.folder_path, &chart.mode);
        if let Some(index) =
            sibling_chart_index(&self.select.select_items, folder, mode, difficulty)
        {
            let rows = select_row_scroll_rows(
                self.select.selected_index,
                index,
                self.select.select_items.len(),
            );
            self.move_selection_with_scroll(
                SelectMove::Next,
                rows,
                self.select_scroll_duration_low(),
            );
        } else {
            let (path, mode) = (same_folder_path(folder), mode.clone());
            self.change_select_list(SelectListAction::EnterDifficulty { path, mode, difficulty });
        }
    }

    pub(super) fn execute_select_skin_event(&mut self, event_id: i32, arg: i32) {
        // Lua custom events can request play without a fresh key or pointer event.
        if self.select_navigation_pending()
            || self.ui.egui.as_ref().is_some_and(EguiLayer::import_deletion_blocks_input)
        {
            return;
        }
        // A Lua `act` function runs in the skin's runtime VM on its next frame.
        if self.renderer.queue_skin_lua_act(SkinRuntimeScene::Select, event_id, arg, 0) {
            return;
        }
        if bmz_render::skin::is_detail_options_event(event_id) {
            self.execute_detail_options_event(event_id, arg);
            return;
        }
        if (bmz_render::skin::LR2_BUTTON_BASE..=bmz_render::skin::LR2_BUTTON_LAST)
            .contains(&event_id)
        {
            self.execute_lr2_select_button(event_id - bmz_render::skin::LR2_BUTTON_BASE, arg);
            return;
        }
        match event_id {
            bmz_render::skin::SKIN_EVENT_BMZ_SKIN_PROFILE => {
                if self.cycle_select_skin_profile(arg) {
                    self.play_system_sound(crate::system_sound::SoundType::OptionChange);
                }
            }
            20..=29 => {
                bmz_render::skin::mixer::click(
                    &mut self.boot.profile_config.audio_mix.mixer,
                    event_id,
                    arg,
                );
                self.apply_skin_mixer_change();
            }
            1..=7 if !self.detail_options_enabled() => {
                self.execute_lr2_select_button(event_id, arg);
            }
            56 if self.owned_key_filter_active() => {
                self.execute_lr2_select_button(event_id, arg);
            }
            71 if self.owned_key_filter_active() => {
                let ghost = &mut self.boot.profile_config.play.ghost_display;
                *ghost = cycle_u8((*ghost).min(3), 4, arg >= 0);
                self.boot.profile_config.updated_at = now_unix_seconds();
                self.invalidate_play_preload();
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            }
            73 if self.owned_key_filter_active() => {
                use crate::config::profile_config::BgaExpandConfig;
                let expand = &mut self.boot.profile_config.play.bga_expand;
                *expand = if *expand == BgaExpandConfig::Full {
                    BgaExpandConfig::KeepAspect
                } else {
                    BgaExpandConfig::Full
                };
                self.boot.profile_config.updated_at = now_unix_seconds();
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            }
            92..=96 if self.owned_key_filter_active() => {
                self.select_sibling_difficulty((event_id - 91) as u8);
            }
            // beatoraja EventFactory: difficulty / skin config / documents.
            10 => self.cycle_select_difficulty_filter(arg),
            14 => self.open_skin_settings_from_select(),
            17 => self.open_selected_chart_documents(),
            SKIN_EVENT_IR_SCOPE_GLOBAL => {
                self.select_select_ir_scope(
                    crate::screens::select_ir::SelectIrRankingScope::Global,
                );
            }
            SKIN_EVENT_IR_SCOPE_RIVAL => {
                self.select_select_ir_scope(
                    crate::screens::select_ir::SelectIrRankingScope::SelfAndRivals,
                );
            }
            SKIN_EVENT_IR_SCOPE_TOGGLE => {
                self.toggle_select_ir_scope();
            }
            SKIN_EVENT_DAILY_STATISTICS_RESET => self.reset_daily_statistics(),
            SKIN_EVENT_SELECT_SESSION_MODE => self.cycle_select_session_mode(arg),
            // beatoraja EventFactory: open key configuration.
            13 => self.open_key_config_from_select(),
            // beatoraja EventFactory: play / autoplay / practice.
            15 => {
                // In an arena room `enter_or_play_selected` says why nothing starts: the
                // session mode is left as it is.
                if !self.arena_blocks_ordinary_play()
                    && (!self.owned_key_filter_active() || !self.select.session_mode.is_battle())
                {
                    self.set_session_mode(SessionMode::Normal);
                }
                self.enter_or_play_selected();
            }
            16 | 315 if self.arena_blocks_ordinary_play() => {
                self.arena_refuses_ordinary_play();
            }
            16 => {
                self.set_session_mode(SessionMode::Autoplay);
                self.enter_or_play_selected();
            }
            315 => {
                self.set_session_mode(SessionMode::Practice);
                self.enter_or_play_selected();
            }
            // beatoraja event 19 starts the currently selected replay slot.
            19 => {
                if !self.start_selected_replay_slot() {
                    tracing::info!("select skin replay click ignored; no replay is selected");
                }
            }
            316..=318 => {
                let slot = (event_id - 315) as u8;
                if !self.start_replay_for_selected(slot) {
                    tracing::info!(slot, "select skin replay click ignored; slot is empty");
                }
            }
            11 => self.cycle_select_mode_filter(arg),
            12 => self.cycle_select_sort(arg),
            40 => self.cycle_select_gauge(arg),
            42 => self.cycle_select_arrange(arg),
            43 => self.cycle_select_arrange_2p(arg),
            54 => self.cycle_select_double_option(arg),
            55 => self.cycle_select_hs_fix(arg),
            57 => self.adjust_select_hispeed(arg),
            59 => self.adjust_select_note_display_duration(arg),
            72 => self.cycle_select_bga(arg),
            73 => self.cycle_select_bga_expand(arg),
            74 => {
                if self.adjust_visual_offset_ms(if arg >= 0 { 1 } else { -1 }) {
                    self.play_system_sound(crate::system_sound::SoundType::OptionChange);
                }
            }
            75 => {
                self.toggle_visual_offset_auto_adjust();
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            }
            77 => self.cycle_select_target(arg),
            79 => self.cycle_active_rival(arg),
            78 => self.cycle_select_gauge_auto_shift(arg),
            80 | 82 => {
                self.try_skin_display_event(event_id);
            }
            89 => self.toggle_favorite_song_selected(),
            90 => self.toggle_favorite_chart_selected(),
            210 => self.open_primary_ir_for_selected(),
            211 => self.reload_from_select_context(),
            212 => self.open_selected_chart_folder(),
            213 => self.open_selected_chart_download_sites(),
            341 => self.cycle_select_bottom_shiftable_gauge(arg),
            340 => self.cycle_select_judge_algorithm(arg),
            308 => self.cycle_select_ln_mode(arg),
            309 => self.cycle_select_difficulty_filter(arg),
            260..=266 => self.adjust_random_mix_skin_option(event_id, arg),
            301..=307 => {
                if self.boot.profile_config.play.assist.toggle_beatoraja_button(event_id) {
                    self.finish_global_assist_event();
                }
            }
            312 => {
                // BMZ only exposes beatoraja's default sorter set for now.
                self.cycle_select_sort(arg);
            }
            321..=324 => self.cycle_replay_slot_rule(event_id, arg),
            330 => {
                if !self.begin_selected_play_mode_edit() {
                    return;
                }
                self.boot.profile_config.play.lane_effect =
                    toggled_select_sudden(self.boot.profile_config.play.lane_effect);
                self.finish_selected_play_mode_edit();
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            }
            331 => {
                if !self.begin_selected_play_mode_edit() {
                    return;
                }
                self.boot.profile_config.lane.lift_enabled =
                    !self.boot.profile_config.lane.lift_enabled;
                self.finish_selected_play_mode_edit();
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            }
            332 => {
                if !self.begin_selected_play_mode_edit() {
                    return;
                }
                self.boot.profile_config.play.lane_effect =
                    toggled_select_hidden(self.boot.profile_config.play.lane_effect);
                self.finish_selected_play_mode_edit();
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            }
            342 => {
                if !self.begin_selected_play_mode_edit() {
                    return;
                }
                self.boot.profile_config.lane.hispeed_auto_adjust =
                    !self.boot.profile_config.lane.hispeed_auto_adjust;
                self.finish_selected_play_mode_edit();
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            }
            344 => self.cycle_chart_replication_mode(arg),
            343 => {
                self.boot.profile_config.play.guide_se = !self.boot.profile_config.play.guide_se;
                self.boot.profile_config.updated_at = now_unix_seconds();
                self.invalidate_play_preload();
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            }
            350 => self.cycle_extra_note_depth(arg),
            351 => self.cycle_assist_mine_mode(arg),
            352 => self.cycle_assist_scroll_mode(arg),
            353 => self.cycle_assist_long_note_mode(arg),
            355 => self.cycle_key_mode_convert(arg),
            356 => self.toggle_double_mirror_scratch(),
            360 => self.cycle_seven_to_nine_pattern(arg),
            361 => self.cycle_seven_to_nine_type(arg),
            400 => self.toggle_select_constant(),
            _ => {
                tracing::debug!(event_id, arg, "unsupported select skin event");
            }
        }
    }

    pub(super) fn reset_daily_statistics(&mut self) {
        match self.boot.score_db.reset_daily_statistics(now_unix_seconds()) {
            Ok(()) => {
                self.refresh_player_stats_snapshot();
                self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            }
            Err(error) => tracing::warn!(%error, "failed to reset daily statistics"),
        }
    }

    pub(super) fn cycle_select_mode_filter(&mut self, arg: i32) {
        if self.owned_key_filter_active() {
            self.change_select_list(SelectListAction::CycleOwnedKeys(arg >= 0));
            return;
        }
        self.select.selection_generation = self.select.selection_generation.wrapping_add(1);
        self.select.select_mode_filter = if arg >= 0 {
            self.select.select_mode_filter.next()
        } else {
            self.select.select_mode_filter.previous()
        };
        // reload_select_items 内で beatoraja 準拠の自動送りと profile config への
        // 永続化（退出 / プレイ後の save_current_play_options 用）を行う。
        let previous_len = self.select.select_items.len();
        self.reload_select_items();
        tracing::info!(
            mode = self.select.select_mode_filter.as_str(),
            previous_len,
            current_len = self.select.select_items.len(),
            "select mode filter changed"
        );
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_select_difficulty_filter(&mut self, arg: i32) {
        // 難易度表示が「まとめる」で、まとめた行を選んでいるときは、その行の難易度を切り替える。
        if self.cycle_selected_difficulty_group() {
            return;
        }
        self.select.selection_generation = self.select.selection_generation.wrapping_add(1);
        self.select.select_difficulty_filter = if arg >= 0 {
            self.select.select_difficulty_filter.next()
        } else {
            self.select.select_difficulty_filter.previous()
        };
        self.boot.profile_config.select.difficulty_filter =
            self.select.select_difficulty_filter.as_str().to_string();
        self.reload_select_items_for_difficulty_filter();
        tracing::info!(
            difficulty = self.select.select_difficulty_filter.as_str(),
            "select difficulty filter changed"
        );
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_select_gauge(&mut self, arg: i32) {
        self.select.gauge_option = cycle_gauge_option_with_direction(self.select.gauge_option, arg);
        tracing::info!(gauge = ?self.select.gauge_option, "gauge option changed");
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_select_arrange(&mut self, arg: i32) {
        self.select.arrange_option =
            cycle_arrange_option_with_direction(self.select.arrange_option, arg);
        tracing::info!(arrange = self.select.arrange_option.as_str(), "arrange option changed");
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_select_arrange_2p(&mut self, arg: i32) {
        self.select.arrange_option_2p =
            cycle_arrange_option_with_direction(self.select.arrange_option_2p, arg);
        tracing::info!(arrange_2p = self.select.arrange_option_2p.as_str(), "2P arrange changed");
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_select_double_option(&mut self, arg: i32) {
        self.boot.profile_config.play.double_mirror_auto_scratch =
            self.select_conversion_buttons().auto_scratch;
        self.select.double_option =
            cycle_double_option_with_direction(self.select.double_option, arg);
        if matches!(
            self.select.double_option,
            DoubleOption::Battle | DoubleOption::BattleAutoScratch
        ) && self.boot.profile_config.play.key_mode_conversion != KeyModeConversionConfig::Off
        {
            self.boot.profile_config.play.key_mode_conversion = KeyModeConversionConfig::Off;
            self.boot.profile_config.updated_at = now_unix_seconds();
            self.invalidate_play_preload();
            self.play.play_media_cache = None;
        }
        tracing::info!(double_option = self.select.double_option.as_str(), "double option changed");
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn select_conversion_buttons(&self) -> bmz_render::snapshot::SkinConversionButtons {
        conversion_buttons_for_profile(&self.boot.profile_config, self.select.double_option)
    }

    fn cycle_key_mode_convert(&mut self, arg: i32) {
        let buttons = self.select_conversion_buttons();
        // Local two-player battle is not one of BMZ's DP options.
        let next = cycle_u8(buttons.index, 3, arg >= 0);
        let auto = buttons.auto_scratch;
        self.boot.profile_config.play.double_mirror_auto_scratch = auto;
        if next != 0 && self.select.session_mode.is_battle() {
            self.set_session_mode(SessionMode::Normal);
        }
        self.boot.profile_config.play.key_mode_conversion = if next == 1 {
            KeyModeConversionConfig::SevenToNine
        } else {
            KeyModeConversionConfig::Off
        };
        if next == 2 {
            self.select.double_option = DoubleOption::Battle.with_auto_scratch(auto);
        } else if self.select.double_option.is_battle() {
            self.select.double_option = DoubleOption::Off;
        }
        self.finish_skin_conversion_change();
    }

    fn toggle_double_mirror_scratch(&mut self) {
        let auto = !self.select_conversion_buttons().auto_scratch;
        self.boot.profile_config.play.double_mirror_auto_scratch = auto;
        self.select.double_option = self.select.double_option.with_auto_scratch(auto);
        self.finish_skin_conversion_change();
    }

    fn finish_skin_conversion_change(&mut self) {
        self.boot.profile_config.play.double_option =
            double_config_from_option(self.select.double_option);
        self.boot.profile_config.updated_at = now_unix_seconds();
        self.invalidate_play_preload();
        self.play.play_media_cache = None;
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_seven_to_nine_pattern(&mut self, arg: i32) {
        let buttons = self.select_conversion_buttons();
        let current = buttons.pattern;
        let next = if arg >= 0 {
            (current + 1) % 7
        } else if current == 0 {
            6
        } else {
            current - 1
        };
        self.boot.profile_config.play.double_mirror_auto_scratch = buttons.auto_scratch;
        if next == 0 {
            self.boot.profile_config.play.key_mode_conversion = KeyModeConversionConfig::Off;
        } else if let Ok(pattern) = SevenToNinePattern::try_from(next) {
            self.boot.profile_config.play.key_mode_conversion =
                KeyModeConversionConfig::SevenToNine;
            self.boot.profile_config.play.seven_to_nine_pattern = pattern;
            self.select.double_option = DoubleOption::Off;
        }
        self.finish_skin_conversion_change();
    }

    pub(super) fn cycle_seven_to_nine_type(&mut self, arg: i32) {
        self.boot.profile_config.play.seven_to_nine_type =
            self.boot.profile_config.play.seven_to_nine_type.next(arg >= 0);
        self.finish_skin_conversion_change();
    }

    pub(super) fn cycle_select_hs_fix(&mut self, arg: i32) {
        if !self.begin_selected_play_mode_edit() {
            return;
        }
        self.select.hs_fix_option =
            cycle_hs_fix_option_with_direction(self.select.hs_fix_option, arg);
        self.boot.profile_config.play.hs_fix = hs_fix_config_from_option(self.select.hs_fix_option);
        self.finish_selected_play_mode_edit();
        tracing::info!(hs_fix = self.select.hs_fix_option.as_str(), "HS-FIX option changed");
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_select_bga(&mut self, arg: i32) {
        self.boot.profile_config.play.bga =
            cycle_bga_option_with_direction(self.boot.profile_config.play.bga, arg);
        tracing::info!(
            bga = bga_mode_as_str(self.boot.profile_config.play.bga),
            "bga option changed"
        );
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_select_bga_expand(&mut self, arg: i32) {
        self.boot.profile_config.play.bga_expand =
            cycle_bga_expand_with_direction(self.boot.profile_config.play.bga_expand, arg);
        tracing::info!(
            bga_expand = ?self.boot.profile_config.play.bga_expand,
            "bga expand changed"
        );
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_select_target(&mut self, arg: i32) {
        let cycle = if arg >= 0 { TargetCycle::Next } else { TargetCycle::Previous };
        self.apply_target_option_cycle(cycle);
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_active_rival(&mut self, arg: i32) {
        let Some(next) =
            crate::screens::select_ir::next_select_rival_id(&self.boot.profile_config, arg >= 0)
        else {
            return;
        };

        let current = std::mem::replace(&mut self.boot.profile_config.rival.active_rival, next);
        let previous_updated_at = self.boot.profile_config.updated_at;
        self.boot.profile_config.updated_at = now_unix_seconds();
        if let Err(error) = self.save_profile_config_now() {
            self.boot.profile_config.rival.active_rival = current;
            self.boot.profile_config.updated_at = previous_updated_at;
            tracing::error!(%error, "failed to save active rival");
            return;
        }
        let target = crate::screens::select_ir::SelectRivalFetchTarget::from_profile(
            &self.boot.profile_config,
        );
        self.select.select_ir.update_rival(target, &self.boot.profile_paths.root_dir);
        self.update_local_rival();
        tracing::info!(
            rival = %self.boot.profile_config.rival.active_rival,
            "active rival changed"
        );
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_chart_replication_mode(&mut self, arg: i32) {
        let previous = self.boot.profile_config.rival.chart_replication_mode;
        self.boot.profile_config.rival.chart_replication_mode = previous.cycle(arg >= 0);
        self.boot.profile_config.updated_at = now_unix_seconds();
        if let Err(error) = self.save_profile_config_now() {
            self.boot.profile_config.rival.chart_replication_mode = previous;
            tracing::error!(%error, "failed to save chart replication mode");
            return;
        }
        tracing::info!(
            mode = self.boot.profile_config.rival.chart_replication_mode.as_str(),
            "chart replication mode changed"
        );
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_select_gauge_auto_shift(&mut self, arg: i32) {
        self.select.gauge_auto_shift_option =
            cycle_gauge_auto_shift_option_with_direction(self.select.gauge_auto_shift_option, arg);
        self.boot.profile_config.play.gauge_auto_shift = self.select.gauge_auto_shift_option;
        self.finish_selected_play_mode_edit();
        tracing::info!(
            gauge_auto_shift = gauge_auto_shift_as_str(self.select.gauge_auto_shift_option),
            "gauge auto shift changed"
        );
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_select_bottom_shiftable_gauge(&mut self, arg: i32) {
        self.boot.profile_config.play.bottom_shiftable_gauge =
            self.select.bottom_shiftable_gauge_option;
        self.adjust_detail_setting(
            crate::select_detail_options::DetailOptionDef::for_setting(
                SettingsEntryId::BottomShiftableGauge,
            )
            .expect("catalog setting"),
            if arg >= 0 { 1 } else { -1 },
        );
    }

    pub(super) fn cycle_select_judge_algorithm(&mut self, arg: i32) {
        if !settings_entry_editable(&self.boot.profile_config, SettingsEntryId::JudgeAlgorithm) {
            return;
        }
        self.boot.profile_config.judge.judge_algorithm = cycle_judge_algorithm_with_direction(
            self.boot.profile_config.judge.judge_algorithm,
            arg,
        );
        self.boot.profile_config.sync_active_play_mode();
        self.boot.profile_config.updated_at = now_unix_seconds();
        self.sync_realtime_profile_settings();
        self.invalidate_play_preload();
        tracing::info!(
            judge_algorithm = self.boot.profile_config.judge.judge_algorithm.beatoraja_name(),
            "judge algorithm changed"
        );
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_select_sort(&mut self, arg: i32) {
        self.select.select_sort = if arg >= 0 {
            self.select.select_sort.next()
        } else {
            self.select.select_sort.previous()
        };
        // 退出 / プレイ後の save_current_play_options で永続化されるよう、
        // profile config をメモリ上で先に更新しておく。
        self.boot.profile_config.select.sort = self.select.select_sort.as_str().to_string();
        self.reload_select_items();
        tracing::info!(sort = self.select.select_sort.as_str(), "select sort changed");
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_select_ln_mode(&mut self, arg: i32) {
        self.adjust_detail_setting(
            crate::select_detail_options::DetailOptionDef::for_setting(
                SettingsEntryId::LnModePolicy,
            )
            .expect("LN MODE catalog entry"),
            if arg >= 0 { 1 } else { -1 },
        );
        tracing::info!(
            ln_mode = self.boot.profile_config.play.ln_mode_policy.display_label(),
            "select LN mode policy changed"
        );
    }

    pub(super) fn cycle_replay_slot_rule(&mut self, event_id: i32, arg: i32) {
        let slot = (event_id - 321) as usize;
        if slot >= 4 {
            return;
        }
        let rule = &mut self.boot.profile_config.replay.slot_rules[slot];
        let next = rule.cycle(arg >= 0);
        if next == *rule {
            return;
        }
        *rule = next;
        tracing::info!(slot, ?next, "select replay autosave rule changed");
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn adjust_select_hispeed(&mut self, arg: i32) {
        if !self.begin_selected_play_mode_edit() {
            return;
        }
        let mode = match self.boot.profile_config.lane.floating_policy {
            FloatingPolicyConfig::Disabled => {
                base_hispeed_mode_from_config(self.boot.profile_config.lane.base_hispeed)
            }
            FloatingPolicyConfig::Locked => HispeedMode::Floating,
            FloatingPolicyConfig::Toggle if self.select.hs_fix_option != HsFixOption::Off => {
                HispeedMode::Floating
            }
            FloatingPolicyConfig::Toggle => {
                base_hispeed_mode_from_config(self.boot.profile_config.lane.base_hispeed)
            }
        };
        let change = if arg >= 0 { HispeedChange::Up } else { HispeedChange::Down };
        if mode == HispeedMode::Normal {
            let current = self.boot.profile_config.lane.normal_hispeed_level;
            let next = adjusted_normal_hispeed_level(current, change);
            if next == current {
                return;
            }
            self.boot.profile_config.lane.normal_hispeed_level = next;
            self.finish_selected_play_mode_edit();
            self.sync_realtime_profile_settings();
            self.play_system_sound(crate::system_sound::SoundType::OptionChange);
            return;
        }
        let step = hispeed_step_for_profile(&self.boot.profile_config, mode);
        let current = self.boot.profile_config.lane.hispeed;
        let next = adjusted_hispeed(current, change, step);
        if next == current {
            return;
        }
        self.boot.profile_config.lane.hispeed = next;
        self.finish_selected_play_mode_edit();
        self.sync_realtime_profile_settings();
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn adjust_select_note_display_duration(&mut self, arg: i32) {
        if !self.begin_selected_play_mode_edit() {
            return;
        }
        if self.boot.profile_config.lane.floating_policy == FloatingPolicyConfig::Disabled {
            return;
        }
        let current = self.boot.profile_config.lane.target_green_number;
        let next = crate::config::play::adjust_green_number_by_duration_ms(
            current,
            if arg >= 0 { 1 } else { -1 },
        );
        if next == current {
            return;
        }
        self.boot.profile_config.lane.target_green_number = next;
        self.finish_selected_play_mode_edit();
        self.sync_realtime_profile_settings();
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn cycle_extra_note_depth(&mut self, arg: i32) {
        let current = self.boot.profile_config.play.assist.extra_note_depth.min(3);
        self.boot.profile_config.play.assist.extra_note_depth = cycle_u8(current, 4, arg >= 0);
        self.finish_global_assist_event();
    }

    pub(super) fn cycle_assist_mine_mode(&mut self, arg: i32) {
        use crate::config::profile_config::AssistMineMode::*;
        let values = [Off, Remove, AddRandom, AddNear, AddBlank];
        self.boot.profile_config.play.assist.mine_mode =
            cycle_copy(values, self.boot.profile_config.play.assist.mine_mode, arg >= 0);
        self.finish_global_assist_event();
    }

    pub(super) fn cycle_assist_scroll_mode(&mut self, arg: i32) {
        use crate::config::profile_config::AssistScrollMode::*;
        let values = [Off, Remove, Add];
        self.boot.profile_config.play.assist.scroll_mode =
            cycle_copy(values, self.boot.profile_config.play.assist.scroll_mode, arg >= 0);
        self.finish_global_assist_event();
    }

    pub(super) fn cycle_assist_long_note_mode(&mut self, arg: i32) {
        use crate::config::profile_config::AssistLongNoteMode::*;
        let values = [Off, Remove, AddLn, AddCn, AddHcn, AddAll];
        self.boot.profile_config.play.assist.long_note_mode =
            cycle_copy(values, self.boot.profile_config.play.assist.long_note_mode, arg >= 0);
        self.finish_global_assist_event();
    }

    fn finish_global_assist_event(&mut self) {
        self.boot.profile_config.updated_at = now_unix_seconds();
        self.invalidate_play_preload();
        self.play.play_media_cache = None;
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }

    pub(super) fn toggle_select_constant(&mut self) {
        if !self.begin_selected_play_mode_edit() {
            return;
        }
        self.boot.profile_config.lane.constant_enabled =
            !self.boot.profile_config.lane.constant_enabled;
        self.finish_selected_play_mode_edit();
        self.sync_realtime_profile_settings();
        self.play_system_sound(crate::system_sound::SoundType::OptionChange);
    }
}

fn cycle_u8(current: u8, count: u8, forward: bool) -> u8 {
    if forward { (current + 1) % count } else { (current + count - 1) % count }
}

fn cycle_copy<T: Copy + PartialEq, const N: usize>(values: [T; N], current: T, forward: bool) -> T {
    let index = values.iter().position(|value| *value == current).unwrap_or(0);
    let next = if forward { (index + 1) % N } else { (index + N - 1) % N };
    values[next]
}
