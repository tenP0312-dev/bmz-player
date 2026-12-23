//! プレイの見本に使う、架空の譜面と演奏。
//!
//! 鍵盤数に合わせた短い譜面をメモリ内だけで作り、決まったタイミングのずれを付けた
//! 架空の入力を、本体と同じ判定・ゲージ・タイマー・描画 snapshot の組み立てに通す。
//! 音の装置・スレッド・ファイル・DB は使わず、プロフィール・成績・IR は読まない。
//! レーンカバーなどの設定は既定値で、表示の言語と位置調整だけを受け取る。
//! BATTLE は本体の譜面変換で2人分にし、2人目は本体の自動演奏が弾く。

use std::sync::Arc;

use bmz_audio::queue::ScheduledSoundQueue;
use bmz_chart::model::{
    BarLine, ChartMetadata, JudgeRankKind, JudgeRankSpec, LongNotePair, LongNoteStyle, NoteEvent,
    NoteKind, PlayableChart,
};
use bmz_core::chart::ChartIdentity;
use bmz_core::ids::NoteId;
use bmz_core::input::{InputDeviceKind, InputKind, ScratchDirection};
use bmz_core::replay::ReplayEvent;
use bmz_core::time::ChartTick;
use bmz_gameplay::input::backend::NullInputBackend;
use bmz_gameplay::judge::engine::ChartIndex;
use bmz_gameplay::replay::ReplayPlayer;
use bmz_gameplay::session::{GameSession, SkinRuntimeEvent};

use super::*;
use crate::screens::play_session::{
    PlaySessionOptions, apply_battle_double_option, build_game_session_reusing_chart_index,
    session_skin_attempt,
};
use crate::screens::play_snapshot::{
    BgaFrameCatalog, OfflinePlayFrame, PlayRenderSnapshotCache, SceneTiming,
    advance_offline_play_session, apply_fast_slow_display_filter, build_offline_play_snapshot,
    offline_output_frame, offline_play_clock,
};
use crate::screens::result_model::PlayJudgeGraphTracker;
use crate::select_options::{ResolvedTarget, SessionMode, TargetOption};

const BPM: f64 = 150.0;
const BEAT_US: i64 = 400_000;
const MEASURES: u32 = 6;
/// 演奏を1回進める刻み。
const STEP_US: i64 = 1_000;
/// 架空の演奏の、打鍵ごとのずれ（ミリ秒）。順に繰り返す。
const TIMING_OFFSETS_MS: [i64; 12] = [0, 4, -3, 27, 2, -2, -29, 0, 5, -4, 62, 1];
/// 架空の自己ベストの判定（0 = PGREAT、1 = GREAT）。順に繰り返す。
const BEST_GHOST: [u8; 5] = [0, 0, 1, 0, 1];
const TARGET: TargetOption = TargetOption::RankAaa;

/// 鍵盤数ごとに一度だけ作る譜面・解析・演奏。繰り返しの最初に作り直さない。
pub(super) struct PlaySample {
    pub(super) key_mode: KeyMode,
    pub(super) battle: bool,
    pub(super) chart: Arc<PlayableChart>,
    chart_index: Arc<ChartIndex>,
    cache: PlayRenderSnapshotCache,
    events: Vec<ReplayEvent>,
    ghost: Vec<u8>,
}

/// プレイの見本で使う、利用者のものではないプロフィール。表示の言語と位置調整だけを
/// 受け取る。
pub(super) fn play_preview_profile(profile: &ProfileConfig) -> ProfileConfig {
    let mut preview = ProfileConfig::new_default("preview", PREVIEW_PLAYER_NAME, 0);
    preview.ui = profile.ui.clone();
    // セッションはここから位置調整だけを読む。
    preview.skin = profile.skin.clone();
    preview.judge.visual_offset_auto_adjust = false;
    preview
}

