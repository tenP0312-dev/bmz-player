//! 音の装置もスレッドも使わずに自動で進めるプレイ（動画出力と、設定画面の見本）の、
//! 時間の区切りと描画 snapshot の組み立て。

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bmz_audio::clock::AudioClock;
use bmz_audio::queue::ScheduledSoundQueue;
use bmz_gameplay::session::{PlayState, SessionFrame, advance_offline_session_frame};

use super::*;
use crate::select_options::ResolvedTarget;

/// プレイ画面の入場から終わりまでの区切り（画面に入ってからのマイクロ秒）。
#[derive(Clone, Copy)]
pub(crate) struct SceneTiming {
    pub ready_us: i64,
    pub chart_zero_us: i64,
    /// Skin `playstart`: the chart countdown before chart time 0.
    pub countdown_us: i64,
    pub finishmargin_us: i64,
    pub close_us: i64,
    pub completion_us: i64,
}

impl SceneTiming {
    pub fn from_document(d: &bmz_render::skin::SkinDocument) -> Self {
        let ready_us = i64::from(d.loadstart.max(0)) * 1000 + i64::from(d.loadend.max(0)) * 1000;
        Self {
            ready_us,
            chart_zero_us: ready_us + i64::from(d.playstart.max(0)) * 1000,
            countdown_us: i64::from(d.playstart.max(0)) * 1000,
            finishmargin_us: i64::from(d.finishmargin.max(0)) * 1000,
            close_us: i64::from(d.close.max(0)) * 1000,
            completion_us: 0,
        }
    }

    /// Extends Loading and READY for an animated STAGEFILE like live play: READY starts
    /// after the longer of the skin's load animation and the first cycle, and lasts the
    /// longer of `playstart` and that cycle.
    pub fn with_presentation(mut self, loading_us: i64, ready_cycle_us: i64) -> Self {
        self.ready_us = self.ready_us.max(loading_us);
        self.chart_zero_us = self.ready_us
            + crate::play_presentation::ready_wait_us(self.countdown_us, ready_cycle_us);
        self
    }

    pub fn chart_time(&self, scene_us: i64, rate: u16) -> i64 {
        let elapsed = (scene_us - self.chart_zero_us).max(-self.countdown_us);
        (i128::from(elapsed) * i128::from(rate) / 100) as i64
    }

    /// 譜面の時計が動き始める時刻。それより前は準備した状態のまま止める。
    pub fn clock_start_us(&self) -> i64 {
        self.chart_zero_us - self.countdown_us
    }
}

/// オフラインの進行で使う出力のサンプルレート。
pub(crate) const OFFLINE_SAMPLE_RATE: u32 = 48_000;

/// 画面の時刻 0 に合わせた、出力サンプルで進める譜面の時計。
pub(crate) fn offline_play_clock(timing: SceneTiming, playback_rate_percent: u16) -> AudioClock {
    // Anchor at the end of Loading. Skin/READY timers use scene time;
    // chart time and sample playback use the recorded FREQ.
    let mut clock = AudioClock::with_position(
        OFFLINE_SAMPLE_RATE,
        0,
        timing.chart_time(0, playback_rate_percent),
        Arc::new(AtomicU64::new(0)),
        false,
    );
    clock.start_output_frame = offline_output_frame(timing.clock_start_us());
    clock.set_playback_rate_percent(playback_rate_percent);
    clock.running = true;
    clock
}

pub(crate) fn offline_output_frame(scene_us: i64) -> u64 {
    (scene_us.max(0) as u64 * u64::from(OFFLINE_SAMPLE_RATE)) / 1_000_000
}

/// 出力サンプルの位置を譜面の時計にして、セッションを1回進める。
pub(crate) fn advance_offline_play_session(
    session: &mut GameSession,
    output_frame: u64,
    queue: &mut ScheduledSoundQueue,
) -> SessionFrame {
    session.audio_clock.current_frame.store(output_frame, Ordering::Relaxed);
    // 終わった後も、押したままのキーを離して入力・判定の表示を流す。
    if matches!(session.state, PlayState::Finished | PlayState::Failed) {
        let now = session.audio_clock.now();
        bmz_gameplay::session::apply_auto_key_release(session, now);
        bmz_gameplay::session::update_recent_inputs(session, &[], now);
        bmz_gameplay::session::update_recent_judgements(session, &[], now);
    }
    advance_offline_session_frame(session, queue)
}

/// [`build_offline_play_snapshot`] に渡す、そのコマの時刻と終わりの状態。
pub(crate) struct OfflinePlayFrame<'a> {
    pub scene_us: i64,
    pub timing: SceneTiming,
    pub best_ex_score: Option<u32>,
    pub best_ghost: Option<&'a [u8]>,
    pub target: Option<&'a ResolvedTarget>,
    pub bga_frames: &'a BgaFrameCatalog,
    /// 演奏が終わった（クリアまたは FAILED）時刻。
    pub finish_us: Option<i64>,
    /// 終了のフェードアウトが始まる時刻。
    pub fadeout_us: Option<i64>,
}

/// 本体と同じ関数で描画 snapshot を組み立て、画面の時刻から決まる値を入れる。
pub(crate) fn build_offline_play_snapshot(
    session: &GameSession,
    cache: &PlayRenderSnapshotCache,
    frame: OfflinePlayFrame<'_>,
) -> RenderSnapshot {
    let OfflinePlayFrame {
        scene_us,
        timing,
        best_ex_score,
        best_ghost,
        target,
        bga_frames,
        finish_us,
        fadeout_us,
    } = frame;
    let chart_us = timing.chart_time(scene_us, session.audio_clock.playback_rate_percent());
    let mut snapshot = build_render_snapshot_with_target_and_bga_frames_cached(
        session,
        TimeUs(chart_us),
        &session.recent_judgements,
        best_ex_score,
        best_ghost,
        target.map(|target| target.ex_score),
        bga_frames,
        cache,
    );
    snapshot.play_elapsed_time = TimeUs(scene_us);
    refresh_play_skin_visuals(&mut snapshot, session);
    snapshot.operating_time_ms = (scene_us / 1000).min(i64::from(i32::MAX)) as i32;
    snapshot.ready_elapsed_time =
        (scene_us >= timing.ready_us).then_some(TimeUs(scene_us - timing.ready_us));
    snapshot.resources_loaded = true;
    snapshot.resource_load_progress = 1.0;
    snapshot.effective_target_name = target.map(|target| target.display_name().to_string());
    let elapsed_ms = |start: i64| ((scene_us - start) / 1000) as i32;
    let failed = session.state == PlayState::Failed;
    snapshot.fadeout_elapsed_ms = fadeout_us.filter(|start| scene_us >= *start).map(elapsed_ms);
    snapshot.failed_elapsed_ms = finish_us.filter(|_| failed).map(elapsed_ms);
    snapshot.music_end_elapsed_ms = finish_us.filter(|_| !failed).map(elapsed_ms);
    snapshot
}

/// 完走した演奏で、フェードアウトが始まる時刻。フルコンボや完走の演出が終わるまで待つ。
pub(crate) fn offline_play_fadeout_start(
    snapshot: &RenderSnapshot,
    finish_us: i64,
    timing: SceneTiming,
    full_combo_duration_us: i64,
) -> i64 {
    let millis = |us: i64| (us / 1000).clamp(0, i64::from(i32::MAX)) as i32;
    let remaining = i64::from(play_completion_remaining_ms(
        snapshot,
        millis(full_combo_duration_us),
        millis(timing.completion_us),
    )) * 1000;
    finish_us + timing.finishmargin_us.max(remaining)
}
