//! 曲ごとの譜面（`PlayableChart`）を、時刻をずらして1本の譜面へ合成する。
//!
//! 合成した譜面は通常の譜面と同じ経路で遊ぶので、判定・ゲージ・スキン・結果画面は
//! セット全体にそのまま働く。
//!
//! - 曲ごとの時刻はそのまま保ち、セット時刻 = 譜面時刻 + offset。
//! - 鍵盤を持つのは、2つの譜面交代位置の間にいる1曲だけ。それ以外の曲の叩くノーツは
//!   背景音（BGM イベント）に移し、キー音が1回だけ鳴るようにする。
//! - ロングノーツが交代位置・使う区間の端をまたぐときは、黙って削らずエラーにする。
//! - 譜面の見た目の速さ（tick）は、鍵盤を持つ曲の tick を窓ごとにつなぎ直して保つ。
//!   音の資源（`SoundAssetRef`）は曲ごとの絶対パス・書庫内の仮想パスのまま持ち越す。

use std::collections::HashMap;

use bmz_chart::model::{
    BarLine, BgaAssetId, BgaAssetRef, BgaEvent, BgaEventKind, ChartMetadata, ChartSourceFormat,
    JudgeRankKind, JudgeRankSpec, LongNotePair, NoteEvent, NoteKind, PlayableChart, ScrollEvent,
    SoundAssetRef, SoundEvent, SpeedEvent, TimingEvent, TimingEventKind,
};
use bmz_chart::timing::{IMPORT_TICK_SCALE, TICKS_PER_BEAT, TimingMap};
use bmz_core::chart::ChartIdentity;
use bmz_core::ids::{NoteId, SoundId};
use bmz_core::lane::{LANE_COUNT, Lane};
use bmz_core::time::{ChartTick, TimeUs};

use crate::issue::{Issue, IssueKind};
use crate::plan::{JudgeRule, Layout, MixPlan, MixTransition, TransitionType, hex};

const US_PER_MS: i64 = 1000;
const SCALE: i128 = IMPORT_TICK_SCALE as i128;

/// 合成の結果。
#[derive(Debug, Clone)]
pub struct CompiledMix {
    /// 通常の譜面として遊べる、セット全体で1本の譜面。
    pub chart: PlayableChart,
    pub layout: Layout,
    pub tracks: Vec<CompiledTrack>,
    pub transitions: Vec<MixTransition>,
    /// セット全体のノーツ数から決めた既定 TOTAL に掛ける倍率（適用はゲージ側）。
    pub total_scale: f64,
    pub no_bga: bool,
    /// 遊ぶ内容の識別（64桁の16進）。記録はこの単位で分ける。
    pub identity: String,
    /// 始められるが、知っておくべき点。
    pub warnings: Vec<Issue>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledTrack {
    pub start_ms: i64,
    pub end_ms: i64,
    pub offset_ms: i64,
    /// 曲ごとの音量補正と `#VOLWAV`。つなぎの音量カーブはここへ掛ける。
    pub static_gain: f32,
    /// この曲の音は `SoundId(sound_base) ..= SoundId(sound_base + sound_count - 1)`。
    pub sound_base: u32,
    pub sound_count: u32,
    /// 鍵盤を持つ区間（セット時刻 ms。`until` は含まない）。
    pub playable_from_ms: i64,
    pub playable_until_ms: i64,
}

impl CompiledMix {
    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    /// 音 ID が、どの曲の音か。
    pub fn track_of_sound(&self, sound: SoundId) -> Option<usize> {
        self.tracks.iter().position(|t| {
            sound.0 >= t.sound_base && sound.0 < t.sound_base.saturating_add(t.sound_count)
        })
    }

    /// セット時刻 `set_ms` に鍵盤を持つ曲。
    pub fn owner_at(&self, set_ms: i64) -> usize {
        self.layout.owner_at(set_ms)
    }

    /// 曲 `track` の、セット時刻 `set_ms` での音量係数。
    ///
    /// 曲ごとの固定の音量に、前後のつなぎの減衰を掛けたもの。フェード・カットで
    /// 出ていった後は 0。鳴らし始めの音量と、鳴っている音の音量の両方へ毎フレーム使う。
    pub fn gain(&self, track: usize, set_ms: i64) -> f32 {
        let Some(info) = self.tracks.get(track) else {
            return 1.0;
        };
        let mut gain = f64::from(info.static_gain);
        if track > 0 {
            let join = &self.transitions[track - 1];
            let fade = join.incoming_fade_ms();
            if fade > 0 && set_ms < info.start_ms + fade {
                gain *= join.incoming((set_ms - info.start_ms) as f64 / fade as f64);
            }
        }
        if track + 1 < self.tracks.len() {
            let join = &self.transitions[track];
            let end = info.end_ms;
            match join.kind {
                TransitionType::Blend => {
                    let next_start = self.tracks[track + 1].start_ms;
                    let fade = (end - next_start).max(1);
                    if set_ms >= end {
                        gain = 0.0;
                    } else if set_ms > next_start {
                        gain *= join.outgoing((set_ms - next_start) as f64 / fade as f64);
                    }
                }
                TransitionType::FadeOut => {
                    let fade = join.outgoing_fade_ms().max(1);
                    if set_ms >= end {
                        gain = 0.0;
                    } else if set_ms > end - fade {
                        gain *= join.outgoing((set_ms - (end - fade)) as f64 / fade as f64);
                    }
                }
                TransitionType::Cut | TransitionType::FadeIn => {
                    let release = crate::plan::CUT_RELEASE_MS;
                    if set_ms >= end + release {
                        gain = 0.0;
                    } else if set_ms > end {
                        gain *= 1.0 - (set_ms - end) as f64 / release as f64;
                    }
                }
            }
        }
        gain.max(0.0) as f32
    }
}

/// セット `plan` を、読み込み済みの譜面 `charts`（曲と同じ順）から合成する。
///
/// 始められない問題（エラー）があると `Err` に全ての問題（警告を含む）を返す。
pub fn compile(plan: &MixPlan, charts: &[PlayableChart]) -> Result<CompiledMix, Vec<Issue>> {
    let shape: Vec<Issue> = plan.validate();
    if shape.iter().any(Issue::is_error) {
        return Err(shape);
    }
    if charts.len() != plan.tracks.len() {
        return Err(vec![Issue::error(IssueKind::ChartCountMismatch {
            expected: plan.tracks.len(),
            actual: charts.len(),
        })]);
    }
    let mut issues = Vec::new();
    for (i, (track, chart)) in plan.tracks.iter().zip(charts).enumerate() {
        let actual = hex(&chart.identity.file_sha256);
        if !actual.eq_ignore_ascii_case(&track.sha256) {
            issues.push(
                Issue::error(IssueKind::ChartIdentityMismatch {
                    expected: track.sha256.to_ascii_lowercase(),
                    actual,
                })
                .at_track(i),
            );
        }
        if chart.metadata.key_mode != plan.key_mode {
            issues.push(
                Issue::error(IssueKind::KeyModeMismatch {
                    set: plan.key_mode,
                    chart: chart.metadata.key_mode,
                })
                .at_track(i),
            );
        }
        if chart.metadata.has_conditional() {
            issues.push(Issue::error(IssueKind::UnsupportedConditional).at_track(i));
        }
    }
    if issues.iter().any(Issue::is_error) {
        return Err(issues);
    }

    // 終わりを開けた曲は、最後の内容までを使う。その時刻ちょうどのノーツは次の曲へ
    // 渡す位置に乗ってしまうので、1ms 余分に取る。
    let chart_ends: Vec<i64> = charts.iter().map(|c| content_end_ms(c) + 1).collect();
    let layout = plan.layout(&chart_ends);
    let transitions = plan.effective_transitions();
    let ctxs = build_ctxs(plan, charts, &layout, &chart_ends);
    let mut builder = Builder::new(!plan.no_bga);
    for i in 0..ctxs.len() {
        builder.track(&ctxs, i, &mut issues);
    }

    if builder.scored_heads() == 0 {
        issues.push(Issue::error(IssueKind::NoPlayableNotes));
    }
    if issues.iter().any(Issue::is_error) {
        return Err(issues);
    }

    let (chart, tracks) = builder.finish(plan, &ctxs, &layout, &mut issues);
    Ok(CompiledMix {
        chart,
        layout,
        tracks,
        transitions,
        total_scale: plan.total_scale,
        no_bga: plan.no_bga,
        identity: plan.identity_hash(),
        warnings: issues,
    })
}

/// 音・ノーツ・BGA のどれかがある最後の譜面時刻（ms）。
pub fn content_end_ms(chart: &PlayableChart) -> i64 {
    let notes = chart.lane_notes.iter().flatten().map(|n| n.time.0);
    let longs = chart.long_notes.iter().map(|p| p.end_time.0);
    let bgm = chart.bgm_events.iter().map(|e| e.time.0);
    let bga = chart
        .bga_events
        .iter()
        .filter(|e| {
            matches!(e.kind, BgaEventKind::Base | BgaEventKind::Layer | BgaEventKind::Layer2)
        })
        .map(|e| e.time.0);
    notes.chain(longs).chain(bgm).chain(bga).max().unwrap_or(0).div_euclid(US_PER_MS)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PairDecision {
    Playable,
    Background,
    Skip,
}

/// 曲ごとの合成用の状態。
struct TrackCtx<'a> {
    chart: &'a PlayableChart,
    map: TimingMap,
    off_us: i64,
    /// 譜面の tick（`tick * 1e6 + sub`）へ足すと合成後の tick になる量。
    off_ticks: i128,
    in_ms: i64,
    out_ms: i64,
    from: i64,
    until: i64,
    /// 鍵盤を持つ窓（セット時刻 µs）。窓の長さは譜面側でも同じ。
    win_start_us: i64,
    win_end_us: i64,
    sound_base: u32,
    sound_count: u32,
    bga_base: u32,
}

impl TrackCtx<'_> {
    fn set_us(&self, chart_us: i64) -> i64 {
        chart_us + self.off_us
    }