/// BATTLE の枠は対戦の表示になるプレイの種類で、ほかは通常のプレイ。
pub(super) fn play_preview_session_mode(battle: bool) -> SessionMode {
    if battle { SessionMode::GBattle } else { SessionMode::Normal }
}

fn play_options(profile: &ProfileConfig, sample: &PlaySample) -> PlaySessionOptions {
    PlaySessionOptions {
        session_mode: play_preview_session_mode(sample.battle),
        play_config_key_mode: sample.battle.then_some(sample.key_mode),
        autoplay: false,
        score_save_disabled: false,
        target: TARGET,
        ..crate::app::offline_play_options(profile)
    }
}

impl PlaySample {
    pub(super) fn new(key_mode: KeyMode, battle: bool) -> Self {
        let mut chart = sample_chart(key_mode);
        if battle {
            apply_battle_double_option(&mut chart);
        }
        // 1P（BATTLE では左側）の入力だけを作る。
        let events = sample_events(&chart, key_mode);
        let ghost = (0..bmz_gameplay::score::scored_note_count(&chart))
            .map(|index| BEST_GHOST[index as usize % BEST_GHOST.len()])
            .collect();
        let cache = PlayRenderSnapshotCache::from_chart(&chart);
        let chart = Arc::new(chart);
        let chart_index = Arc::new(ChartIndex::new(Arc::clone(&chart)));
        Self { key_mode, battle, chart, chart_index, cache, events, ghost }
    }

    pub(super) fn skin_chart_facts(&self) -> &crate::screens::play_snapshot::PlaySkinChartFacts {
        &self.cache.skin_chart
    }

    /// 本体と同じ組み立てで、入力の装置を持たないセッションを作る。
    pub(super) fn session(&self, profile: &ProfileConfig) -> GameSession {
        build_game_session_reusing_chart_index(
            Arc::clone(&self.chart),
            profile,
            play_options(profile, self),
            Box::new(NullInputBackend),
            Some(&self.chart_index),
        )
    }

    pub(super) fn best_ex_score(&self) -> u32 {
        self.ghost.iter().map(|&judge| if judge == 0 { 2 } else { 1 }).sum()
    }

    pub(super) fn target(&self, total_notes: u32) -> Option<ResolvedTarget> {
        TARGET.resolve_local_target(total_notes, Some(self.best_ex_score()))
    }
}

/// 見本の演奏1回分。
pub(super) struct PlayRun {
    sample: Arc<PlaySample>,
    profile: ProfileConfig,
    session: GameSession,
    timing: SceneTiming,
    target: Option<ResolvedTarget>,
    queue: ScheduledSoundQueue,
    /// 次に進める画面の時刻。
    next_us: i64,
    judge_graph: PlayJudgeGraphTracker,
    note_graphs: bmz_render::snapshot::PlayNoteGraphs,
    skin_events: Vec<SkinRuntimeEvent>,
}

impl PlayRun {
    pub(super) fn new(
        sample: Arc<PlaySample>,
        profile: ProfileConfig,
        document: &bmz_render::skin::SkinDocument,
    ) -> Self {
        let mut session = sample.session(&profile);
        let timing = SceneTiming::from_document(document);
        session.audio_clock =
            offline_play_clock(timing, session.audio_clock.playback_rate_percent());
        session.input_offset_auto_adjust_enabled = false;
        session.input_offset_auto_adjust = None;
        // 曲の残りを待たず、最後のノーツで終える。
        session.end_play_at_last_note = true;
        // 架空の入力は、通常のプレイの表示のまま（REPLAY にせず）担当レーンを弾く。
        session.replay_lane_mask =
            Some(session.display_only_lane_mask.map(|display_only| !display_only));
        session.replay_player = Some(ReplayPlayer::new(sample.events.clone()));
        // 実プレイと同じく、DST_NOTE2 を持つプレイスキンでは見逃しノーツを落として描く。
        session.missed_note_fall = document.note.as_ref().is_some_and(|note| note.dst2 != i32::MIN);
        let target = sample.target(session.scored_total_notes);
        let note_graphs = sample.cache.play_note_graphs.clone();
        let judge_graph =
            PlayJudgeGraphTracker::new(&sample.chart, &session.result_judgements, &note_graphs);
        Self {
            sample,
            profile,
            session,
            timing,
            target,
            queue: ScheduledSoundQueue::new(),
            next_us: 0,
            judge_graph,
            note_graphs,
            skin_events: Vec::new(),
        }
    }

