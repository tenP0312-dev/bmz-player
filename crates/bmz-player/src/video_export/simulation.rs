use super::*;
pub(crate) use crate::screens::play_snapshot::SceneTiming;
use crate::{
    screens::{play_snapshot::*, result_model::ResultGraphCollector},
    system_sound::{SoundSetCatalog, SoundType},
};
use bmz_audio::{
    limiter::PeakLimiter,
    queue::{ScheduledSound, ScheduledSoundQueue},
};
use bmz_core::ids::SoundId;
use bmz_gameplay::session::PlayState;
use std::collections::HashMap;

const PCM_BLOCK_FRAMES: usize = 4096;
/// 完走後に曲が鳴り終わったかを確かめ直す間隔（10ms）。出力の FPS に依らない。
const END_CHECK_FRAMES: u64 = 480;

fn check_export_duration(end_time: TimeUs) -> Result<()> {
    ensure!(
        end_time.0 <= bmz_render::chart_graph::MAX_GRAPH_DURATION_US,
        "video export does not support charts longer than 24 hours"
    );
    Ok(())
}

pub struct Simulation {
    pub prepared: prepare::Prepared,
    timing: SceneTiming,
    pub cursor: u64,
    audio_cursor: u64,
    pcm: Vec<f32>,
    system_pcm: Vec<f32>,
    /// Same final stage as live output, so the video sounds like play.
    limiter: PeakLimiter,
    processed: bool,
    queue: ScheduledSoundQueue,
    pub exit_us: Option<i64>,
    finish_us: Option<i64>,
    fadeout_us: Option<i64>,
    fadeout_duration_us: i64,
    fc_duration_us: i64,
    system_handle: bmz_audio::command::AudioEngineHandle,
    system_processor: bmz_audio::command::CommandedAudioEngine,
    skin_audio: crate::skin_audio::SkinAudioRuntime,
    sounds: HashMap<SoundType, SoundId>,
    ready_played: bool,
    fadeout_triggered: bool,
    skin_events: Vec<bmz_gameplay::session::SkinRuntimeEvent>,
    judge_graph: crate::screens::result_model::PlayJudgeGraphTracker,
    note_graphs: bmz_render::snapshot::PlayNoteGraphs,
    /// `--ir-ranking` の一覧と取得状態。指定しなければ空（IRを使わない）。
    pub play_ir: bmz_render::snapshot::PlayIrDisplay,
    bga_picture: crate::bga_size::BgaPicture,
    /// 動画 BGA の長さ。最後まで流してから終了演出に入る。
    pub bga_videos: HashMap<bmz_chart::model::BgaAssetId, i64>,
    /// BGM とキー音が鳴り終わる譜面時刻の見積もり。
    sound_end_us: i64,
    /// 完走直後の確認を済ませたか。
    end_checked: bool,
    /// リザルトを足すときだけ集める、ゲージ推移などのグラフ。
    pub result_graph: Option<ResultGraphCollector>,
}

