//! Offline Decide. Only Play advances the gameplay clock. Result is in `result.rs`.
use super::*;
use crate::{
    cli::FrameRate,
    config::profile_config::ProfileConfig,
    skin_loader::{self, SkinKind},
    system_sound::{SoundSetCatalog, SoundType},
};
use bmz_audio::{command::AudioEngineHandle, engine::AudioEngine, loader::SampleLoader};
use bmz_core::ids::SoundId;
use bmz_render::{renderer::SkinRuntimeScene, skin::SkinManifest};
use std::collections::HashMap;

fn decide_us(scene: i32) -> i64 {
    if scene <= 0 { 2_000_000 } else { i64::from(scene.min(10_000)) * 1000 }
}

pub(super) struct Timeline {
    pub fps: FrameRate,
    pub frame: u64,
    pub scenes: Vec<serde_json::Value>,
    pub estimate_us: i64,
    started: Instant,
    last_progress: Instant,
}

impl Timeline {
    pub fn new(options: &VideoExportOptions, estimate_us: i64) -> Self {
        let started = Instant::now();
        Self {
            fps: options.fps,
            frame: 0,
            scenes: Vec::new(),
            estimate_us,
            started,
            last_progress: started,
        }
    }

    pub fn finish_scene(&mut self, name: &str, first: u64, skin: &Path) {
        self.scenes.push(serde_json::json!({
            "scene": name, "start_frame":first, "frames":self.frame-first,
            "skin":skin,
        }));
    }

    pub fn capture(&mut self, encoder: &mut encoder::Encoder) -> Result<()> {
        encoder.capture()?;
        self.frame += 1;
        if self.last_progress.elapsed().as_secs() >= 1 {
            let elapsed = self.fps.time_us(self.frame);
            let seconds = elapsed as f64 / 1_000_000.0;
            let speed = seconds / self.started.elapsed().as_secs_f64().max(0.001);
            let estimated = self.estimate_us.max(1) as f64;
            let remaining = (estimated / 1_000_000.0 - seconds).max(0.0) / speed.max(0.001);
            let progress = (100.0 * elapsed as f64 / estimated).clamp(0.0, 99.0) as u8;
            crate::stdio::stderr_line(format_args!(
                "{} frames | {seconds:.2}s | {speed:.2}x | ETA {remaining:.0}s | {progress}%",
                self.frame
            ));
            self.last_progress = Instant::now();
        }
        Ok(())
    }
}

pub(super) struct Screen {
    view: Box<bmz_render::snapshot::RenderSnapshot>,
    path: PathBuf,
    hold_us: i64,
    fade_us: i64,
    audio: SceneAudio,
    videos: media::SkinVideos,
}

impl Screen {
    pub fn load(
        simulation: &simulation::Simulation,
        media: &media::Media,
        renderer: &mut Renderer,
        manifest: &SkinManifest,
        paths: &AppPaths,
    ) -> Result<Self> {
        let profile = &simulation.prepared.profile;
        let skin = &profile.skin;
        let mut view = simulation.snapshot(0, &media.catalog);
        view.stagefile_background = media.stagefile_size.is_some();
        view.stagefile_image_size = media.stagefile_size;
        view.backbmp_background = media.backbmp;
        let (primary, secondary, fallback) = simulation.prepared.table_texts.clone();
        view.table_text_primary = primary;
        view.table_text_secondary = secondary;
        view.table_text_fallback = fallback;
        view.ready_elapsed_time = None;
        let mut state = crate::app::offline_decide_state(profile, &mut view);
        let kind = SkinKind::Decide;
        let path = &skin.decide;
        let path = if path.is_empty() {
            skin_loader::default_skin_document_path_from_paths(paths, kind)
        } else {
            paths.resolve_path_ref(path)?
        };
        state.screen_size = renderer.render_target_size();
        let context = paths.skin_path_context(skin, &path)?;
        let mut decoded =
            skin_loader::decode_beatoraja_skin_request(skin_loader::BeatorajaSkinDecodeRequest {
                pinned_sources: None,
                skin_path: context.entry_file(),
                kind,
                options: &skin.decide_options,
                files: &skin.decide_files,
                runtime_state: &state,
                library_roots: &context.policy().root_paths(),
                document_cache: None,
                source_cache: None,
                texture_cache: None,
                font_cache: None,
                installed_fonts: None,
            })
            .with_context(|| format!("loading {kind:?} skin {}", path.display()))?;
        let doc = &decoded.document;
        let hold_us = decide_us(doc.scene);
        let fade_us = i64::from(doc.fadeout.clamp(0, 10_000)) * 1000;
        let videos = media::SkinVideos::load(&decoded)?;
        let audio = SceneAudio::new(paths, profile, &mut decoded)?;
        skin_loader::install_decoded_skin(renderer, decoded, manifest.clone())?;
        Ok(Self { view: Box::new(view), path, hold_us, fade_us, audio, videos })
    }

