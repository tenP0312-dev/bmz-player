//! プレイの退場の後に足すリザルト画面。
//!
//! 画面の組み立ては本体のリザルトと共有する（`app/result_scene.rs`）。記録の読み書き・IR は行わない。

use super::*;
use crate::{
    app::{self, ResultSceneState},
    cli::{ExportResultValues, VideoExportOptions},
    screens::{play_finish::FinishSessionSnapshot, result_model::ResultSummary},
    select_options::{ResolvedTarget, TargetOption},
    skin_audio::SkinAudioRuntime,
    system_sound::SoundSetCatalog,
    system_sound_manager::SystemSoundManager,
};
use bmz_audio::{command::AudioEngineHandle, engine::AudioEngine};
use bmz_render::{
    renderer::SkinRuntimeScene,
    scene::{ResultLaneScore, ResultPlayIr, ResultSnapshot},
    skin::SkinLuaEffect,
};

/// 終わりの暗転と音のフェードの最短時間。
const MIN_FADE_US: i64 = 500_000;
/// スキンが自分で退場を描くときに、最後に重ねる黒の長さ。
const SKIN_EXIT_FADE_US: i64 = 250_000;

/// リザルトを足すときの長さ。指定が無ければ、リプレイの出力だけに足す。
pub(super) fn duration_us(options: &VideoExportOptions) -> Option<i64> {
    options
        .result
        .unwrap_or(options.replay_slot.is_some())
        .then(|| i64::from(options.result_seconds) * 1_000_000)
}

/// 終わりの暗転を始める時刻と長さ。長さはスキンの `fadeout` に合わせ、画面の半分までにする。
fn fade_window(duration_us: i64, skin_fadeout_ms: i32) -> (i64, i64) {
    let fade = (i64::from(skin_fadeout_ms) * 1000).max(MIN_FADE_US).min(duration_us / 2);
    (duration_us - fade, fade)
}

/// 重ねる黒を始める時刻と長さ。スキンが timer 2 の退場を持つときは、それを隠さないように
/// 最後だけにする。
fn picture_fade_window(duration_us: i64, fade_us: i64, skin_exit_animation_ms: i32) -> (i64, i64) {
    let fade = if skin_exit_animation_ms > 0 { fade_us.min(SKIN_EXIT_FADE_US) } else { fade_us };
    (duration_us - fade, fade)
}

/// `time_us` のフレームに重ねる黒の濃さ。最後のフレームは真っ黒になる。
fn fade_alpha(time_us: i64, fade_start_us: i64, fade_us: i64, frame_us: i64) -> f32 {
    ((time_us - fade_start_us) as f32 / (fade_us - frame_us).max(1) as f32).clamp(0.0, 1.0)
}

/// 自己ベストとの比較を、実際のリザルトの値にする。渡されていなければ、記録を読まずに
/// 決まる目標だけを残し、ほかは「データなし」のままにする。
fn apply_comparison(
    summary: &mut ResultSummary,
    values: Option<&ExportResultValues>,
    target: TargetOption,
    fallback: Option<&ResolvedTarget>,
) {
    let Some(values) = values else {
        // NEXT RANK は自己ベストから決まるため、名前だけを出す。
        if target == TargetOption::RankNext {
            summary.target = target;
            summary.effective_target_name = ResolvedTarget::prepared_chart_name(None, target);
            summary.target_ex_score = None;
            return;
        }
        let resolved = ResolvedTarget::for_prepared_chart(fallback, target, summary.total_notes);
        summary.target = target;
        summary.effective_target_name =
            resolved.as_ref().map(|resolved| resolved.display_name().to_owned());
        summary.target_ex_score =
            resolved.filter(ResolvedTarget::has_adopted_score).map(|resolved| resolved.ex_score);
        return;
    };
    values.apply_to(summary);
}

impl ExportResultValues {
    /// 本体のリザルトに出ている値を、動画出力へ渡す形にする。
    pub(crate) fn from_summary(summary: &ResultSummary, score_save_enabled: bool) -> Self {
        Self {
            score_save_enabled,
            last_played_at: summary.last_played_at,
            replay_slots: summary.replay_slots,
            saved_replay_slots: summary.saved_replay_slots,
            target: summary.target,
            effective_target_name: summary.effective_target_name.clone(),
            target_ex_score: summary.target_ex_score,
            target_max_combo: summary.target_max_combo,
            target_bp: summary.target_bp,
            target_clear_type: summary.target_clear_type,
            best_ex_score: summary.best_ex_score,
            best_clear_type: summary.best_clear_type,
            best_max_combo: summary.best_max_combo,
            best_bp: summary.best_bp,
            previous_best_ex_score: summary.previous_best_ex_score,
            previous_best_clear_type: summary.previous_best_clear_type,
            previous_best_max_combo: summary.previous_best_max_combo,
            previous_best_bp: summary.previous_best_bp,
            best_score_options: summary
                .skin_attempt
                .best_score_options
                .map(|options| [options.arrange_1p, options.arrange_2p, options.double_option]),
        }
    }