impl Simulation {
    pub fn new(
        mut prepared: prepare::Prepared,
        timing: SceneTiming,
        fadeout_ms: i32,
        fc_ms: i32,
        system_handle: bmz_audio::command::AudioEngineHandle,
        skin_audio: crate::skin_audio::SkinAudioRuntime,
        paths: &AppPaths,
    ) -> Result<Self> {
        let bga_picture =
            crate::bga_size::measure(&prepared.play.session.chart, prepared.play.crop_black_bars);
        check_export_duration(prepared.play.session.chart.end_time)?;
        let rate = prepared.play.session.audio_clock.playback_rate_percent();
        prepared.play.session.audio_clock = offline_play_clock(timing, rate);
        prepared.play.audio.set_playback_rate_percent(rate);
        // 動画は「最後のノーツで終える」の設定に関係なく、曲と BGA を最後まで流す。
        prepared.play.session.end_play_at_last_note = false;
        let sound_end_us =
            ending::sound_end_us(&prepared.play.session.chart, &prepared.play.audio.samples);
        let selection =
            SoundSetCatalog::scan_profile(paths, &prepared.profile.system_sound).select_first();
        let mut sounds = HashMap::new();
        use bmz_audio::loader::SampleLoader;
        let mut loader = bmz_audio::ffmpeg_loader::FfmpegSampleLoader::default();
        let candidates_by_type = selection.candidates_for_all();
        for (index, (kind, candidates)) in
            SoundType::ALL.into_iter().zip(candidates_by_type).enumerate()
        {
            if !matches!(
                kind,
                SoundType::PlayReady
                    | SoundType::PlayStop
                    | SoundType::Landmine
                    | SoundType::GuideSePGreat
                    | SoundType::GuideSeGreat
                    | SoundType::GuideSeGood
                    | SoundType::GuideSeBad
                    | SoundType::GuideSePoor
                    | SoundType::GuideSeMiss
            ) {
                continue;
            }
            for candidate in candidates {
                let sample = match loader.load(&candidate.path) {
                    Ok(sample) => sample,
                    Err(error) => {
                        tracing::warn!(?kind, path = %candidate.path.display(), %error,
                            "failed to decode export system sound; trying next candidate");
                        continue;
                    }
                };
                let id = SoundId(100_000 + index as u32);
                ensure!(system_handle.insert_sample(id, sample), "system sound queue full");
                sounds.insert(kind, id);
                break;
            }
        }
        let note_graphs = prepared.play.render_snapshot_cache.play_note_graphs.clone();
        let judge_graph = crate::screens::result_model::PlayJudgeGraphTracker::new(
            &prepared.play.session.chart,
            &prepared.play.session.result_judgements,
            &note_graphs,
        );
        let result = Self {
            prepared,
            timing,
            cursor: 0,
            audio_cursor: 0,
            pcm: Vec::with_capacity(PCM_BLOCK_FRAMES * 2),
            system_pcm: vec![0.0; PCM_BLOCK_FRAMES * 2],
            limiter: PeakLimiter::new(48_000),
            processed: false,
            queue: ScheduledSoundQueue::new(),
            exit_us: None,
            finish_us: None,
            fadeout_us: None,
            fadeout_duration_us: i64::from(fadeout_ms) * 1000,
            fc_duration_us: i64::from(fc_ms) * 1000,
            system_processor: system_handle.processor(),
            system_handle,
            skin_audio,
            sounds,
            ready_played: false,
            fadeout_triggered: false,
            skin_events: Vec::new(),
            judge_graph,
            note_graphs,
            play_ir: Default::default(),
            bga_picture,
            bga_videos: Default::default(),
            sound_end_us,
            end_checked: false,
            result_graph: None,
        };
        let volume = result.system_volume();
        result.skin_audio.start_scene(result.system_bgm_volume(), volume);
        Ok(result)
    }
    fn system_volume(&self) -> f32 {
        let mix = &self.prepared.profile.audio_mix;
        crate::config::play::volume_unit_to_f32(mix.master_volume)
            * crate::config::play::volume_unit_to_f32(mix.system_se_volume)
    }
    fn system_bgm_volume(&self) -> f32 {
        let mix = &self.prepared.profile.audio_mix;
        crate::config::play::volume_unit_to_f32(mix.master_volume)
            * crate::config::play::volume_unit_to_f32(mix.system_bgm_volume)
    }
    fn sound(&self, kind: SoundType) -> Result<()> {
        if let Some(id) = self.sounds.get(&kind) {
            ensure!(
                self.system_handle.schedule_sound(ScheduledSound::one_shot(
                    self.cursor,
                    *id,
                    self.system_volume(),
                    0.0
                )),
                "system sound queue full"
            );
        }
        Ok(())
    }
    fn process(&mut self) -> Result<()> {
        if self.processed {
            return Ok(());
        }
        self.processed = true;
        let scene_us = (u128::from(self.cursor) * 1_000_000 / 48_000) as i64;
        if scene_us >= self.timing.ready_us && !self.ready_played {
            self.mix_before_cursor()?;
            self.sound(SoundType::PlayReady)?;
            self.ready_played = true;
            self.skin_audio.trigger_timer(40, self.system_bgm_volume(), self.system_volume());
        }
        let session = &mut self.prepared.play.session;
        // Like live play, keep the prepared chart frozen while the STAGEFILE extends READY.
        if scene_us < self.timing.clock_start_us() {
            return Ok(());
        }
        let previous_chart =
            session.chart.metadata.conditional.is_some().then(|| session.chart.clone());
        let frame = advance_offline_play_session(session, self.cursor, &mut self.queue);
        if let Some(graph) = &mut self.result_graph {
            graph.record_runtime_frame(session, &frame);
            if let Some(at) = session.scoring_closed_at {
                graph.record_terminal_gauges(&session.gauge, at);
            }
        }
        if previous_chart.is_some_and(|before| !std::sync::Arc::ptr_eq(&before, &session.chart)) {
            check_export_duration(session.chart.end_time)?;
            self.prepared.play.render_snapshot_cache =
                crate::screens::play_snapshot::PlayRenderSnapshotCache::from_chart(&session.chart);
            self.judge_graph.rebind_chart(
                session,
                &self.prepared.play.render_snapshot_cache.play_note_graphs,
                &mut self.note_graphs,
            );
        } else {
            self.judge_graph.record(&session.result_judgements, &frame.judgements);
        }
        // 通常の完走は、下で曲と BGA の終わりを確かめてから終了演出に入る。
        let failed = self.finish_us.is_none() && frame.state == PlayState::Failed;
        let start_fadeout =
            !self.fadeout_triggered && self.fadeout_us.is_some_and(|start| scene_us >= start);
        if !self.queue.is_empty()
            || !frame.keysound_volumes.is_empty()
            || !frame.mine_hits.is_empty()
            || (self.prepared.profile.play.guide_se && !frame.judgements.is_empty())
            || failed
            || start_fadeout
        {
            // Mutations at the cursor must see every earlier sample already mixed.
            self.mix_before_cursor()?;
        }
        if !self.queue.is_empty() {
            self.prepared.play.audio.schedule_all(self.queue.drain_in_request_order());
        }
        for (id, volume) in frame.keysound_volumes {
            self.prepared.play.audio.set_note_volume(id, volume);
        }
        self.skin_events.extend(frame.skin_events);
        self.judge_graph.publish(
            std::time::Duration::from_micros(scene_us.max(0) as u64),
            &mut self.note_graphs,
        );
        if !frame.mine_hits.is_empty() {
            self.sound(SoundType::Landmine)?;
        }
        if self.prepared.profile.play.guide_se {
            for judge in &frame.judgements {
                use bmz_core::judge::Judge;
                self.sound(match judge.judge {
                    Judge::PGreat => SoundType::GuideSePGreat,
                    Judge::Great => SoundType::GuideSeGreat,
                    Judge::Good => SoundType::GuideSeGood,
                    Judge::Bad => SoundType::GuideSeBad,
                    Judge::Poor => SoundType::GuideSePoor,
                    Judge::EmptyPoor => SoundType::GuideSeMiss,
                })?;
            }
        }
        let completed = self.finish_us.is_none()
            && frame.state == PlayState::Finished
            && (!std::mem::replace(&mut self.end_checked, true)
                || self.cursor.is_multiple_of(END_CHECK_FRAMES))
            && self.song_finished(scene_us)?;
        if failed || completed {
            self.finish_us = Some(scene_us);
            if frame.state == PlayState::Failed {
                self.exit_us = Some(scene_us + self.timing.close_us);
                self.sound(SoundType::PlayStop)?;
                self.skin_audio.trigger_timer(3, self.system_bgm_volume(), self.system_volume());
            } else {
                let snapshot = self.snapshot(scene_us, &BgaFrameCatalog::new());
                self.fadeout_us = Some(offline_play_fadeout_start(
                    &snapshot,
                    scene_us,
                    self.timing,
                    self.fc_duration_us,
                ));
                self.exit_us = self.fadeout_us.map(|start| start + self.fadeout_duration_us);
            }
        }
        if !self.fadeout_triggered && self.fadeout_us.is_some_and(|start| scene_us >= start) {
            self.skin_audio.trigger_timer(2, self.system_bgm_volume(), self.system_volume());
            self.fadeout_triggered = true;
        }
        Ok(())
    }