    pub fn render(
        mut self,
        timeline: &mut Timeline,
        renderer: &mut Renderer,
        media: &mut media::Media,
        encoder: &mut encoder::Encoder,
        profile: &mut ProfileConfig,
        renderer_error: impl Fn(anyhow::Error) -> anyhow::Error,
    ) -> Result<()> {
        let first = timeline.frame;
        let end = self.hold_us + self.fade_us;
        timeline.estimate_us += end;
        let start_sample = timeline.fps.samples(first);
        let fade_sample = (self.hold_us as u64 * 48_000).div_ceil(1_000_000);
        loop {
            let elapsed = timeline.fps.time_us(timeline.frame - first);
            if elapsed >= end {
                break;
            }
            let fade = (elapsed >= self.hold_us).then_some(elapsed - self.hold_us);
            let fps = timeline.fps.numerator / timeline.fps.denominator;
            let mix = &profile.audio_mix;
            let volumes = [mix.master_volume, mix.key_volume, mix.bgm_volume]
                .map(crate::config::play::volume_unit_to_f32);
            let view = self.view.as_mut();
            view.current_fps = fps;
            view.skin_input.audio_volumes = volumes;
            view.play_elapsed_time = TimeUs(elapsed);
            view.operating_time_ms = (elapsed / 1000) as i32;
            view.fadeout_elapsed_ms = fade.map(|us| (us / 1000) as i32);
            media.update_art(renderer, elapsed, false)?;
            self.videos.update(renderer, elapsed, |_| None)?;
            renderer
                .render_scene(AppSceneSnapshot::Decide((*self.view).clone()))
                .map_err(&renderer_error)?;
            for effect in renderer.take_skin_lua_effects(SkinRuntimeScene::Decide) {
                use bmz_render::skin::SkinLuaEffect;
                match effect {
                    SkinLuaEffect::Audio(action) => {
                        let (bgm, se) = volumes_for(profile);
                        self.audio.skin.run_lua_action(&action, bgm, se);
                    }
                    SkinLuaEffect::SetVolume { channel, value } => {
                        crate::app::set_audio_mix_volume(&mut profile.audio_mix, channel, value);
                    }
                    SkinLuaEffect::Event { .. } => {}
                }
            }
            timeline.capture(encoder)?;
            let target = timeline.fps.samples(timeline.frame) - start_sample;
            // Split the audio at the actual timer boundary, even at low or fractional FPS.
            if self.fade_us > 0 && self.audio.cursor < fade_sample && target >= fade_sample {
                self.audio.write_to(fade_sample, end, encoder)?;
                self.audio.fade(self.fade_us, profile)?;
            }
            if target > self.audio.cursor {
                self.audio.write_to(target, end, encoder)?;
            }
        }
        timeline.finish_scene("decide", first, &self.path);
        Ok(())
    }
}

fn volumes_for(profile: &ProfileConfig) -> (f32, f32) {
    let mix = &profile.audio_mix;
    let volume = crate::config::play::volume_unit_to_f32;
    let master = volume(mix.master_volume);
    (master * volume(mix.system_bgm_volume), master * volume(mix.system_se_volume))
}

struct SceneAudio {
    handle: AudioEngineHandle,
    processor: bmz_audio::command::CommandedAudioEngine,
    skin: crate::skin_audio::SkinAudioRuntime,
    sounds: HashMap<SoundType, (SoundId, bool)>,
    cursor: u64,
    pcm: Vec<f32>,
}

impl SceneAudio {
    fn new(
        paths: &AppPaths,
        profile: &ProfileConfig,
        decoded: &mut skin_loader::DecodedSkin,
    ) -> Result<Self> {
        let handle = AudioEngineHandle::new(AudioEngine::new(48_000));
        let skin = crate::skin_audio::SkinAudioRuntime::install(
            handle.clone(),
            &decoded.document,
            std::mem::take(&mut decoded.audio_assets),
        )
        .decode_inline();
        let selection = SoundSetCatalog::scan_profile(paths, &profile.system_sound).select_first();
        let mut loader = bmz_audio::ffmpeg_loader::FfmpegSampleLoader::default();
        let mut sounds = HashMap::new();
        let candidates = selection.candidates_for_all();
        for (i, (kind, files)) in SoundType::ALL.into_iter().zip(candidates).enumerate() {
            if kind != SoundType::Decide {
                continue;
            }
            for file in files {
                if let Ok(sample) = loader.load(&file.path) {
                    let id = SoundId(100_000 + i as u32);
                    ensure!(handle.insert_sample(id, sample), "scene sound queue full");
                    sounds.insert(kind, (id, file.loop_playback));
                    break;
                }
            }
        }
        let (bgm, se) = volumes_for(profile);
        if let Some(&(id, looping)) = sounds.get(&SoundType::Decide) {
            ensure!(handle.play_now(id, bgm, looping), "scene sound queue full");
        }
        skin.start_scene(bgm, se);
        Ok(Self { processor: handle.processor(), handle, skin, sounds, cursor: 0, pcm: Vec::new() })
    }

    fn fade(&mut self, us: i64, profile: &ProfileConfig) -> Result<()> {
        let (bgm, se) = volumes_for(profile);
        self.skin.trigger_timer(2, bgm, se);
        for &(id, _) in self.sounds.values() {
            ensure!(
                self.handle.stop_sound_with_fade_out(id, (us * 48_000 / 1_000_000) as u32),
                "scene sound queue full"
            );
        }
        Ok(())
    }

    fn write_to(&mut self, target: u64, end_us: i64, encoder: &mut encoder::Encoder) -> Result<()> {
        let count = target - self.cursor;
        let audible =
            (end_us as u64 * 48_000).div_ceil(1_000_000).saturating_sub(self.cursor).min(count);
        self.pcm.resize(count as usize * 2, 0.);
        ensure!(self.processor.render_stereo(self.cursor, &mut self.pcm), "scene audio failed");
        self.pcm[2 * audible as usize..].fill(0.);
        encoder.audio(&self.pcm)?;
        self.cursor = target;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decide_hold_is_bounded() {
        assert_eq!(decide_us(0), 2_000_000);
        assert_eq!(decide_us(-1), 2_000_000);
        assert_eq!(decide_us(2500), 2_500_000);
        assert_eq!(decide_us(3_600_000), 10_000_000);
    }
}