    /// 窓の頭・終わりの譜面時刻（µs）。
    fn c_start(&self) -> i64 {
        self.win_start_us - self.off_us
    }

    fn c_end(&self) -> i64 {
        self.win_end_us - self.off_us
    }

    fn in_range(&self, chart_us: i64) -> bool {
        let ms = chart_us.div_euclid(US_PER_MS);
        ms >= self.in_ms && ms <= self.out_ms
    }

    fn owns_ms(&self, set_ms: i64) -> bool {
        set_ms >= self.from && set_ms < self.until
    }

    fn owns_us(&self, chart_us: i64) -> bool {
        self.owns_ms(self.set_us(chart_us).div_euclid(US_PER_MS))
    }

    /// 譜面時刻 `chart_us` の tick（小数）。曲の頭より前は最初の BPM で延長する。
    fn tick_at(&self, chart_us: i64) -> f64 {
        if chart_us < 0 {
            chart_us as f64 * self.map.initial_bpm * f64::from(TICKS_PER_BEAT) / 60_000_000.0
        } else {
            self.map.time_to_tick_f64(TimeUs(chart_us))
        }
    }

    fn merged_tick(&self, tick: ChartTick, sub_tick: u32) -> (ChartTick, u32) {
        let scaled = i128::from(tick.0) * SCALE + i128::from(sub_tick) + self.off_ticks;
        split_scaled(scaled)
    }

    fn sound(&self, id: SoundId) -> SoundId {
        SoundId(self.sound_base + id.0)
    }
}

fn split_scaled(scaled: i128) -> (ChartTick, u32) {
    let clamped = scaled.max(0);
    (ChartTick((clamped / SCALE) as u64), (clamped % SCALE) as u32)
}

fn round_scaled(ticks: f64) -> i128 {
    (ticks * SCALE as f64).round() as i128
}

fn build_ctxs<'a>(
    plan: &MixPlan,
    charts: &'a [PlayableChart],
    layout: &Layout,
    ends: &[i64],
) -> Vec<TrackCtx<'a>> {
    let n = charts.len();
    let mut ctxs: Vec<TrackCtx<'a>> = Vec::with_capacity(n);
    let mut sound_base = 0_u32;
    let mut bga_base = 0_u32;
    for (i, chart) in charts.iter().enumerate() {
        let track = &plan.tracks[i];
        let in_ms = track.in_ms.max(0);
        let out_ms = track.resolved_out_ms(ends[i]);
        let off_us = layout.offset[i] * US_PER_MS;
        let win_start_us = if i == 0 { 0 } else { layout.handoff[i - 1] * US_PER_MS };
        let win_end_us =
            if i + 1 < n { layout.handoff[i] * US_PER_MS } else { layout.end[i] * US_PER_MS };
        let map =
            TimingMap::from_chart_timing_events(chart.metadata.initial_bpm, &chart.timing_events);
        let sound_count = chart
            .sounds
            .iter()
            .map(|s| s.id.0)
            .chain(chart.bgm_events.iter().map(|e| e.sound.0))
            .chain(chart.lane_notes.iter().flatten().flat_map(|n| n.sounds().map(|s| s.0)))
            .max()
            .map_or(0, |max| max + 1);
        let mut ctx = TrackCtx {
            chart,
            map,
            off_us,
            off_ticks: 0,
            in_ms,
            out_ms,
            from: layout.playable_from(i),
            until: layout.playable_until(i),
            win_start_us,
            win_end_us,
            sound_base,
            sound_count,
            bga_base,
        };
        // 合成後の tick を窓の頭でつなぐ。最初の曲は、セット時刻 0 を tick 0 にする。
        let here = round_scaled(ctx.tick_at(ctx.c_start()));
        let merged_start = match ctxs.last() {
            None => 0,
            Some(prev) => round_scaled(prev.tick_at(win_start_us - prev.off_us)) + prev.off_ticks,
        };
        ctx.off_ticks = merged_start - here;
        sound_base += sound_count;
        bga_base += chart.bga_assets.iter().map(|a| a.id.0 + 1).max().unwrap_or(0);
        ctxs.push(ctx);
    }
    ctxs
}

fn is_long_kind(kind: NoteKind) -> bool {
    matches!(
        kind,
        NoteKind::LongStart | NoteKind::LongEnd | NoteKind::DummyLongStart | NoteKind::DummyLongEnd
    )
}

fn remap_note(ctx: &TrackCtx, note: &NoteEvent, id: NoteId) -> NoteEvent {
    let (tick, sub_tick) = ctx.merged_tick(note.tick, note.sub_tick);
    NoteEvent {
        id,
        lane: note.lane,
        kind: note.kind,
        tick,
        sub_tick,
        time: TimeUs(ctx.set_us(note.time.0)),
        sound: note.sound.map(|s| ctx.sound(s)),
        layered_sounds: note.layered_sounds.iter().map(|s| ctx.sound(*s)).collect(),
        damage: note.damage,
    }
}

fn bgm_at(ctx: &TrackCtx, note: &NoteEvent, sound: SoundId) -> SoundEvent {
    let (tick, sub_tick) = ctx.merged_tick(note.tick, note.sub_tick);
    SoundEvent { tick, sub_tick, time: TimeUs(ctx.set_us(note.time.0)), sound: ctx.sound(sound) }
}

struct Builder {
    lane_notes: [Vec<NoteEvent>; LANE_COUNT],
    long_notes: Vec<LongNotePair>,
    bgm: Vec<SoundEvent>,
    bga: Vec<BgaEvent>,
    timing: Vec<TimingEvent>,
    scroll: Vec<ScrollEvent>,
    speed: Vec<SpeedEvent>,
    /// (セット時刻 µs, tick, sub_tick)
    bar_lines: Vec<(i64, ChartTick, u32)>,
    next_note: u32,
    with_bga: bool,
}

impl Builder {
    fn new(with_bga: bool) -> Self {
        Self {
            lane_notes: std::array::from_fn(|_| Vec::new()),
            long_notes: Vec::new(),
            bgm: Vec::new(),
            bga: Vec::new(),
            timing: Vec::new(),
            scroll: Vec::new(),
            speed: Vec::new(),
            bar_lines: Vec::new(),
            next_note: 0,
            with_bga,
        }
    }

    fn scored_heads(&self) -> usize {
        self.lane_notes.iter().flatten().filter(|n| n.kind.is_scored_head()).count()
    }

    fn alloc_note(&mut self) -> NoteId {
        let id = NoteId(self.next_note);
        self.next_note += 1;
        id
    }

    fn track(&mut self, ctxs: &[TrackCtx], i: usize, issues: &mut Vec<Issue>) {
        let ctx = &ctxs[i];
        self.notes(ctx, i, issues);
        self.bgm_events(ctx);
        self.timing_events(ctx, i);
        self.scroll_events(ctx, i);
        self.bar_lines(ctx, i);
        if self.with_bga {
            self.bga_events(ctx, i);
        }
    }

