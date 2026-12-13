//! 曲ごとの音量（つなぎの減衰）。再生側へ渡す、スレッドをまたいで共有できる表。

use crate::compile::CompiledTrack;
use crate::plan::{CUT_RELEASE_MS, MixTransition, TransitionType};

#[derive(Debug, Clone)]
pub struct MixGains {
    tracks: Vec<CompiledTrack>,
    transitions: Vec<MixTransition>,
}

impl MixGains {
    /// `transitions` は曲数より1つ少ない（`MixPlan::effective_transitions`）。
    pub fn new(tracks: &[CompiledTrack], transitions: &[MixTransition]) -> Self {
        Self { tracks: tracks.to_vec(), transitions: transitions.to_vec() }
    }

    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    /// 曲 `track` の、セット時刻 `set_ms` での音量係数。
    ///
    /// 曲ごとの固定の音量に、前後のつなぎの減衰を掛けたもの。フェード・カットで
    /// 出ていった後は 0。範囲外の曲は 1。鳴らし始めの音と鳴っている音の両方へ毎フレーム使う。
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
                    if set_ms >= end + CUT_RELEASE_MS {
                        gain = 0.0;
                    } else if set_ms > end {
                        gain *= 1.0 - (set_ms - end) as f64 / CUT_RELEASE_MS as f64;
                    }
                }
            }
        }
        gain.max(0.0) as f32
    }
}
