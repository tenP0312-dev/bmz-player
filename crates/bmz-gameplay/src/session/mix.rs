//! ノンストップミックス: 曲ごとの音量を音声側へ毎フレーム伝える。

use std::sync::Arc;

use bmz_audio::queue::AudioScheduler;
use bmz_core::time::TimeUs;
use bmz_nonstop::MixGains;

/// 送った音量との差がこれ未満なら送らない（振幅の差。つなぎの減衰は数秒かけて動くので聞こえない）。
const GAIN_STEP: f32 = 0.002;

/// つなぎの音量を、譜面時刻に合わせて音声側へ送る。
///
/// 音声側は曲ごとの係数を、鳴らし始めの音にも鳴っている音にも出力バッファごとに掛ける。
/// ここは gameplay スレッドの更新ごとに係数を求め、変わったものだけ送る。
#[derive(Debug, Clone)]
pub struct MixGainRuntime {
    gains: Arc<MixGains>,
    sent: Vec<Option<f32>>,
}

impl MixGainRuntime {
    pub fn new(gains: Arc<MixGains>) -> Self {
        let sent = vec![None; gains.track_count()];
        Self { gains, sent }
    }

    /// 譜面時刻 `now`（セット時刻）の音量を送る。
    pub fn update(&mut self, audio: &mut dyn AudioScheduler, now: TimeUs) {
        let set_ms = now.0.div_euclid(1000);
        for (track, sent) in self.sent.iter_mut().enumerate() {
            let gain = self.gains.gain(track, set_ms);
            let changed = match sent {
                None => true,
                Some(previous) => {
                    (*previous - gain).abs() >= GAIN_STEP || (gain == 0.0) != (*previous == 0.0)
                }
            };
            if changed {
                audio.set_track_gain(track, gain);
                *sent = Some(gain);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use bmz_audio::queue::ScheduledSound;
    use bmz_nonstop::plan::{MixTransition, TransitionType};
    use bmz_nonstop::{CompiledTrack, MixGains};

    use super::*;

    #[derive(Default)]
    struct Recorder {
        gains: Vec<(usize, f32)>,
    }

    impl AudioScheduler for Recorder {
        fn schedule(&mut self, _: ScheduledSound) {}

        fn set_track_gain(&mut self, track: usize, gain: f32) {
            self.gains.push((track, gain));
        }
    }

    fn track(start_ms: i64, end_ms: i64) -> CompiledTrack {
        CompiledTrack {
            start_ms,
            end_ms,
            offset_ms: start_ms,
            static_gain: 1.0,
            sound_base: 0,
            sound_count: 1,
            playable_from_ms: 0,
            playable_until_ms: 0,
        }
    }

    fn runtime() -> MixGainRuntime {
        // 10 秒の曲を 4 秒の BLEND でつなぐ（2 曲目は 6 秒から）。直線の音量カーブ。
        let transition = MixTransition {
            kind: TransitionType::Blend,
            curve: bmz_nonstop::plan::Curve::Linear,
            overlap_ms: 4_000,
            ..MixTransition::default()
        };
        let gains = MixGains::new(&[track(0, 10_000), track(6_000, 16_000)], &[transition]);
        MixGainRuntime::new(Arc::new(gains))
    }

    #[test]
    fn the_first_update_sends_every_track_then_only_what_changed() {
        let mut mix = runtime();
        let mut audio = Recorder::default();
        mix.update(&mut audio, TimeUs(1_000_000));
        assert_eq!(audio.gains, vec![(0, 1.0), (1, 0.0)]);

        audio.gains.clear();
        mix.update(&mut audio, TimeUs(1_001_000));
        assert!(audio.gains.is_empty(), "{:?}", audio.gains);

        // 重なりの真ん中（8 秒）で入れ替わる
        mix.update(&mut audio, TimeUs(8_000_000));
        assert_eq!(audio.gains.len(), 2);
        assert!((audio.gains[0].1 - 0.5).abs() < 1e-6 && (audio.gains[1].1 - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_track_is_silenced_when_it_leaves_and_time_before_the_start_is_handled() {
        let mut mix = runtime();
        let mut audio = Recorder::default();
        // READY 中の負の時刻
        mix.update(&mut audio, TimeUs(-2_000_000));
        assert_eq!(audio.gains, vec![(0, 1.0), (1, 0.0)]);
        audio.gains.clear();
        mix.update(&mut audio, TimeUs(10_000_000));
        assert_eq!(audio.gains, vec![(0, 0.0), (1, 1.0)]);
    }
}