    fn apply_to(&self, summary: &mut ResultSummary) {
        summary.last_played_at = self.last_played_at;
        summary.replay_slots = self.replay_slots;
        summary.saved_replay_slots = self.saved_replay_slots;
        summary.target = self.target;
        summary.effective_target_name.clone_from(&self.effective_target_name);
        summary.target_ex_score = self.target_ex_score;
        summary.target_max_combo = self.target_max_combo;
        summary.target_bp = self.target_bp;
        summary.target_clear_type = self.target_clear_type;
        summary.best_ex_score = self.best_ex_score;
        summary.best_clear_type = self.best_clear_type;
        summary.best_max_combo = self.best_max_combo;
        summary.best_bp = self.best_bp;
        summary.previous_best_ex_score = self.previous_best_ex_score;
        summary.previous_best_clear_type = self.previous_best_clear_type;
        summary.previous_best_max_combo = self.previous_best_max_combo;
        summary.previous_best_bp = self.previous_best_bp;
        summary.skin_attempt.best_score_options =
            self.best_score_options.map(|[arrange_1p, arrange_2p, double_option]| {
                bmz_render::snapshot::SkinBestScoreOptions { arrange_1p, arrange_2p, double_option }
            });
    }
}

struct Loaded {
    summary: ResultSummary,
    lane_scores: [Option<ResultLaneScore>; bmz_core::lane::LANE_COUNT],
    score_save_enabled: bool,
    autoplay: bool,
    rule_mode: bmz_gameplay::rule::RuleMode,
}

pub(super) struct ResultStage {
    result: Loaded,
    duration_us: i64,
    audio: AudioEngineHandle,
    system_sounds: SystemSoundManager,
    skin_audio: SkinAudioRuntime,
    videos: media::SkinVideos,
    pub(super) skin_path: PathBuf,
    fade_start_us: i64,
    fade_us: i64,
    result_panel: i32,
    stagefile_size: Option<bmz_render::skin::SkinImageSize>,
}

pub(super) struct LoadRequest<'a> {
    pub options: &'a VideoExportOptions,
    pub duration_us: i64,
    pub paths: &'a AppPaths,
    pub manifest: bmz_render::skin::SkinManifest,
    pub stagefile_size: Option<bmz_render::skin::SkinImageSize>,
}