    /// 譜面の時刻 `chart_us` にあたる画面の時刻。
    pub(super) fn scene_time_of_chart(&self, chart_us: i64) -> i64 {
        self.timing.chart_zero_us + chart_us
    }

    /// `scene_us` まで演奏を進める。時刻を戻すことはしない。
    pub(super) fn advance_to(&mut self, scene_us: i64) {
        while self.next_us <= scene_us {
            let at = self.next_us;
            self.next_us += STEP_US;
            if at < self.timing.clock_start_us() {
                continue;
            }
            let frame = advance_offline_play_session(
                &mut self.session,
                offline_output_frame(at),
                &mut self.queue,
            );
            // 音は鳴らさないので、予約は捨てる。
            drop(self.queue.drain_in_request_order());
            self.judge_graph.record(&self.session.result_judgements, &frame.judgements);
            self.skin_events.extend(frame.skin_events);
        }
        self.judge_graph
            .publish(Duration::from_micros(scene_us.max(0) as u64), &mut self.note_graphs);
    }

    /// `scene_us` の時点の描画 snapshot。前回の呼び出しより後のスキンのイベントを渡す。
    pub(super) fn snapshot(&mut self, scene_us: i64) -> RenderSnapshot {
        let session = &self.session;
        let mut snapshot = build_offline_play_snapshot(
            session,
            &self.sample.cache,
            OfflinePlayFrame {
                scene_us,
                timing: self.timing,
                best_ex_score: Some(self.sample.best_ex_score()),
                best_ghost: Some(&self.sample.ghost),
                target: self.target.as_ref(),
                bga_frames: &BgaFrameCatalog::new(),
                finish_us: None,
                fadeout_us: None,
            },
        );
        snapshot.player_name = PREVIEW_PLAYER_NAME.to_string();
        snapshot.table_text_primary = "SAMPLE TABLE".to_string();
        snapshot.table_text_secondary = "★12".to_string();
        snapshot.table_text_fallback = "★12".to_string();
        snapshot.target = TARGET.as_string();
        snapshot.play_note_graphs.clone_from(&self.note_graphs);
        let ln_policy = crate::ln_policy::score_ln_policy_for_chart(
            self.profile.play.ln_mode_policy,
            &self.sample.chart,
        );
        crate::screens::play_loop::apply_play_mode_to_snapshot(
            &mut snapshot,
            session_skin_attempt(Default::default(), session, 0),
            crate::storage::score_db::ScoreKey::with_options(
                self.sample.chart.identity.file_sha256,
                ln_policy,
                Default::default(),
                session.rule_mode,
            ),
            false,
            false,
            true,
        );
        snapshot.skin_events = std::mem::take(&mut self.skin_events);
        apply_fast_slow_display_filter(
            &mut snapshot,
            self.profile.judge.fast_slow_display_threshold_ms,
            self.profile.judge.fast_slow_display_scope,
        );
        snapshot
    }
}

fn note(id: u32, lane: Lane, kind: NoteKind, beat_eighth: i64) -> NoteEvent {
    NoteEvent {
        id: NoteId(id),
        lane,
        kind,
        tick: ChartTick(beat_eighth as u64 * u64::from(bmz_chart::timing::TICKS_PER_BEAT) / 2),
        sub_tick: 0,
        time: TimeUs(beat_eighth * BEAT_US / 2),
        sound: None,
        layered_sounds: Vec::new(),
        damage: None,
    }
}

