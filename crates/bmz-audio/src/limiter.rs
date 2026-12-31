//! Look-ahead-free peak limiter for the final stereo mix.
//!
//! Live output and offline export share this so that they sound the same. It adds
//! no delay, never allocates or locks, and leaves samples bit-identical while
//! the mix stays within [`LIMITER_CEILING`] and no release is in progress.

/// Highest sample magnitude the limiter lets through.
pub const LIMITER_CEILING: f32 = 0.98;
/// Time constant of the gain recovery after a peak.
const RELEASE_SECS: f64 = 0.150;
/// Below this remaining reduction (under 0.001 dB) the gain is fully restored.
const SETTLED_REDUCTION: f32 = 1.0e-4;

#[derive(Debug, Clone)]
pub struct PeakLimiter {
    sample_rate: u32,
    /// Share of the reduction that remains after one frame of release.
    release: f32,
    /// `1 - gain`. Zero means the limiter passes samples through.
    reduction: f32,
}

impl PeakLimiter {
    pub fn new(sample_rate: u32) -> Self {
        let mut limiter = Self { sample_rate: 0, release: 0.0, reduction: 0.0 };
        limiter.set_sample_rate(sample_rate);
        limiter
    }

    /// Follows the stream's rate. A different rate also resets the gain.
    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        if self.sample_rate == sample_rate {
            return;
        }
        self.sample_rate = sample_rate;
        self.release = (-1.0 / (RELEASE_SECS * f64::from(sample_rate.max(1)))).exp() as f32;
        self.reset();
    }

    /// Forgets the gain reduction, for output that restarts after a break.
    pub fn reset(&mut self) {
        self.reduction = 0.0;
    }

    /// Current gain reduction as `1 - gain`.
    pub fn reduction(&self) -> f32 {
        self.reduction
    }

    /// Limits one frame. Both channels get the same gain, so the balance stays.
    /// Non-finite samples do not move the gain and stay non-finite; the output
    /// boundary decides what to do with them.
    pub fn process_frame(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.reduction *= self.release;
        if self.reduction < SETTLED_REDUCTION {
            self.reduction = 0.0;
        }
        let peak = finite_abs(left).max(finite_abs(right));
        if peak > LIMITER_CEILING {
            self.reduction = self.reduction.max(1.0 - LIMITER_CEILING / peak);
        }
        if self.reduction == 0.0 {
            return (left, right);
        }
        let gain = 1.0 - self.reduction;
        (limit(left, gain), limit(right, gain))
    }

    /// Limits interleaved stereo PCM in place.
    pub fn process_interleaved_stereo(&mut self, pcm: &mut [f32]) {
        for frame in pcm.as_chunks_mut::<2>().0 {
            (frame[0], frame[1]) = self.process_frame(frame[0], frame[1]);
        }
    }
}

fn finite_abs(value: f32) -> f32 {
    if value.is_finite() { value.abs() } else { 0.0 }
}

fn limit(value: f32, gain: f32) -> f32 {
    let limited = value * gain;
    // `peak * (ceiling / peak)` can round just above the ceiling.
    if limited.is_finite() { limited.clamp(-LIMITER_CEILING, LIMITER_CEILING) } else { limited }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain_after_release(sample_rate: u32, secs: f64) -> f32 {
        let mut limiter = PeakLimiter::new(sample_rate);
        limiter.process_frame(1.96, 0.0);
        for _ in 0..(f64::from(sample_rate) * secs).round() as usize {
            limiter.process_frame(0.0, 0.0);
        }
        1.0 - limiter.reduction()
    }

    #[test]
    fn samples_within_the_ceiling_stay_bit_identical() {
        let input = [0.0, -0.0, 0.25, -0.5, LIMITER_CEILING, -LIMITER_CEILING, 1.0e-40, 0.979];
        let mut output = input;
        PeakLimiter::new(48_000).process_interleaved_stereo(&mut output);
        assert_eq!(output.map(f32::to_bits), input.map(f32::to_bits));
    }

    #[test]
    fn loud_samples_never_pass_the_ceiling() {
        let mut limiter = PeakLimiter::new(48_000);
        for peak in [0.99, 1.0, 2.0, 2.5, 100.0, 10_000.0] {
            let (left, right) = limiter.process_frame(peak, -peak);
            assert!(left <= LIMITER_CEILING && left > 0.979, "{peak}: {left}");
            assert_eq!(right, -left);
        }
    }

    #[test]
    fn both_channels_share_one_gain() {
        let mut limiter = PeakLimiter::new(48_000);
        let (left, right) = limiter.process_frame(1.96, -0.49);
        assert!((left - 0.98).abs() < 1e-6 && (right + 0.245).abs() < 1e-6);
        let (left, right) = limiter.process_frame(0.4, 0.2);
        assert!(left < 0.4);
        assert!((left / right - 2.0).abs() < 1e-6);
    }

    #[test]
    fn release_has_the_same_time_constant_at_every_rate() {
        // Half of the gain is gone at the peak; 1/e of that remains after 150 ms.
        let expected = 1.0 - 0.5 * (-1.0f32).exp();
        for sample_rate in [44_100, 48_000, 96_000, 192_000] {
            let gain = gain_after_release(sample_rate, RELEASE_SECS);
            assert!((gain - expected).abs() < 1e-3, "{sample_rate}: {gain}");
        }
    }

    #[test]
    fn release_ends_in_bit_identical_output() {
        let mut limiter = PeakLimiter::new(48_000);
        limiter.process_frame(2.0, 2.0);
        for _ in 0..48_000 * 2 {
            limiter.process_frame(0.0, 0.0);
        }
        assert_eq!(limiter.reduction(), 0.0);
        assert_eq!(limiter.process_frame(0.9, -0.3), (0.9, -0.3));
    }

    #[test]
    fn non_finite_samples_do_not_move_the_gain() {
        let mut limiter = PeakLimiter::new(48_000);
        let (left, right) = limiter.process_frame(f32::INFINITY, 0.5);
        assert_eq!((left, right), (f32::INFINITY, 0.5));
        assert!(limiter.process_frame(f32::NAN, f32::NEG_INFINITY).0.is_nan());
        assert_eq!(limiter.reduction(), 0.0);
    }

    #[test]
    fn reset_and_rate_change_forget_the_reduction() {
        let mut limiter = PeakLimiter::new(48_000);
        limiter.process_frame(2.0, 0.0);
        limiter.set_sample_rate(48_000);
        assert!(limiter.reduction() > 0.0, "the same rate keeps the state");
        limiter.reset();
        assert_eq!(limiter.process_frame(0.5, 0.5), (0.5, 0.5));
        limiter.process_frame(2.0, 0.0);
        limiter.set_sample_rate(44_100);
        assert_eq!(limiter.reduction(), 0.0);
    }
}