    fn notes(&mut self, ctx: &TrackCtx, i: usize, issues: &mut Vec<Issue>) {
        let chart = ctx.chart;

        // スクラッチのフリーゾーンは扱わない。使う区間にあるときだけ知らせる。
        if chart
            .metadata
            .free_zones
            .iter()
            .any(|zone| ctx.in_range(zone.start_time.0) || ctx.in_range(zone.end_time.0))
        {
            issues.push(Issue::error(IssueKind::UnsupportedFreeZone).at_track(i));
            return;
        }

        let starts = chart.long_note_starts();
        let mut by_id: HashMap<(Lane, NoteId), &NoteEvent> = HashMap::new();
        for lane in Lane::ALL {
            for note in &chart.lane_notes[lane.index()] {
                by_id.entry((lane, note.id)).or_insert(note);
            }
        }

        // ロングノーツは対ごとに決める。
        for pair in &chart.long_notes {
            let s_set = ctx.set_us(pair.start_time.0).div_euclid(US_PER_MS);
            let e_set = ctx.set_us(pair.end_time.0).div_euclid(US_PER_MS);
            let start_owned = ctx.owns_ms(s_set);
            let end_owned = e_set >= ctx.from && e_set <= ctx.until;
            let inside = ctx.in_range(pair.start_time.0) && ctx.in_range(pair.end_time.0);
            let playable = start_owned && end_owned && inside;
            let decision = if starts.is_dummy(pair) {
                if playable { PairDecision::Playable } else { PairDecision::Skip }
            } else if start_owned || end_owned {
                if playable {
                    PairDecision::Playable
                } else {
                    let kind = if start_owned && end_owned {
                        IssueKind::LongNoteCrossesRange
                    } else {
                        IssueKind::LongNoteCrossesHandoff
                    };
                    issues.push(Issue::error(kind).at_track(i).at_set_time(s_set));
                    PairDecision::Skip
                }
            } else if ctx.in_range(pair.start_time.0) {
                PairDecision::Background
            } else {
                PairDecision::Skip
            };
            let start = by_id.get(&(pair.lane, pair.start_note_id)).copied();
            let end = by_id.get(&(pair.lane, pair.end_note_id)).copied();
            let (Some(start), Some(end)) = (start, end) else {
                continue;
            };
            match decision {
                PairDecision::Playable => {
                    let start_id = self.alloc_note();
                    let end_id = self.alloc_note();
                    let (st, ss) = ctx.merged_tick(pair.start_tick, pair.start_sub_tick);
                    let (et, es) = ctx.merged_tick(pair.end_tick, pair.end_sub_tick);
                    // 曲ごとの LN の種類を保つ。譜面に書かれていない曲は、プレイヤー設定に任せる。
                    let mode = pair.mode.or(chart
                        .metadata
                        .long_note_mode_defined
                        .then_some(chart.metadata.long_note_mode));
                    self.long_notes.push(LongNotePair {
                        lane: pair.lane,
                        style: pair.style,
                        mode,
                        start_note_id: start_id,
                        end_note_id: end_id,
                        start_tick: st,
                        start_sub_tick: ss,
                        end_tick: et,
                        end_sub_tick: es,
                        start_time: TimeUs(ctx.set_us(pair.start_time.0)),
                        end_time: TimeUs(ctx.set_us(pair.end_time.0)),
                        sound: pair.sound.map(|s| ctx.sound(s)),
                    });
                    self.lane_notes[pair.lane.index()].push(remap_note(ctx, start, start_id));
                    self.lane_notes[pair.lane.index()].push(remap_note(ctx, end, end_id));
                }
                PairDecision::Background => {
                    // 始点の音だけが鳴る（終点の音は元の譜面でも鳴らさない）
                    if ctx.in_range(start.time.0) {
                        for sound in start.sounds() {
                            self.bgm.push(bgm_at(ctx, start, sound));
                        }
                    }
                }
                PairDecision::Skip => {}
            }
        }

        // ロングノーツ以外
        for lane in Lane::ALL {
            for note in &chart.lane_notes[lane.index()] {
                if is_long_kind(note.kind) || !ctx.in_range(note.time.0) {
                    continue;
                }
                let owned = ctx.owns_us(note.time.0);
                if !owned {
                    // 鍵盤を持たない曲の叩くノーツは背景音にする。ほかの種類は音を持たない。
                    if note.kind == NoteKind::Tap {
                        for sound in note.sounds() {
                            self.bgm.push(bgm_at(ctx, note, sound));
                        }
                    }
                    continue;
                }
                if note.kind == NoteKind::FreeZoneEnd {
                    continue;
                }
                let id = self.alloc_note();
                self.lane_notes[lane.index()].push(remap_note(ctx, note, id));
            }
        }
    }

    fn bgm_events(&mut self, ctx: &TrackCtx) {
        for event in &ctx.chart.bgm_events {
            if !ctx.in_range(event.time.0) {
                continue;
            }
            let (tick, sub_tick) = ctx.merged_tick(event.tick, event.sub_tick);
            self.bgm.push(SoundEvent {
                tick,
                sub_tick,
                time: TimeUs(ctx.set_us(event.time.0)),
                sound: ctx.sound(event.sound),
            });
        }
    }

    /// 窓の頭の位置（合成後の tick と セット時刻 µs）。
    fn window_start(ctx: &TrackCtx) -> (ChartTick, u32, TimeUs) {
        let scaled = round_scaled(ctx.tick_at(ctx.c_start())) + ctx.off_ticks;
        let (tick, sub) = split_scaled(scaled);
        (tick, sub, TimeUs(ctx.win_start_us))
    }

    fn timing_events(&mut self, ctx: &TrackCtx, i: usize) {
        let (c_start, c_end) = (ctx.c_start(), ctx.c_end());
        let (m_tick, m_sub, m_time) = Self::window_start(ctx);
        if i > 0 {
            // 曲の頭の BPM と、STOP の途中ならその残り
            self.timing.push(TimingEvent {
                tick: m_tick,
                sub_tick: m_sub,
                time: m_time,
                kind: TimingEventKind::BpmChange { bpm: ctx.map.bpm_at_time(TimeUs(c_start)) },
            });
            for event in &ctx.chart.timing_events {
                if let TimingEventKind::Stop { duration_us } = event.kind {
                    let remaining = event.time.0 + duration_us - c_start;
                    if event.time.0 < c_start && remaining > 0 {
                        self.timing.push(TimingEvent {
                            tick: m_tick,
                            sub_tick: m_sub,
                            time: m_time,
                            kind: TimingEventKind::Stop {
                                duration_us: remaining.min(c_end - c_start),
                            },
                        });
                    }
                }
            }
        }
        for event in &ctx.chart.timing_events {
            let t = event.time.0;
            if t <= c_start || t >= c_end {
                continue;
            }
            let kind = match event.kind {
                TimingEventKind::Stop { duration_us } => {
                    // 窓の終わりを越える STOP は、つなぎ目で切る
                    let duration_us = duration_us.min(c_end - t);
                    if duration_us <= 0 {
                        continue;
                    }
                    TimingEventKind::Stop { duration_us }
                }
                other => other,
            };
            let (tick, sub_tick) = ctx.merged_tick(event.tick, event.sub_tick);
            self.timing.push(TimingEvent { tick, sub_tick, time: TimeUs(ctx.set_us(t)), kind });
        }
    }

    fn scroll_events(&mut self, ctx: &TrackCtx, i: usize) {
        let (c_start, c_end) = (ctx.c_start(), ctx.c_end());
        let (m_tick, _, m_time) = Self::window_start(ctx);
        let carried = ctx
            .chart
            .scroll_events
            .iter()
            .filter(|e| e.time.0 <= c_start)
            .max_by_key(|e| e.time)
            .map_or(1.0, |e| e.factor);
        if i > 0 || carried != 1.0 {
            self.scroll.push(ScrollEvent { tick: m_tick, time: m_time, factor: carried });
        }
        for event in &ctx.chart.scroll_events {
            if event.time.0 > c_start && event.time.0 < c_end {
                self.scroll.push(ScrollEvent {
                    tick: ctx.merged_tick(event.tick, 0).0,
                    time: TimeUs(ctx.set_us(event.time.0)),
                    factor: event.factor,
                });
            }
        }
        let carried = ctx
            .chart
            .speed_events
            .iter()
            .filter(|e| e.time.0 <= c_start)
            .max_by_key(|e| e.time)
            .map_or(1.0, |e| e.factor);
        if i > 0 || carried != 1.0 {
            self.speed.push(SpeedEvent { tick: m_tick, time: m_time, factor: carried });
        }
        for event in &ctx.chart.speed_events {
            if event.time.0 > c_start && event.time.0 < c_end {
                self.speed.push(SpeedEvent {
                    tick: ctx.merged_tick(event.tick, 0).0,
                    time: TimeUs(ctx.set_us(event.time.0)),
                    factor: event.factor,
                });
            }
        }
    }

