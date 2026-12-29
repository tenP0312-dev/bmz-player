//! 合成・編集のテストで使う、ミリ秒で書ける譜面ビルダー。

use std::collections::HashMap;
use std::path::PathBuf;

use bmz_chart::model::{
    BarLine, BgaAssetId, BgaAssetKind, BgaAssetRef, BgaEvent, BgaEventKind, ChartMetadata,
    JudgeRankSpec, LongNoteMode, LongNotePair, LongNoteStyle, NoteEvent, NoteKind, PlayableChart,
    SoundAssetRef, SoundEvent, TimingEvent, TimingEventKind,
};
use bmz_core::chart::ChartIdentity;
use bmz_core::ids::{NoteId, SoundId};
use bmz_core::lane::{KeyMode, LANE_COUNT, Lane};
use bmz_core::time::{ChartTick, TimeUs};

use crate::plan::{MixPlan, MixTrack};

pub(crate) enum Ev {
    Bpm(f64),
    Stop(i64),
}

/// テスト用の譜面。時刻はミリ秒で書き、tick は BPM・STOP から求める。
pub(crate) struct Chart {
    pub(crate) sha: u8,
    pub(crate) bpm: f64,
    pub(crate) events: Vec<(i64, Ev)>,
    pub(crate) taps: Vec<(Lane, i64)>,
    pub(crate) longs: Vec<(Lane, i64, i64, Option<LongNoteMode>)>,
    pub(crate) bgms: Vec<i64>,
    pub(crate) bars: Vec<i64>,
    pub(crate) bgas: Vec<(i64, BgaEventKind, Option<u32>)>,
    pub(crate) key_mode: KeyMode,
    pub(crate) rank: Option<JudgeRankSpec>,
}

impl Chart {
    pub(crate) fn new(sha: u8, bpm: f64) -> Self {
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

    pub(crate) fn tap(mut self, lane: Lane, ms: i64) -> Self {
        self.taps.push((lane, ms));
        self
    }

    pub(crate) fn long(mut self, lane: Lane, start: i64, end: i64) -> Self {
        self.longs.push((lane, start, end, None));
        self
    }

    /// 譜面時刻（ms）の tick。STOP の中は止まった tick。
    pub(crate) fn tick(&self, ms: i64) -> u64 {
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

    pub(crate) fn build(&self) -> PlayableChart {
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
                key_modes: bmz_core::key_mode::PlayKeyModes::from_import(self.key_mode),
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

pub(crate) fn plan_for(charts: &[&Chart]) -> MixPlan {
    let mut plan = MixPlan::new("test", KeyMode::K7);
    for chart in charts {
        plan.tracks.push(MixTrack::new(format!("{:02x}", chart.sha).repeat(32)));
    }
    plan.normalize_transitions();
    plan
}

/// テスト用の譜面識別（`n` を 32 回並べた 64 桁の 16 進）。
pub(crate) fn sha(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}