    /// 譜面と動画 BGA の終わりを過ぎて、BGM とキー音が鳴り終わったか。
    fn song_finished(&mut self, scene_us: i64) -> Result<bool> {
        let session = &self.prepared.play.session;
        let chart_us =
            self.timing.chart_time(scene_us, session.audio_clock.playback_rate_percent());
        let no_videos = HashMap::new();
        let videos = if session.bga_enabled { &self.bga_videos } else { &no_videos };
        if chart_us < ending::bga_end_us(&session.chart, videos) {
            return Ok(false);
        }
        self.mix_before_cursor()?;
        Ok(self.prepared.play.audio.is_idle())
    }

    fn mix_before_cursor(&mut self) -> Result<()> {
        let frames = (self.cursor - self.audio_cursor) as usize;
        if frames == 0 {
            return Ok(());
        }
        let offset = self.pcm.len();
        self.pcm.resize(offset + 2 * frames, 0.0);
        let pcm = &mut self.pcm[offset..];
        let system = &mut self.system_pcm[..2 * frames];
        self.prepared.play.audio.render_stereo(self.audio_cursor, pcm);
        ensure!(
            self.system_processor.render_stereo(self.audio_cursor, system),
            "offline audio command processing failed"
        );
        // リザルトを足すときは、退場の後も鳴っている音をつなげる。
        let audible = self.exit_us.filter(|_| self.result_graph.is_none()).map_or(frames, |end| {
            let end_frame = (u128::from(end.max(0) as u64) * 48_000).div_ceil(1_000_000) as u64;
            end_frame.saturating_sub(self.audio_cursor).min(frames as u64) as usize
        });
        for (sample, system) in pcm[..2 * audible].iter_mut().zip(system) {
            *sample += *system;
        }
        pcm[2 * audible..].fill(0.0);
        self.limiter.process_interleaved_stereo(pcm);
        self.audio_cursor = self.cursor;
        Ok(())
    }