impl ResultStage {
    /// プレイを終えた時点の状態から、リザルトの値・スキン・音を読み込む。
    pub(super) fn load(
        simulation: &simulation::Simulation,
        renderer: &mut Renderer,
        request: LoadRequest<'_>,
    ) -> Result<Self> {
        let LoadRequest { options, duration_us, paths, manifest, stagefile_size } = request;
        let prepared = &simulation.prepared;
        let play = &prepared.play;
        let session = &play.session;
        let finished = FinishSessionSnapshot::from_session(
            session,
            play.source_ln_profile,
            &play.applied_arrange,
        );
        let mut summary = finished.summary(&Default::default(), &play.applied_arrange);
        let lanes = finished.lane_details(&play.applied_arrange);
        if let Some(graph) = &simulation.result_graph {
            summary.graph = Arc::new(graph.snapshot_for_session(session));
        }
        let values = options.result_values.as_deref();
        apply_comparison(&mut summary, values, play.target_option, play.resolved_target.as_ref());
        let result = Loaded {
            lane_scores: lanes.skin_scores(),
            score_save_enabled: values.is_some_and(|values| values.score_save_enabled),
            autoplay: session.autoplay.as_ref().is_some_and(|auto| auto.is_full()),
            // プラグインの記録の区分は、内蔵ルールの設定によらず一定。
            rule_mode: if options.judge_plugin.is_some() {
                bmz_gameplay::rule::RuleMode::Beatoraja
            } else {
                play.score_key.rule_mode
            },
            summary,
        };

        let profile = &prepared.profile;
        let configured = profile.skin.result.trim();
        let skin_path = if configured.is_empty() {
            crate::skin_loader::default_skin_document_path_from_paths(
                paths,
                crate::skin_loader::SkinKind::Result,
            )
        } else {
            paths.resolve_path_ref(configured)?
        };
        ensure!(
            crate::skin_loader::is_decodable_skin_path(&skin_path),
            "not a supported result skin file: {}",
            skin_path.display()
        );
        let mut runtime_state = app::offline_result_skin_load_state(app::OfflineResultSkin {
            summary: &result.summary,
            profile,
            table_texts: &prepared.table_texts,
            autoplay: result.autoplay,
            score_save_enabled: result.score_save_enabled,
            lane_scores: result.lane_scores,
            rule_mode: result.rule_mode,
            freq_semitones: play.applied_arrange.freq_semitones,
            course: None,
        });
        runtime_state.screen_size = renderer.render_target_size();
        let context = paths.skin_path_context(&profile.skin, &skin_path)?;
        let library_roots = context.policy().root_paths();
        let mut decoded = crate::skin_loader::decode_beatoraja_skin_request(
            crate::skin_loader::BeatorajaSkinDecodeRequest {
                pinned_sources: None,
                skin_path: context.entry_file(),
                kind: crate::skin_loader::SkinKind::Result,
                options: &profile.skin.result_options,
                files: &profile.skin.result_files,
                runtime_state: &runtime_state,
                library_roots: &library_roots,
                document_cache: None,
                source_cache: None,
                texture_cache: None,
                font_cache: None,
                installed_fonts: None,
            },
        )?;
        let videos = media::SkinVideos::load(&decoded)?;
        let audio = AudioEngineHandle::new(AudioEngine::new(48_000));
        let skin_audio = SkinAudioRuntime::install(
            audio.clone(),
            &decoded.document,
            std::mem::take(&mut decoded.audio_assets),
        )
        .decode_inline();
        crate::skin_loader::install_decoded_skin(renderer, decoded, manifest)?;
        renderer.reset_result_skin_runtime();
        let system_sounds = SystemSoundManager::new(
            audio.clone(),
            &SoundSetCatalog::scan_profile(paths, &profile.system_sound).select_first(),
            profile.audio_mix.normalize_system_bgm_volume,
            None,
        );
        let (fade_start_us, fade_us) = fade_window(duration_us, renderer.result_skin_fadeout_ms());
        let result_panel = app::initial_result_panel(renderer.result_skin_document(), false);
        Ok(Self {
            result,
            duration_us,
            audio,
            system_sounds,
            skin_audio,
            videos,
            skin_path,
            fade_start_us,
            fade_us,
            result_panel,
            stagefile_size,
        })
    }

    fn volumes(mix: &crate::config::profile_config::AudioMixConfig) -> (f32, f32) {
        (
            app::system_sound_volume_from_mix(mix, true),
            app::system_sound_volume_from_mix(mix, false),
        )
    }

    fn snapshot(
        &self,
        simulation: &simulation::Simulation,
        time_us: i64,
        scene_us: i64,
        fps: u32,
    ) -> ResultSnapshot {
        let prepared = &simulation.prepared;
        let profile = &prepared.profile;
        let summary = &self.result.summary;
        let mut snapshot = app::result_snapshot(
            summary,
            profile,
            ResultSceneState {
                difficulty_tables: prepared.difficulty_tables.clone(),
                lr2_progress: Default::default(),
                skin_attempt: summary.skin_attempt,
                skin_offsets: app::skin_offset_values_from_config(&profile.skin.result_offsets),
                skin_cursor_hidden: true,
                mouse_position: None,
                result_failed: app::result_failed_for_skin_ops(summary.clear_type, None),
                autoplay: self.result.autoplay,
                double_option: prepared.play.applied_arrange.double_option,
                lane_scores: self.result.lane_scores,
                rule_mode: self.result.rule_mode,
                ln_score_policy_index: Some(crate::skin_extension::ln_score_policy_index(
                    prepared.play.score_key.ln_policy,
                )),
                result_gauge_graph_type: summary.gauge_type as i32,
                result_panel: self.result_panel,
                result_panel_changed_at_ms: None,
                favorite_chart: false,
                favorite_song: false,
                score_save_enabled: self.result.score_save_enabled,
                elapsed_time: TimeUs(time_us),
                fadeout_elapsed: (time_us >= self.fade_start_us)
                    .then(|| TimeUs(time_us - self.fade_start_us)),
                table_text_primary: prepared.table_texts.0.clone(),
                table_text_secondary: prepared.table_texts.1.clone(),
                table_text_fallback: prepared.table_texts.2.clone(),
                stagefile_background: self.stagefile_size.is_some(),
                stagefile_image_size: self.stagefile_size,
                course_stage: None,
                course_titles: Default::default(),
                course_levels: [None; 10],
                course_result: Default::default(),
                ir: Default::default(),
                play_ir: Some(ResultPlayIr {
                    ranking: simulation.play_ir.ranking.clone(),
                    status: simulation.play_ir.status.clone(),
                }),
                player_stats: Default::default(),
            },
        );
        snapshot.operating_time_ms = (scene_us / 1000).min(i64::from(i32::MAX)) as i32;
        snapshot.player_name = profile.display_name.clone();
        snapshot.current_fps = fps;
        snapshot.skin_input.audio_volumes = [
            profile.audio_mix.master_volume,
            profile.audio_mix.key_volume,
            profile.audio_mix.bgm_volume,
        ]
        .map(crate::config::play::volume_unit_to_f32);
        snapshot.skin_input.freq_semitones = prepared.play.applied_arrange.freq_semitones;
        snapshot
    }