    fn bar_lines(&mut self, ctx: &TrackCtx, i: usize) {
        let first = self.bar_lines.len();
        for line in &ctx.chart.bar_lines {
            if ctx.in_range(line.time.0) && ctx.owns_us(line.time.0) {
                let (tick, sub) = ctx.merged_tick(line.tick, line.sub_tick);
                self.bar_lines.push((ctx.set_us(line.time.0), tick, sub));
            }
        }
        // 譜面が替わる所には小節線を引く
        if i > 0 && !self.bar_lines[first..].iter().any(|(t, _, _)| *t == ctx.win_start_us) {
            let (tick, sub, time) = Self::window_start(ctx);
            self.bar_lines.push((time.0, tick, sub));
        }
    }

    fn bga_events(&mut self, ctx: &TrackCtx, _i: usize) {
        let (c_start, c_end) = (ctx.c_start(), ctx.c_end());
        let (m_tick, _, m_time) = Self::window_start(ctx);
        let state_at = c_start.max(ctx.in_ms * US_PER_MS);
        let remap = |asset: Option<BgaAssetId>| asset.map(|a| BgaAssetId(a.0 + ctx.bga_base));
        // 窓の頭で、その曲がいま映しているものを出す
        for kind in
            [BgaEventKind::Base, BgaEventKind::Poor, BgaEventKind::Layer, BgaEventKind::Layer2]
        {
            if let Some(event) = ctx
                .chart
                .bga_events
                .iter()
                .filter(|e| e.kind == kind && e.time.0 <= state_at)
                .max_by_key(|e| e.time)
            {
                self.bga.push(BgaEvent {
                    tick: m_tick,
                    time: m_time,
                    asset: remap(event.asset),
                    kind,
                });
            }
        }
        for event in &ctx.chart.bga_events {
            if event.time.0 > state_at
                && event.time.0 < c_end
                && event.time.0.div_euclid(US_PER_MS) <= ctx.out_ms
            {
                self.bga.push(BgaEvent {
                    tick: ctx.merged_tick(event.tick, 0).0,
                    time: TimeUs(ctx.set_us(event.time.0)),
                    asset: remap(event.asset),
                    kind: event.kind,
                });
            }
        }
    }

    fn finish(
        mut self,
        plan: &MixPlan,
        ctxs: &[TrackCtx],
        layout: &Layout,
        issues: &mut Vec<Issue>,
    ) -> (PlayableChart, Vec<CompiledTrack>) {
        for notes in &mut self.lane_notes {
            notes.sort_by_key(|n| (n.time, n.tick, n.sub_tick, n.id));
        }
        self.long_notes.sort_by_key(|p| (p.start_time, p.lane.index()));
        self.bgm.sort_by_key(|e| (e.time, e.sound));
        self.bga.sort_by_key(|e| e.time);
        self.timing.sort_by_key(|e| (e.time, e.tick, e.sub_tick));
        self.scroll.sort_by_key(|e| e.time);
        self.speed.sort_by_key(|e| e.time);
        self.bar_lines.sort_by_key(|(t, _, _)| *t);
        let bar_lines: Vec<BarLine> = self
            .bar_lines
            .iter()
            .enumerate()
            .map(|(measure, (time, tick, sub_tick))| BarLine {
                measure: measure as u32,
                tick: *tick,
                sub_tick: *sub_tick,
                time: TimeUs(*time),
            })
            .collect();

        let total_notes = self.scored_heads() as u32;
        let lane_end = self.lane_notes.iter().flatten().map(|n| n.time.0).max().unwrap_or(0);
        let long_end = self.long_notes.iter().map(|p| p.end_time.0).max().unwrap_or(0);
        let end_time = if lane_end.max(long_end) > 0 {
            TimeUs(lane_end.max(long_end))
        } else {
            TimeUs(self.bgm.iter().map(|e| e.time.0).max().unwrap_or(0))
        };

        let mut sounds: Vec<SoundAssetRef> = Vec::new();
        let mut bga_assets: Vec<BgaAssetRef> = Vec::new();
        let mut isolated = std::collections::BTreeMap::new();
        let mut tracks = Vec::with_capacity(ctxs.len());
        for (i, ctx) in ctxs.iter().enumerate() {
            for sound in &ctx.chart.sounds {
                sounds.push(SoundAssetRef {
                    id: ctx.sound(sound.id),
                    path: sound.path.clone(),
                    slice: sound.slice,
                });
            }
            if self.with_bga {
                for asset in &ctx.chart.bga_assets {
                    bga_assets.push(BgaAssetRef {
                        id: BgaAssetId(asset.id.0 + ctx.bga_base),
                        path: asset.path.clone(),
                        kind: asset.kind,
                    });
                }
            }
            for (voice, source) in &ctx.chart.metadata.isolated_sound_sources {
                isolated.insert(voice + ctx.sound_base, source + ctx.sound_base);
            }
            let volwav = ctx.chart.metadata.volwav_percent;
            let volwav = if volwav > 0 && volwav < 100 {
                f64::from(bmz_chart::volume::volwav_factor(volwav))
            } else {
                1.0
            };
            let gain = 10f64.powf(plan.tracks[i].gain_db / 20.0) * volwav;
            tracks.push(CompiledTrack {
                start_ms: layout.start[i],
                end_ms: layout.end[i],
                offset_ms: layout.offset[i],
                static_gain: gain.clamp(0.0, 4.0) as f32,
                sound_base: ctx.sound_base,
                sound_count: ctx.sound_count,
                playable_from_ms: layout.playable_from(i),
                playable_until_ms: layout.playable_until(i),
            });
        }

        let rank = judge_rank(plan, ctxs, issues);
        let mut identity_md5 = [0_u8; 16];
        identity_md5.copy_from_slice(&md5::compute(plan.identity_text().as_bytes()).0);
        let mode_defined = ctxs.iter().all(|c| c.chart.metadata.long_note_mode_defined);
        let metadata = ChartMetadata {
            title: plan.name.clone(),
            subtitle: String::new(),
            artist: plan.author.clone(),
            initial_bpm: ctxs[0].map.bpm_at_time(TimeUs(ctxs[0].c_start())),
            key_mode: plan.key_mode,
            source_format: ChartSourceFormat::Unknown,
            judge_rank: Some(rank),
            judge_rank_spec: Some(JudgeRankSpec { value: rank, kind: JudgeRankKind::BmsRank }),
            long_note_mode: ctxs[0].chart.metadata.long_note_mode,
            long_note_mode_defined: mode_defined,
            has_bga: !bga_assets.is_empty(),
            isolated_sound_sources: isolated,
            ..ChartMetadata::default()
        };

        let chart = PlayableChart {
            identity: ChartIdentity { file_md5: identity_md5, file_sha256: plan.identity_digest() },
            metadata,
            lane_notes: self.lane_notes,
            long_notes: self.long_notes,
            bgm_events: self.bgm,
            bga_events: self.bga,
            timing_events: self.timing,
            scroll_events: self.scroll,
            speed_events: self.speed,
            judge_rank_events: Vec::new(),
            bgm_volume_events: Vec::new(),
            key_volume_events: Vec::new(),
            text_events: Vec::new(),
            bga_opacity_events: Vec::new(),
            bga_argb_events: Vec::new(),
            swbga_definitions: Vec::new(),
            bga_keybound_events: Vec::new(),
            bga_asset_by_bmp_key: HashMap::new(),
            bar_lines,
            sounds,
            bga_assets,
            total_notes,
            end_time,
        };
        (chart, tracks)
    }
}