/// 8分音符の番号で書く、架空の譜面の組み立て。
struct ChartBuilder {
    chart_notes: [Vec<NoteEvent>; LANE_COUNT],
    long_notes: Vec<LongNotePair>,
    /// レーンごとの、次にノーツを置ける8分音符の番号。
    free_from: [i64; LANE_COUNT],
    next_id: u32,
}

impl ChartBuilder {
    fn tap(&mut self, lane: Lane, eighth: i64) {
        if self.free_from[lane.index()] > eighth {
            return;
        }
        self.next_id += 1;
        self.chart_notes[lane.index()].push(note(self.next_id, lane, NoteKind::Tap, eighth));
        self.free_from[lane.index()] = eighth + 1;
    }

    fn long(&mut self, lane: Lane, start: i64, end: i64) {
        self.next_id += 2;
        let head = note(self.next_id - 1, lane, NoteKind::LongStart, start);
        let tail = note(self.next_id, lane, NoteKind::LongEnd, end);
        self.long_notes.push(LongNotePair {
            lane,
            style: LongNoteStyle::ChannelPair,
            mode: None,
            start_note_id: head.id,
            end_note_id: tail.id,
            start_tick: head.tick,
            start_sub_tick: 0,
            end_tick: tail.tick,
            end_sub_tick: 0,
            start_time: head.time,
            end_time: tail.time,
            sound: None,
        });
        self.chart_notes[lane.index()].extend([head, tail]);
        // 長押しの前後には、同じレーンのノーツを置かない。
        self.free_from[lane.index()] = end + 2;
    }
}

/// 鍵盤数に合わせた、約10秒の譜面。
fn sample_chart(key_mode: KeyMode) -> PlayableChart {
    let (scratches, keys): (Vec<Lane>, Vec<Lane>) =
        key_mode.active_lanes().iter().copied().partition(|lane| lane.is_scratch_or_wheel());
    let count = keys.len().max(1);
    let key = |index: usize| keys[index % count];
    // 鍵盤が多いときは飛ばして置き、幅全体にノーツが出るようにする。
    let stride = if count > 9 { 5 } else { 1 };
    let mut builder = ChartBuilder {
        chart_notes: std::array::from_fn(|_| Vec::new()),
        long_notes: Vec::new(),
        free_from: [0; LANE_COUNT],
        next_id: 0,
    };
    // 長押しを先に置く。(鍵盤の番号, 始点, 終点)
    let longs = [(1, 8, 12), (count.saturating_sub(2), 16, 20), (2, 25, 31), (0, 34, 38)];
    let mut long_lanes = Vec::new();
    for (index, start, end) in longs {
        let lane = key(index);
        if !long_lanes.contains(&lane) || builder.free_from[lane.index()] <= start {
            builder.long(lane, start, end);
            long_lanes.push(lane);
        }
    }
    // 長押しが後ろから塞ぐレーンは、始点の手前も空ける。
    let held: Vec<(Lane, i64, i64)> = builder
        .long_notes
        .iter()
        .map(|long| {
            let eighth = |time: TimeUs| time.0 / (BEAT_US / 2);
            (long.lane, eighth(long.start_time), eighth(long.end_time))
        })
        .collect();
    builder.free_from = [0; LANE_COUNT];
    let blocked = |lane: Lane, eighth: i64| {
        held.iter().any(|&(held_lane, start, end)| {
            held_lane == lane && eighth >= start - 1 && eighth <= end + 1
        })
    };
    for eighth in 4..=44 {
        let index = eighth as usize * stride;
        if !blocked(key(index), eighth) {
            builder.tap(key(index), eighth);
        }
        // 2拍ごとに同時押し。
        if eighth % 4 == 0 {
            let other = key(index + count / 2);
            if !blocked(other, eighth) {
                builder.tap(other, eighth);
            }
        }
        if eighth % 8 == 6 && !scratches.is_empty() {
            builder.tap(scratches[eighth as usize / 8 % scratches.len()], eighth);
        }
    }
    for notes in &mut builder.chart_notes {
        notes.sort_by_key(|note| (note.time, note.id.0));
    }
    let total_notes =
        builder.chart_notes.iter().flatten().filter(|note| note.kind.is_scored_head()).count()
            as u32;
    let bar_lines = (0..=MEASURES)
        .map(|measure| BarLine {
            measure,
            tick: ChartTick(u64::from(measure * bmz_chart::timing::TICKS_PER_MEASURE)),
            sub_tick: 0,
            time: TimeUs(i64::from(measure) * 4 * BEAT_US),
        })
        .collect();
    PlayableChart {
        identity: ChartIdentity { file_md5: [0; 16], file_sha256: [0; 32] },
        metadata: ChartMetadata {
            title: "SAMPLE SONG".to_string(),
            subtitle: "[PREVIEW]".to_string(),
            artist: "SAMPLE ARTIST".to_string(),
            genre: "SAMPLE GENRE".to_string(),
            difficulty_name: "ANOTHER".to_string(),
            play_level: "12".to_string(),
            judge_rank: Some(2),
            judge_rank_spec: Some(JudgeRankSpec { value: 2, kind: JudgeRankKind::BmsRank }),
            initial_bpm: BPM,
            // 途中の場面でゲージが満タンにならない大きさ。
            total: Some(100.0),
            key_mode,
            ..ChartMetadata::default()
        },
        lane_notes: builder.chart_notes,
        long_notes: builder.long_notes,
        bgm_events: Vec::new(),
        bga_events: Vec::new(),
        timing_events: Vec::new(),
        scroll_events: Vec::new(),
        speed_events: Vec::new(),
        judge_rank_events: Vec::new(),
        bgm_volume_events: Vec::new(),
        key_volume_events: Vec::new(),
        text_events: Vec::new(),
        bga_opacity_events: Vec::new(),
        bga_argb_events: Vec::new(),
        swbga_definitions: Vec::new(),
        bga_keybound_events: Vec::new(),
        bga_asset_by_bmp_key: Default::default(),
        bar_lines,
        sounds: Vec::new(),
        bga_assets: Vec::new(),
        total_notes,
        end_time: TimeUs(i64::from(MEASURES) * 4 * BEAT_US),
    }
}