    /// `first_frame` から指定の長さだけリザルトを描く。フレームは、決定画面を除いて
    /// プレイの先頭から数える。戻り値も同じ数え方のフレーム数。
    pub(super) fn render(
        mut self,
        simulation: &mut simulation::Simulation,
        renderer: &mut Renderer,
        encoder: &mut encoder::Encoder,
        options: &VideoExportOptions,
        output: &Path,
        first_frame: u64,
    ) -> Result<u64> {
        let fps = options.fps;
        let mut processor = self.audio.processor();
        let start_sample = fps.samples(first_frame);
        let fade_start_sample = start_sample + (self.fade_start_us as u64 * 48_000) / 1_000_000;
        let end_sample = start_sample + (self.duration_us as u64 * 48_000) / 1_000_000;
        let gain = move |sample: u64| {
            (end_sample.saturating_sub(sample) as f32
                / end_sample.saturating_sub(fade_start_sample).max(1) as f32)
                .min(1.0)
        };

        simulation.stop_play_loops();
        let (bgm_volume, se_volume) = Self::volumes(&simulation.prepared.profile.audio_mix);
        self.skin_audio.start_scene(bgm_volume, se_volume);
        let summary = &self.result.summary;
        for sound in app::result_entry_sounds(
            summary.clear_type,
            summary.ex_score,
            summary.total_notes,
            |sound| self.system_sounds.has_sound(sound),
            |sound| self.system_sounds.is_bgm(sound),
        ) {
            let volume = app::system_sound_volume_from_mix(
                &simulation.prepared.profile.audio_mix,
                self.system_sounds.is_bgm(sound),
            );
            self.system_sounds.play(sound, volume);
        }

        let (picture_fade_start_us, picture_fade_us) = picture_fade_window(
            self.duration_us,
            self.fade_us,
            renderer.result_skin_timer_animation_duration_ms(2),
        );
        let frame_us = fps.time_us(1);
        let mut fading = false;
        let mut count = 0;
        while fps.time_us(count) < self.duration_us {
            let time_us = fps.time_us(count);
            let frame = first_frame + count;
            simulation
                .advance_tail(fps.samples(frame), &mut processor, gain, |pcm| encoder.audio(pcm))
                .map_err(|error| crate::disk_space::explain_export_error(error, output))?;
            if !fading && time_us >= self.fade_start_us {
                fading = true;
                let (bgm, se) = Self::volumes(&simulation.prepared.profile.audio_mix);
                self.skin_audio.trigger_timer(2, bgm, se);
            }
            let snapshot = self.snapshot(
                simulation,
                time_us,
                fps.time_us(frame),
                fps.numerator / fps.denominator,
            );
            self.videos.update(renderer, time_us, |renderer| {
                renderer.result_skin_document().map(|document| {
                    bmz_render::plan::result_skin_draw_state_for_document(&snapshot, document)
                })
            })?;
            renderer.prepare_scene(AppSceneSnapshot::Result(snapshot));
            renderer.fade_last_plan(fade_alpha(
                time_us,
                picture_fade_start_us,
                picture_fade_us,
                frame_us,
            ));
            renderer.render_last_plan()?;
            for effect in renderer.take_skin_lua_effects(SkinRuntimeScene::Result) {
                match effect {
                    SkinLuaEffect::Audio(action) => {
                        let (bgm, se) = Self::volumes(&simulation.prepared.profile.audio_mix);
                        self.skin_audio.run_lua_action(&action, bgm, se);
                    }
                    SkinLuaEffect::SetVolume { channel, value } => {
                        app::set_audio_mix_volume(
                            &mut simulation.prepared.profile.audio_mix,
                            channel,
                            value,
                        );
                    }
                    SkinLuaEffect::Event { .. } => {}
                }
            }
            encoder
                .capture()
                .map_err(|error| crate::disk_space::explain_export_error(error, output))?;
            count += 1;
        }
        let frames = first_frame + count;
        simulation
            .advance_tail(fps.samples(frames), &mut processor, gain, |pcm| encoder.audio(pcm))
            .map_err(|error| crate::disk_space::explain_export_error(error, output))?;
        Ok(frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary() -> ResultSummary {
        let chart = bmz_chart::import::import_chart_bytes_with_random_source(
            Path::new("result.bms"),
            b"#BPM 120\n#00111:01010101\n",
            bmz_chart::import::BmsRandomSource::Seed(Some(0)),
            false,
        )
        .unwrap()
        .chart;
        let play = bmz_gameplay::result::PlayResult::from_states_with_total_notes(
            &chart,
            &Default::default(),
            &bmz_gameplay::gauge::GaugeState::new(bmz_core::clear::GaugeType::Normal, 160.0, 4),
            4,
            bmz_gameplay::session::PlayState::Finished,
            false,
            bmz_gameplay::rule::RuleMode::Beatoraja,
        );
        ResultSummary::from_play_result(&play, &Default::default(), &chart, 100)
    }

    #[test]
    fn unknown_comparisons_stay_no_data() {
        // 記録から決まる目標は、値を作らない。
        let mut result = summary();
        apply_comparison(&mut result, None, TargetOption::RankNext, None);
        assert_eq!(result.target_ex_score, None);
        assert_eq!(result.previous_best_ex_score, None);
        assert_eq!(result.previous_best_clear_type, None);
        assert_eq!(result.previous_best_max_combo, None);
        assert_eq!(result.previous_best_bp, None);
        assert_eq!(result.best_ex_score, None);
        // ランキングを取得しないIR目標は、名前だけを出す。
        let fallback = ResolvedTarget::ranking_fallback(TargetOption::IrTop, 0);
        apply_comparison(&mut result, None, TargetOption::IrTop, fallback.as_ref());
        assert_eq!(result.effective_target_name.as_deref(), Some("NO DATA"));
        assert_eq!(result.target_ex_score, None);
        // ランク目標は譜面だけで決まる。
        apply_comparison(&mut result, None, TargetOption::Max, None);
        assert_eq!(result.target_ex_score, Some(8));
    }

    #[test]
    fn values_shown_on_the_real_result_survive_the_queued_json() {
        let mut shown = summary();
        shown.previous_best_ex_score = Some(5);
        shown.previous_best_clear_type = Some(bmz_core::clear::ClearType::Easy);
        shown.previous_best_max_combo = Some(3);
        shown.previous_best_bp = Some(2);
        shown.best_ex_score = Some(8);
        shown.target = TargetOption::RankNext;
        shown.target_ex_score = Some(5);
        shown.effective_target_name = Some("RANK AA".into());
        shown.saved_replay_slots = [false, true, false, false];
        shown.skin_attempt.best_score_options = Some(bmz_render::snapshot::SkinBestScoreOptions {
            arrange_1p: 1,
            arrange_2p: 2,
            double_option: 3,
        });
        let values = ExportResultValues::from_summary(&shown, true);
        let json = serde_json::to_string(&values).unwrap();
        let values: ExportResultValues = serde_json::from_str(&json).unwrap();
        assert!(values.score_save_enabled);
        let mut result = summary();
        apply_comparison(&mut result, Some(&values), TargetOption::Max, None);
        assert_eq!(result, shown);
    }

    #[test]
    fn fade_ends_black_and_never_takes_more_than_half_of_the_result() {
        assert_eq!(fade_window(5_000_000, 0), (4_500_000, 500_000));
        assert_eq!(fade_window(5_000_000, 1_000), (4_000_000, 1_000_000));
        assert_eq!(fade_window(1_000_000, 3_000), (500_000, 500_000));
        assert_eq!(picture_fade_window(5_000_000, 1_000_000, 0), (4_000_000, 1_000_000));
        assert_eq!(picture_fade_window(5_000_000, 1_000_000, 1_050), (4_750_000, 250_000));
        assert_eq!(fade_alpha(4_000_000, 4_500_000, 500_000, 16_666), 0.0);
        assert_eq!(fade_alpha(4_983_334, 4_500_000, 500_000, 16_666), 1.0);
    }
}