/// セット全体の判定ランク（BMS `#RANK`: 0 = VERY HARD … 4 = VERY EASY）。
///
/// 平均・最も厳しいを選んだときは、各曲の `#RANK` から決める。`#DEFEXRANK` と BMSON の
/// 指定は換算せず NORMAL として数え、警告する。
fn judge_rank(plan: &MixPlan, ctxs: &[TrackCtx], issues: &mut Vec<Issue>) -> i32 {
    if let Some(rank) = plan.judge.fixed_rank() {
        return rank;
    }
    let mut ranks = Vec::with_capacity(ctxs.len());
    for (i, ctx) in ctxs.iter().enumerate() {
        let rank = match ctx.chart.metadata.judge_rank_spec {
            Some(JudgeRankSpec { value, kind: JudgeRankKind::BmsRank }) => value.clamp(0, 4),
            None => 2,
            Some(_) => {
                issues.push(Issue::warning(IssueKind::JudgeRankApproximated).at_track(i));
                2
            }
        };
        ranks.push(rank);
    }
    match plan.judge {
        JudgeRule::Strictest => ranks.iter().copied().min().unwrap_or(2),
        _ => {
            let sum: i32 = ranks.iter().sum();
            (f64::from(sum) / ranks.len().max(1) as f64).round() as i32
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bmz_chart::model::{BgaAssetKind, LongNoteMode, LongNoteStyle};
    use bmz_core::lane::KeyMode;

    use super::*;
    use crate::plan::{Curve, MixTrack};

    enum Ev {
        Bpm(f64),
        Stop(i64),
    }

    /// テスト用の譜面。時刻はミリ秒で書き、tick は BPM・STOP から求める。
    struct Chart {
        sha: u8,
        bpm: f64,
        events: Vec<(i64, Ev)>,
        taps: Vec<(Lane, i64)>,
        longs: Vec<(Lane, i64, i64, Option<LongNoteMode>)>,
        bgms: Vec<i64>,
        bars: Vec<i64>,
        bgas: Vec<(i64, BgaEventKind, Option<u32>)>,
        key_mode: KeyMode,
        rank: Option<JudgeRankSpec>,
    }

    impl Chart {
        fn new(sha: u8, bpm: f64) -> Self {
            Self {
                sha,
                bpm,
                events: Vec::new(),
                taps: Vec::new(),
                longs: Vec::new(),
                bgms: Vec::new(),
                bars: Vec::new(),
                bgas: Vec::new(),
                key_mode: KeyMode::K7,
                rank: None,
            }
        }

        fn tap(mut self, lane: Lane, ms: i64) -> Self {
            self.taps.push((lane, ms));
            self
        }

        fn long(mut self, lane: Lane, start: i64, end: i64) -> Self {
            self.longs.push((lane, start, end, None));
            self
        }

        /// 譜面時刻（ms）の tick。STOP の中は止まった tick。
        fn tick(&self, ms: i64) -> u64 {
            let (mut tick, mut time, mut bpm) = (0.0_f64, 0_i64, self.bpm);
            for (at, ev) in &self.events {
                if *at >= ms {
                    break;
                }
                tick += (*at - time) as f64 * bpm * 960.0 / 60_000.0;
                time = *at;
                match ev {
                    Ev::Bpm(b) => bpm = *b,
                    Ev::Stop(d) => time += d,
                }
            }
            if ms > time {
                tick += (ms - time) as f64 * bpm * 960.0 / 60_000.0;
            }
            tick.round() as u64
        }

        fn build(&self) -> PlayableChart {
            let mut next_id = 0_u32;
            let mut lane_notes: [Vec<NoteEvent>; LANE_COUNT] = std::array::from_fn(|_| Vec::new());
            let mut sounds = Vec::new();
            let sound = |sounds: &mut Vec<SoundAssetRef>| {
                let id = SoundId(sounds.len() as u32);
                sounds.push(SoundAssetRef {
                    id,
                    path: PathBuf::from(format!("song{}/{}.wav", self.sha, id.0)),
                    slice: None,
                });
                id
            };
            let note = |id: u32, lane: Lane, kind, ms: i64, sound: SoundId| NoteEvent {
                id: NoteId(id),
                lane,
                kind,
                tick: ChartTick(self.tick(ms)),
                sub_tick: 0,
                time: TimeUs(ms * 1000),
                sound: Some(sound),
                layered_sounds: Vec::new(),
                damage: None,
            };
            for (lane, ms) in &self.taps {
                let snd = sound(&mut sounds);
                lane_notes[lane.index()].push(note(next_id, *lane, NoteKind::Tap, *ms, snd));
                next_id += 1;
            }
            let mut long_notes = Vec::new();
            for (lane, start, end, mode) in &self.longs {
                let snd = sound(&mut sounds);
                let (sid, eid) = (next_id, next_id + 1);
                next_id += 2;
                lane_notes[lane.index()].push(note(sid, *lane, NoteKind::LongStart, *start, snd));
                let mut end_note = note(eid, *lane, NoteKind::LongEnd, *end, snd);
                end_note.sound = None;
                lane_notes[lane.index()].push(end_note);
                long_notes.push(LongNotePair {
                    lane: *lane,
                    style: LongNoteStyle::ChannelPair,
                    mode: *mode,
                    start_note_id: NoteId(sid),
                    end_note_id: NoteId(eid),
                    start_tick: ChartTick(self.tick(*start)),
                    start_sub_tick: 0,
                    end_tick: ChartTick(self.tick(*end)),
                    end_sub_tick: 0,
                    start_time: TimeUs(start * 1000),
                    end_time: TimeUs(end * 1000),
                    sound: Some(snd),
                });
            }
            let bgm_events: Vec<SoundEvent> = self
                .bgms
                .iter()
                .map(|ms| SoundEvent {
                    tick: ChartTick(self.tick(*ms)),
                    sub_tick: 0,
                    time: TimeUs(ms * 1000),
                    sound: sound(&mut sounds),
                })
                .collect();
            let timing_events = self
                .events
                .iter()
                .map(|(ms, ev)| TimingEvent {
                    tick: ChartTick(self.tick(*ms)),
                    sub_tick: 0,
                    time: TimeUs(ms * 1000),
                    kind: match ev {
                        Ev::Bpm(bpm) => TimingEventKind::BpmChange { bpm: *bpm },
                        Ev::Stop(d) => TimingEventKind::Stop { duration_us: d * 1000 },
                    },
                })
                .collect();
            let bga_events = self
                .bgas
                .iter()
                .map(|(ms, kind, asset)| BgaEvent {
                    tick: ChartTick(self.tick(*ms)),
                    time: TimeUs(ms * 1000),
                    asset: asset.map(BgaAssetId),
                    kind: *kind,
                })
                .collect();
            let bga_assets = self
                .bgas
                .iter()
                .filter_map(|(_, _, a)| *a)
                .max()
                .map(|max| {
                    (0..=max)
                        .map(|id| BgaAssetRef {
                            id: BgaAssetId(id),
                            path: PathBuf::from(format!("song{}/{id}.png", self.sha)),
                            kind: BgaAssetKind::Static,
                        })
                        .collect()
                })
                .unwrap_or_default();
            let bar_lines = self
                .bars
                .iter()
                .enumerate()
                .map(|(i, ms)| BarLine {
                    measure: i as u32,
                    tick: ChartTick(self.tick(*ms)),
                    sub_tick: 0,
                    time: TimeUs(ms * 1000),
                })
                .collect();
            let total_notes = (self.taps.len() + self.longs.len()) as u32;
            PlayableChart {
                identity: ChartIdentity { file_md5: [self.sha; 16], file_sha256: [self.sha; 32] },
                metadata: ChartMetadata {
                    initial_bpm: self.bpm,
                    key_mode: self.key_mode,
                    judge_rank_spec: self.rank,
                    ..ChartMetadata::default()
                },
                lane_notes,
                long_notes,
                bgm_events,
                bga_events,
                timing_events,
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
                bga_asset_by_bmp_key: HashMap::new(),
                bar_lines,
                sounds,
                bga_assets,
                total_notes,
                end_time: TimeUs(0),
            }
        }
    }

    fn plan_for(charts: &[&Chart]) -> MixPlan {
        let mut plan = MixPlan::new("test", KeyMode::K7);
        for chart in charts {
            plan.tracks.push(MixTrack::new(format!("{:02x}", chart.sha).repeat(32)));
        }
        plan.normalize_transitions();
        plan
    }

    fn lane_times(mix: &CompiledMix, lane: Lane) -> Vec<i64> {
        mix.chart.lane_notes[lane.index()].iter().map(|n| n.time.0 / 1000).collect()
    }

    fn bgm_times(mix: &CompiledMix) -> Vec<i64> {
        mix.chart.bgm_events.iter().map(|e| e.time.0 / 1000).collect()
    }

    fn errors(result: Result<CompiledMix, Vec<Issue>>) -> Vec<IssueKind> {
        result.expect_err("expected the set to be refused").into_iter().map(|i| i.kind).collect()
    }

    #[test]
    fn songs_are_shifted_onto_the_set_time_line() {
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000).tap(Lane::Key2, 4000);
        let b = Chart::new(2, 150.0).tap(Lane::Key1, 500).tap(Lane::Key3, 2500);
        let mut plan = plan_for(&[&a, &b]);
        plan.tracks[0].out_ms = Some(5000);
        plan.tracks[1].out_ms = Some(3000);
        plan.transitions[0].kind = TransitionType::Cut;
        plan.transitions[0].gap_ms = 1000;
        let mix = compile(&plan, &[a.build(), b.build()]).unwrap();

        // 2曲目は 5000 + 1000 ms から始まる
        assert_eq!(mix.layout.start, vec![0, 6000]);
        assert_eq!(lane_times(&mix, Lane::Key1), vec![1000, 6500]);
        assert_eq!(lane_times(&mix, Lane::Key2), vec![4000]);
        assert_eq!(lane_times(&mix, Lane::Key3), vec![8500]);
        assert_eq!(mix.chart.total_notes, 4);
        assert_eq!(mix.chart.end_time, TimeUs(8_500_000));
        assert!(mix.chart.bgm_events.is_empty());
    }

    #[test]
    fn the_notes_outside_the_used_range_are_left_out() {
        let a =
            Chart::new(1, 120.0).tap(Lane::Key1, 500).tap(Lane::Key1, 3000).tap(Lane::Key1, 9000);
        let mut plan = plan_for(&[&a]);
        plan.tracks[0].in_ms = 2000;
        plan.tracks[0].out_ms = Some(5000);
        let mix = compile(&plan, &[a.build()]).unwrap();
        // 途中から始めるので 2 秒の助走が付く
        assert_eq!(mix.layout.start, vec![2000]);
        assert_eq!(lane_times(&mix, Lane::Key1), vec![3000]);
        assert_eq!(mix.chart.total_notes, 1);
    }

    #[test]
    fn the_song_that_does_not_own_the_lanes_becomes_background_sound() {
        // 重なり 4 秒、交代は次の曲の頭の 2 秒後
        let a = Chart::new(1, 120.0)
            .tap(Lane::Key1, 7000) // 交代前 → 叩く
            .tap(Lane::Key2, 9000); // 交代後 → 背景音
        let b = Chart::new(2, 120.0)
            .tap(Lane::Key3, 1000) // set 7000: 交代前 → 背景音
            .tap(Lane::Key4, 2000) // set 8000: ちょうど交代 → 叩く
            .tap(Lane::Key5, 3000);
        let mut plan = plan_for(&[&a, &b]);
        plan.tracks[0].out_ms = Some(10_000);
        plan.transitions[0].overlap_ms = 4000;
        plan.transitions[0].handoff_ms = 2000;
        let mix = compile(&plan, &[a.build(), b.build()]).unwrap();

        assert_eq!(mix.layout.start, vec![0, 6000]);
        assert_eq!(mix.layout.handoff, vec![8000]);
        assert_eq!(lane_times(&mix, Lane::Key1), vec![7000]);
        assert!(lane_times(&mix, Lane::Key2).is_empty());
        assert!(lane_times(&mix, Lane::Key3).is_empty());
        assert_eq!(lane_times(&mix, Lane::Key4), vec![8000]);
        assert_eq!(lane_times(&mix, Lane::Key5), vec![9000]);
        assert_eq!(bgm_times(&mix), vec![7000, 9000]);
        assert_eq!(mix.chart.total_notes, 3);
    }

    #[test]
    fn every_key_sound_plays_exactly_once() {
        let a = Chart::new(1, 120.0)
            .tap(Lane::Key1, 1000)
            .tap(Lane::Key2, 7000)
            .tap(Lane::Key3, 9000)
            .long(Lane::Key4, 9500, 9800);
        let mut b =
            Chart::new(2, 120.0).tap(Lane::Key1, 500).tap(Lane::Key2, 1500).tap(Lane::Key3, 4000);
        b.bgms = vec![0, 6000];
        let mut plan = plan_for(&[&a, &b]);
        plan.tracks[0].out_ms = Some(10_000);
        plan.transitions[0].overlap_ms = 4000;
        plan.transitions[0].handoff_ms = 2000;
        let (ca, cb) = (a.build(), b.build());
        let source_sounds = ca.sounds.len() + cb.sounds.len();
        let mix = compile(&plan, &[ca, cb]).unwrap();

        let mut played: Vec<SoundId> = mix.chart.bgm_events.iter().map(|e| e.sound).collect();
        for note in mix.chart.lane_notes.iter().flatten() {
            if matches!(note.kind, NoteKind::Tap | NoteKind::LongStart) {
                played.extend(note.sounds());
            }
        }
        played.sort();
        let expected: Vec<SoundId> = (0..source_sounds as u32).map(SoundId).collect();
        assert_eq!(played, expected, "each source sound is triggered once, never twice");
        // 曲の音は別の名前空間に置かれる
        assert_eq!(mix.chart.sounds.len(), source_sounds);
        assert_eq!(mix.track_of_sound(SoundId(0)), Some(0));
        assert_eq!(mix.track_of_sound(SoundId(mix.tracks[1].sound_base)), Some(1));
        assert_eq!(mix.track_of_sound(SoundId(10_000)), None);
        let paths: Vec<_> = mix.chart.sounds.iter().map(|s| s.path.clone()).collect();
        assert!(paths.contains(&PathBuf::from("song1/0.wav")));
        assert!(paths.contains(&PathBuf::from("song2/0.wav")));
    }

    #[test]
    fn a_long_note_wholly_in_the_other_songs_region_plays_as_background() {
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000).long(Lane::Key2, 9000, 9500);
        let b = Chart::new(2, 120.0).tap(Lane::Key1, 4000);
        let mut plan = plan_for(&[&a, &b]);
        plan.tracks[0].out_ms = Some(10_000);
        plan.transitions[0].kind = TransitionType::Cut;
        // 交代は 10_000。9000-9500 は a が持つので叩く
        let mix = compile(&plan, &[a.build(), b.build()]).unwrap();
        assert_eq!(mix.chart.long_notes.len(), 1);

        // 2 曲目が先に鍵盤を取るよう、1 曲目を短くして b に交代させる
        let mut plan = plan_for(&[&a, &b]);
        plan.tracks[0].out_ms = Some(8000);
        plan.transitions[0].kind = TransitionType::Cut;
        let mix = compile(&plan, &[a.build(), b.build()]).unwrap();
        // 区間の外のロングノーツは出てこない
        assert!(mix.chart.long_notes.is_empty());

        // 重なりの中で b が鍵盤を持ち、a のロングノーツが完全にその中なら背景音になる
        let mut plan = plan_for(&[&a, &b]);
        plan.tracks[0].out_ms = Some(10_000);
        plan.transitions[0].overlap_ms = 4000;
        plan.transitions[0].handoff_ms = 0;
        let mix = compile(&plan, &[a.build(), b.build()]).unwrap();
        assert!(mix.chart.long_notes.is_empty());
        // 始点の音だけが背景音になる
        assert_eq!(bgm_times(&mix), vec![9000]);
    }

    #[test]
    fn a_long_note_crossing_the_hand_off_is_an_error() {
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000).long(Lane::Key2, 7000, 9000);
        let b = Chart::new(2, 120.0).tap(Lane::Key1, 4000);
        let mut plan = plan_for(&[&a, &b]);
        plan.tracks[0].out_ms = Some(10_000);
        plan.transitions[0].overlap_ms = 4000;
        plan.transitions[0].handoff_ms = 2000; // 交代は 8000: 7000-9000 をまたぐ
        let result = compile(&plan, &[a.build(), b.build()]);
        let issues = result.unwrap_err();
        let issue = issues.iter().find(|i| i.kind == IssueKind::LongNoteCrossesHandoff).unwrap();
        assert_eq!(issue.track, Some(0));
        assert_eq!(issue.set_time_ms, Some(7000));
        assert!(issue.is_error());
    }

    #[test]
    fn a_long_note_crossing_the_cut_is_an_error_even_without_overlap() {
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000).long(Lane::Key2, 9000, 12_000);
        let b = Chart::new(2, 120.0).tap(Lane::Key1, 4000);
        let mut plan = plan_for(&[&a, &b]);
        plan.tracks[0].out_ms = Some(10_000);
        plan.transitions[0].kind = TransitionType::Cut;
        let kinds = errors(compile(&plan, &[a.build(), b.build()]));
        assert!(kinds.contains(&IssueKind::LongNoteCrossesHandoff), "{kinds:?}");
    }

    #[test]
    fn a_long_note_crossing_the_end_of_the_last_songs_range_is_an_error() {
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000).long(Lane::Key2, 9000, 12_000);
        let mut plan = plan_for(&[&a]);
        plan.tracks[0].out_ms = Some(10_000);
        let kinds = errors(compile(&plan, &[a.build()]));
        assert!(kinds.contains(&IssueKind::LongNoteCrossesRange), "{kinds:?}");
        // 区間を LN の終点まで伸ばせば遊べる
        plan.tracks[0].out_ms = Some(12_000);
        assert!(compile(&plan, &[a.build()]).is_ok());
    }

    #[test]
    fn the_last_note_of_an_open_ended_song_is_still_played_at_a_cut() {
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000).tap(Lane::Key1, 2000);
        let b = Chart::new(2, 120.0).tap(Lane::Key1, 0);
        let mut plan = plan_for(&[&a, &b]);
        plan.transitions[0].kind = TransitionType::Cut;
        let mix = compile(&plan, &[a.build(), b.build()]).unwrap();
        assert_eq!(lane_times(&mix, Lane::Key1), vec![1000, 2000, 2001]);
        assert!(mix.chart.bgm_events.is_empty());
    }

    #[test]
    fn a_long_note_crossing_the_start_of_the_range_is_an_error() {
        let a = Chart::new(1, 120.0).long(Lane::Key2, 1000, 4000).tap(Lane::Key1, 5000);
        let mut plan = plan_for(&[&a]);
        plan.tracks[0].in_ms = 2000;
        let kinds = errors(compile(&plan, &[a.build()]));
        assert!(kinds.contains(&IssueKind::LongNoteCrossesRange), "{kinds:?}");
    }

    #[test]
    fn long_notes_inside_the_owned_region_keep_their_pair_and_mode() {
        let mut a = Chart::new(1, 120.0);
        a.longs.push((Lane::Key1, 1000, 2000, Some(LongNoteMode::Cn)));
        let mut b = Chart::new(2, 120.0);
        b.longs.push((Lane::Key1, 500, 1500, None));
        let mut plan = plan_for(&[&a, &b]);
        plan.tracks[0].out_ms = Some(5000);
        plan.transitions[0].kind = TransitionType::Cut;
        let mix = compile(&plan, &[a.build(), b.build()]).unwrap();

        assert_eq!(mix.chart.long_notes.len(), 2);
        assert_eq!(mix.chart.total_notes, 2);
        let first = &mix.chart.long_notes[0];
        assert_eq!(first.mode, Some(LongNoteMode::Cn));
        assert_eq!((first.start_time, first.end_time), (TimeUs(1_000_000), TimeUs(2_000_000)));
        let second = &mix.chart.long_notes[1];
        assert_eq!(second.mode, None);
        assert_eq!(second.start_time, TimeUs(5_500_000));
        // 対の ID が実際のノーツを指し、ID は重ならない
        let ids: Vec<_> = mix.chart.lane_notes.iter().flatten().map(|n| n.id).collect();
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(ids.len(), unique.len());
        for pair in &mix.chart.long_notes {
            let lane = &mix.chart.lane_notes[pair.lane.index()];
            let start = lane.iter().find(|n| n.id == pair.start_note_id).unwrap();
            let end = lane.iter().find(|n| n.id == pair.end_note_id).unwrap();
            assert_eq!(start.kind, NoteKind::LongStart);
            assert_eq!(end.kind, NoteKind::LongEnd);
            assert_eq!(start.time, pair.start_time);
            assert_eq!(end.time, pair.end_time);
        }
    }

    #[test]
    fn a_different_key_mode_is_refused() {
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000);
        let mut b = Chart::new(2, 120.0).tap(Lane::Key1, 1000);
        b.key_mode = KeyMode::K5;
        let plan = plan_for(&[&a, &b]);
        let issues = compile(&plan, &[a.build(), b.build()]).unwrap_err();
        assert!(issues.iter().any(|i| i.track == Some(1)
            && i.kind == IssueKind::KeyModeMismatch { set: KeyMode::K7, chart: KeyMode::K5 }));
    }

    #[test]
    fn a_different_chart_than_the_set_names_is_refused() {
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000);
        let other = Chart::new(9, 120.0).tap(Lane::Key1, 1000);
        let plan = plan_for(&[&a]);
        let kinds = errors(compile(&plan, &[other.build()]));
        assert!(matches!(kinds[0], IssueKind::ChartIdentityMismatch { .. }));
        let kinds = errors(compile(&plan, &[]));
        assert_eq!(kinds, vec![IssueKind::ChartCountMismatch { expected: 1, actual: 0 }]);
    }

    #[test]
    fn a_set_with_a_bad_shape_is_refused_before_compiling() {
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000);
        let mut plan = plan_for(&[&a]);
        plan.tracks[0].sha256 = "nope".into();
        assert!(errors(compile(&plan, &[a.build()])).contains(&IssueKind::InvalidSha256));
        let empty = MixPlan::new("x", KeyMode::K7);
        assert!(errors(compile(&empty, &[])).contains(&IssueKind::EmptySet));
    }

    #[test]
    fn a_set_without_playable_notes_is_refused() {
        let mut a = Chart::new(1, 120.0);
        a.bgms = vec![0, 500];
        let plan = plan_for(&[&a]);
        assert!(errors(compile(&plan, &[a.build()])).contains(&IssueKind::NoPlayableNotes));
    }

    #[test]
    fn scratch_free_zones_in_the_range_are_refused() {
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000);
        let mut chart = a.build();
        chart.metadata.free_zones.push(bmz_chart::model::FreeZone {
            note_id: NoteId(99),
            lane: Lane::Scratch,
            start_tick: ChartTick(0),
            start_sub_tick: 0,
            end_tick: ChartTick(10),
            end_sub_tick: 0,
            start_time: TimeUs(500_000),
            end_time: TimeUs(800_000),
            inner_notes: Vec::new(),
        });
        let plan = plan_for(&[&a]);
        assert!(errors(compile(&plan, &[chart])).contains(&IssueKind::UnsupportedFreeZone));
    }

    /// 合成後の tick から求めた時刻が、ノーツの時刻と一致する（見た目の速さが曲ごとの BPM のまま）。
    fn assert_ticks_follow_times(mix: &CompiledMix) {
        let map = TimingMap::from_chart_timing_events(
            mix.chart.metadata.initial_bpm,
            &mix.chart.timing_events,
        );
        let mut checked = 0;
        for note in mix.chart.lane_notes.iter().flatten() {
            let from_ticks = map.tick_to_time(note.tick).0;
            assert!(
                (from_ticks - note.time.0).abs() < 1000,
                "note at {} us maps back to {from_ticks} us",
                note.time.0
            );
            checked += 1;
        }
        assert!(checked > 0);
    }

    #[test]
    fn ticks_stay_consistent_with_times_across_tempo_changes() {
        // 120 → 150 → 180 BPM、2 曲目には BPM 変更と STOP がある
        let a =
            Chart::new(1, 120.0).tap(Lane::Key1, 1000).tap(Lane::Key2, 3000).tap(Lane::Key3, 6000);
        let mut b = Chart::new(2, 150.0)
            .tap(Lane::Key1, 500)
            .tap(Lane::Key2, 2500)
            .tap(Lane::Key3, 4500)
            .tap(Lane::Key4, 7000);
        b.events = vec![(1000, Ev::Bpm(200.0)), (3000, Ev::Stop(400)), (5000, Ev::Bpm(90.0))];
        let c = Chart::new(3, 180.0).tap(Lane::Key1, 200).tap(Lane::Key2, 1800);
        let mut plan = plan_for(&[&a, &b, &c]);
        plan.tracks[0].out_ms = Some(6500);
        plan.tracks[1].in_ms = 0;
        plan.tracks[1].out_ms = Some(7500);
        plan.transitions[0].overlap_ms = 3000;
        plan.transitions[0].handoff_ms = 1500;
        plan.transitions[1].kind = TransitionType::FadeOut;
        plan.transitions[1].gap_ms = 700;
        let mix = compile(&plan, &[a.build(), b.build(), c.build()]).unwrap();
        assert_ticks_follow_times(&mix);
        // 曲の頭に、その曲の BPM が入る
        let bpms: Vec<f64> = mix
            .chart
            .timing_events
            .iter()
            .filter_map(|e| match e.kind {
                TimingEventKind::BpmChange { bpm } => Some(bpm),
                _ => None,
            })
            .collect();
        // 2曲目は 200 BPM の途中（交代は譜面の 1500 ms）で鍵盤を持ち始め、3曲目は 180 BPM
        assert!(bpms.contains(&200.0) && bpms.contains(&180.0), "{bpms:?}");
    }

    #[test]
    fn a_hand_off_inside_a_stop_carries_the_rest_of_the_stop() {
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000);
        let mut b = Chart::new(2, 120.0).tap(Lane::Key1, 200).tap(Lane::Key2, 3000);
        b.events = vec![(1000, Ev::Stop(1500))];
        let mut plan = plan_for(&[&a, &b]);
        plan.tracks[0].out_ms = Some(2000);
        // b は set 0 から 2000 重ねて、交代は b の頭から 1500 ms 後 = b の 1500 ms（STOP の途中）
        plan.transitions[0].overlap_ms = 2000;
        plan.transitions[0].handoff_ms = 1500;
        let mix = compile(&plan, &[a.build(), b.build()]).unwrap();
        let stops: Vec<i64> = mix
            .chart
            .timing_events
            .iter()
            .filter_map(|e| match e.kind {
                TimingEventKind::Stop { duration_us } => Some(duration_us),
                _ => None,
            })
            .collect();
        assert_eq!(stops, vec![1_000_000], "{stops:?}");
        assert_ticks_follow_times(&mix);
    }

    #[test]
    fn bar_lines_follow_the_owner_and_a_line_marks_each_hand_off() {
        let mut a = Chart::new(1, 120.0).tap(Lane::Key1, 1000);
        a.bars = vec![0, 2000, 4000, 6000];
        let mut b = Chart::new(2, 120.0).tap(Lane::Key1, 1000);
        b.bars = vec![0, 2000, 4000];
        let mut plan = plan_for(&[&a, &b]);
        plan.tracks[0].out_ms = Some(5000);
        plan.tracks[1].out_ms = Some(4000);
        plan.transitions[0].kind = TransitionType::Cut;
        let mix = compile(&plan, &[a.build(), b.build()]).unwrap();
        let times: Vec<i64> = mix.chart.bar_lines.iter().map(|l| l.time.0 / 1000).collect();
        // a: 0 2000 4000（6000 は区間の外）、b は 5000 から: 5000 7000 9000
        assert_eq!(times, vec![0, 2000, 4000, 5000, 7000, 9000]);
        let measures: Vec<u32> = mix.chart.bar_lines.iter().map(|l| l.measure).collect();
        assert_eq!(measures, vec![0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn the_gain_follows_each_transition_type() {
        let mk = |kind, gap| {
            let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000);
            let b = Chart::new(2, 120.0).tap(Lane::Key1, 1000);
            let mut plan = plan_for(&[&a, &b]);
            plan.tracks[0].out_ms = Some(20_000);
            plan.tracks[0].gain_db = -6.0;
            plan.transitions[0].kind = kind;
            plan.transitions[0].curve = Curve::Linear;
            plan.transitions[0].overlap_ms = 4000;
            plan.transitions[0].gap_ms = gap;
            compile(&plan, &[a.build(), b.build()]).unwrap()
        };
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        let base = 10f32.powf(-6.0 / 20.0);

        let blend = mk(TransitionType::Blend, 0);
        // 次の曲は 16000 から。重なりの間に入れ替わる
        assert!(near(blend.gain(0, 15_000), base));
        assert!(near(blend.gain(0, 18_000), base * 0.5));
        assert!(near(blend.gain(0, 20_000), 0.0));
        assert!(near(blend.gain(1, 16_000), 0.0));
        assert!(near(blend.gain(1, 18_000), 0.5));
        assert!(near(blend.gain(1, 21_000), 1.0));

        let fade_out = mk(TransitionType::FadeOut, 500);
        assert!(near(fade_out.gain(0, 15_000), base));
        assert!(near(fade_out.gain(0, 18_000), base * 0.5));
        assert!(near(fade_out.gain(0, 20_000), 0.0));
        assert!(near(fade_out.gain(1, 20_500), 1.0));

        let cut = mk(TransitionType::Cut, 0);
        assert!(near(cut.gain(0, 20_000), base));
        assert!(near(cut.gain(0, 20_040), base * 0.5));
        assert!(near(cut.gain(0, 20_080), 0.0));
        assert!(near(cut.gain(1, 20_000), 1.0));

        let fade_in = mk(TransitionType::FadeIn, 0);
        assert!(near(fade_in.gain(0, 20_080), 0.0));
        assert!(near(fade_in.gain(1, 20_000), 0.0));
        assert!(near(fade_in.gain(1, 22_000), 0.5));
        assert!(near(fade_in.gain(1, 24_000), 1.0));
        assert_eq!(cut.owner_at(19_999), 0);
        assert_eq!(cut.owner_at(20_000), 1);
    }

    #[test]
    fn the_judge_rule_decides_the_sets_rank() {
        let spec = |value| Some(JudgeRankSpec { value, kind: JudgeRankKind::BmsRank });
        let mut a = Chart::new(1, 120.0).tap(Lane::Key1, 1000);
        a.rank = spec(0);
        let mut b = Chart::new(2, 120.0).tap(Lane::Key1, 1000);
        b.rank = spec(3);
        let mut plan = plan_for(&[&a, &b]);
        let rank_of = |plan: &MixPlan| {
            let mix = compile(plan, &[a.build(), b.build()]).unwrap();
            (mix.chart.metadata.judge_rank, mix.chart.metadata.judge_rank_spec, mix.warnings)
        };
        plan.judge = JudgeRule::Hard;
        assert_eq!(rank_of(&plan).0, Some(1));
        plan.judge = JudgeRule::Strictest;
        assert_eq!(rank_of(&plan).0, Some(0));
        plan.judge = JudgeRule::Average;
        let (rank, spec_out, warnings) = rank_of(&plan);
        assert_eq!(rank, Some(2)); // (0 + 3) / 2 = 1.5 → 2
        assert_eq!(spec_out, Some(JudgeRankSpec { value: 2, kind: JudgeRankKind::BmsRank }));
        assert!(warnings.is_empty());

        b.rank = Some(JudgeRankSpec { value: 80, kind: JudgeRankKind::DefExRank });
        plan.judge = JudgeRule::Strictest;
        let mix = compile(&plan, &[a.build(), b.build()]).unwrap();
        assert_eq!(mix.warnings.len(), 1);
        assert_eq!(mix.warnings[0].kind, IssueKind::JudgeRankApproximated);
        assert!(!mix.warnings[0].is_error());
    }

    #[test]
    fn bga_follows_the_owner_and_can_be_turned_off() {
        let mut a = Chart::new(1, 120.0).tap(Lane::Key1, 1000);
        a.bgas = vec![(0, BgaEventKind::Base, Some(0)), (6000, BgaEventKind::Base, Some(1))];
        let mut b = Chart::new(2, 120.0).tap(Lane::Key1, 1000);
        b.bgas = vec![(0, BgaEventKind::Base, Some(0)), (2000, BgaEventKind::Base, Some(1))];
        let mut plan = plan_for(&[&a, &b]);
        plan.tracks[0].out_ms = Some(5000);
        plan.tracks[1].out_ms = Some(3000);
        plan.transitions[0].kind = TransitionType::Cut;

        let mix = compile(&plan, &[a.build(), b.build()]).unwrap();
        // a の 6000 は区間の外。b の頭で b の絵が出る。資源は曲ごとに分ける
        let shown: Vec<(i64, Option<u32>)> =
            mix.chart.bga_events.iter().map(|e| (e.time.0 / 1000, e.asset.map(|a| a.0))).collect();
        assert_eq!(shown, vec![(0, Some(0)), (5000, Some(2)), (7000, Some(3))]);
        assert_eq!(mix.chart.bga_assets.len(), 4);
        assert!(mix.chart.metadata.has_bga);

        plan.no_bga = true;
        let mix = compile(&plan, &[a.build(), b.build()]).unwrap();
        assert!(mix.chart.bga_events.is_empty());
        assert!(mix.chart.bga_assets.is_empty());
        assert!(!mix.chart.metadata.has_bga);
        assert!(mix.no_bga);
    }

    #[test]
    fn the_merged_chart_carries_the_sets_identity_and_total_notes() {
        let a = Chart::new(1, 120.0).tap(Lane::Key1, 1000).tap(Lane::Key2, 2000);
        let b = Chart::new(2, 120.0).tap(Lane::Key1, 1000);
        let mut plan = plan_for(&[&a, &b]);
        plan.name = "night".into();
        plan.author = "dj".into();
        plan.total_scale = 1.5;
        plan.transitions[0].kind = TransitionType::Cut;
        let mix = compile(&plan, &[a.build(), b.build()]).unwrap();
        assert_eq!(mix.identity, plan.identity_hash());
        assert_eq!(hex(&mix.chart.identity.file_sha256), mix.identity);
        assert_eq!(mix.chart.total_notes, 3);
        assert_eq!(mix.chart.metadata.title, "night");
        assert_eq!(mix.chart.metadata.artist, "dj");
        assert_eq!(mix.chart.metadata.key_mode, KeyMode::K7);
        assert_eq!(mix.chart.metadata.total, None);
        assert_eq!(mix.total_scale, 1.5);
        assert!(mix.chart.bga_keybound_events.is_empty());
        assert!(mix.chart.judge_rank_events.is_empty());
    }
}