    pub fn advance_to(
        &mut self,
        target: u64,
        mut write: impl FnMut(&[f32]) -> Result<()>,
    ) -> Result<()> {
        // A sample-clock simulation keeps judgement/HCN/volume changes independent
        // of the requested video FPS. No audio callback or wall clock is consulted.
        while self.cursor < target {
            let end = self.cursor.saturating_add(PCM_BLOCK_FRAMES as u64).min(target);
            while self.cursor < end {
                self.process()?;
                self.cursor += 1;
                self.processed = false;
            }
            self.mix_before_cursor()?;
            write(&self.pcm)?;
            self.pcm.clear();
        }
        self.process()
    }
    /// リザルトへ移るときに、プレイスキンの繰り返し音を止める。
    pub fn stop_play_loops(&mut self) {
        self.skin_audio.stop_loops();
    }

    /// 退場の後の音を作る。判定は進めず、鳴り残った音に `extra`（リザルトの音）を重ね、
    /// サンプル位置ごとの `gain` を掛ける。
    pub fn advance_tail(
        &mut self,
        target: u64,
        extra: &mut bmz_audio::command::CommandedAudioEngine,
        gain: impl Fn(u64) -> f32,
        mut write: impl FnMut(&[f32]) -> Result<()>,
    ) -> Result<()> {
        while self.cursor < target {
            let end = self.cursor.saturating_add(PCM_BLOCK_FRAMES as u64).min(target);
            let frames = (end - self.cursor) as usize;
            self.pcm.clear();
            self.pcm.resize(2 * frames, 0.0);
            self.prepared.play.audio.render_stereo(self.cursor, &mut self.pcm);
            for processor in [&mut self.system_processor, &mut *extra] {
                let system = &mut self.system_pcm[..2 * frames];
                ensure!(
                    processor.render_stereo(self.cursor, system),
                    "offline audio command processing failed"
                );
                for (sample, system) in self.pcm.iter_mut().zip(system) {
                    *sample += *system;
                }
            }
            self.limiter.process_interleaved_stereo(&mut self.pcm);
            for (frame, pair) in (self.cursor..end).zip(self.pcm.as_chunks_mut::<2>().0) {
                let gain = gain(frame);
                pair.iter_mut().for_each(|sample| *sample *= gain);
            }
            write(&self.pcm)?;
            self.pcm.clear();
            self.cursor = end;
            self.audio_cursor = end;
        }
        Ok(())
    }

    pub fn acknowledge_frame(&mut self) {
        self.skin_events.clear();
    }
    pub(super) fn sync_audio_mix(&mut self) {
        let session = &mut self.prepared.play.session;
        session.audio_mix = crate::config::play::audio_mix_from_profile(&self.prepared.profile)
            .with_chart_normalization_gain(session.audio_mix.chart_normalization_gain);
        self.prepared
            .play
            .audio
            .set_chart_limiter_enabled(session.audio_mix.normalize_chart_volume);
    }