/// `source` の鍵盤数のレーンを、決まったずれで弾く入力。
fn sample_events(chart: &PlayableChart, source: KeyMode) -> Vec<ReplayEvent> {
    let mut events = Vec::new();
    let mut struck = 0usize;
    for &lane in source.active_lanes() {
        let notes = chart.notes_for_lane(lane);
        let scratch = lane.is_scratch_or_wheel().then_some(ScratchDirection::Up);
        let event = |kind, time| ReplayEvent {
            applied_after: None,
            lane,
            kind,
            time: TimeUs(time),
            device_kind: InputDeviceKind::Keyboard,
            scratch_direction: scratch,
        };
        for (index, note) in notes.iter().enumerate() {
            let next = notes.get(index + 1).map(|next| next.time.0);
            match note.kind {
                NoteKind::Tap => {
                    let offset = TIMING_OFFSETS_MS[struck % TIMING_OFFSETS_MS.len()] * 1_000;
                    struck += 1;
                    let press = note.time.0 + offset;
                    events.push(event(InputKind::Press, press));
                    // 次のノーツを押す前に離す。
                    let release =
                        next.map_or(press + 90_000, |next| (next - 70_000).min(press + 90_000));
                    events.push(event(InputKind::Release, release));
                }
                // 長押しは始点と終点ちょうどに押して離す。
                NoteKind::LongStart => events.push(event(InputKind::Press, note.time.0)),
                NoteKind::LongEnd => events.push(event(InputKind::Release, note.time.0)),
                _ => {}
            }
        }
    }
    events.sort_by_key(|event| event.time);
    events
}