    /// Applies what the Play skin's Lua `customEvents` requested while the frame
    /// was drawn, like live play does after `prepare_scene`. Sounds start at the
    /// current sample cursor; volume changes stay in this export's profile copy.
    pub fn apply_skin_lua_effects(&mut self, effects: Vec<bmz_render::skin::SkinLuaEffect>) {
        use bmz_render::skin::SkinLuaEffect;
        for effect in effects {
            match effect {
                SkinLuaEffect::Audio(action) => {
                    let (bgm_volume, se_volume) = (self.system_bgm_volume(), self.system_volume());
                    self.skin_audio.run_lua_action(&action, bgm_volume, se_volume);
                }
                SkinLuaEffect::SetVolume { channel, value } => {
                    let profile = &mut self.prepared.profile;
                    if crate::app::set_audio_mix_volume(&mut profile.audio_mix, channel, value) {
                        self.sync_audio_mix();
                    }
                }
                // Play has no built-in event for a Lua event action, as in live play.
                SkinLuaEffect::Event { .. } => {}
            }
        }
    }
    pub fn snapshot(
        &self,
        scene_us: i64,
        catalog: &BgaFrameCatalog,
    ) -> bmz_render::snapshot::RenderSnapshot {
        let play = &self.prepared.play;
        let session = &play.session;
        let target = play.resolved_target.clone().or_else(|| {
            play.target_option.resolve_local_target(session.scored_total_notes, self.prepared.best)
        });
        let mut snapshot = build_offline_play_snapshot(
            session,
            &play.render_snapshot_cache,
            OfflinePlayFrame {
                scene_us,
                timing: self.timing,
                best_ex_score: self.prepared.best,
                best_ghost: self.prepared.ghost.as_deref(),
                target: target.as_ref(),
                bga_frames: catalog,
                finish_us: self.finish_us,
                fadeout_us: self.fadeout_us,
            },
        );
        snapshot.difficulty_tables = self.prepared.difficulty_tables.clone();
        self.play_ir.apply_to_snapshot(&mut snapshot);
        self.bga_picture.apply_to_snapshot(&mut snapshot);
        snapshot.skin_input.freq_semitones = play.applied_arrange.freq_semitones;
        snapshot.audio_spectrum = play.audio.spectrum().bands();
        snapshot.play_note_graphs.clone_from(&self.note_graphs);
        snapshot.player_name = self.prepared.profile.display_name.clone();
        crate::screens::play_loop::apply_play_arrange_to_snapshot(
            &mut snapshot,
            &play.applied_arrange,
        );
        snapshot.target = play.target_option.as_string();
        crate::screens::play_loop::apply_play_mode_to_snapshot(
            &mut snapshot,
            play.skin_attempt,
            play.score_key,
            play.practice_mode,
            play.score_save_disabled,
            session.assist.score_update_enabled(),
        );
        snapshot.skin_events = self.skin_events.clone();
        apply_fast_slow_display_filter(
            &mut snapshot,
            self.prepared.input_judge.fast_slow_display_threshold_ms,
            self.prepared.input_judge.fast_slow_display_scope,
        );
        snapshot
    }
    pub fn estimated_exit_us(&self) -> i64 {
        self.exit_us.unwrap_or_else(|| {
            let session = &self.prepared.play.session;
            let videos = if session.bga_enabled { &self.bga_videos } else { &Default::default() };
            let end_us = (session.chart.end_time.0 + bmz_gameplay::session::SESSION_END_MARGIN_US)
                .max(self.sound_end_us)
                .max(ending::bga_end_us(&session.chart, videos));
            self.timing.chart_zero_us
                + end_us * 100 / i64::from(session.audio_clock.playback_rate_percent())
                + self.timing.finishmargin_us
                + self.fadeout_duration_us
        })
    }
}

#[test]
fn export_duration_rejects_extreme_chart_times_before_estimation() {
    let limit = bmz_render::chart_graph::MAX_GRAPH_DURATION_US;
    assert!(check_export_duration(TimeUs(limit)).is_ok());
    assert!(check_export_duration(TimeUs(limit + 1)).is_err());
    assert!(check_export_duration(TimeUs(i64::MAX)).is_err());
}
