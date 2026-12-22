//! `--max-size`: re-encodes a finished export with two-pass libx264 until it fits.

use super::encoder;
use crate::cli::{FrameRate, VideoExportOptions};
use anyhow::{Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// `--max-size` counts decimal megabytes.
pub(super) const BYTES_PER_MB: u64 = 1_000_000;
/// Attempts before giving up on a result that stays above the limit.
const ATTEMPTS: u32 = 4;
/// Short side and FPS limits, from the best to the smallest. The first keeps the source.
const LADDER: [(u32, u32); 5] = [(u32::MAX, u32::MAX), (720, 60), (720, 30), (540, 30), (480, 30)];
/// Bits per pixel that keep small text and moving notes readable. Below it, the next step is used.
const READABLE_BPP: f64 = 0.045;
/// The lowest bits per pixel accepted on the last step.
const MINIMUM_BPP: f64 = 0.02;
const MINIMUM_VIDEO_BPS: f64 = 50_000.0;
const LOWEST_AUDIO_BPS: u32 = 96_000;
/// Share of the limit given to the streams, after the MP4 index.
const MARGIN: f64 = 0.97;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Plan {
    width: u32,
    height: u32,
    fps: FrameRate,
    video_bps: u32,
    audio_bps: u32,
    minimum_video_bps: u32,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Fitted {
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    pub fps: FrameRate,
}

impl Fitted {
    /// The line that reports the finished file, e.g. `19.40 MB, 960x540, 30 fps`.
    pub fn summary(self) -> String {
        let fps = f64::from(self.fps.numerator) / f64::from(self.fps.denominator);
        let fps = format!("{fps:.2}");
        let fps = fps.trim_end_matches('0').trim_end_matches('.');
        // Rounded up, so a file within the limit is never shown above it.
        let mb = (self.bytes.div_ceil(10_000)) as f64 / 100.0;
        format!("{mb:.2} MB, {}x{}, {fps} fps", self.width, self.height)
    }
}

/// Audio and video packets need a few bytes of MP4 index each.
fn container_bytes(duration: f64, fps: f64) -> f64 {
    duration * (fps + 48_000.0 / 1024.0) * 16.0 + 8_192.0
}

/// The output size and FPS of one ladder step. Never larger than the source.
fn step(width: u32, height: u32, fps: FrameRate, short_side: u32, max_fps: u32) -> Plan {
    let scale = (f64::from(short_side) / f64::from(width.min(height))).min(1.0);
    let even = |side: u32| (((f64::from(side) * scale / 2.0).round() as u32) * 2).max(2);
    // Dropping every Nth frame keeps the motion even, e.g. 59.94 to 29.97 fps.
    let rate = f64::from(fps.numerator) / f64::from(fps.denominator);
    let divisor = (rate / f64::from(max_fps) - 0.01).ceil().max(1.0) as u32;
    Plan {
        width: even(width),
        height: even(height),
        fps: FrameRate { numerator: fps.numerator, denominator: fps.denominator * divisor },
        video_bps: 0,
        audio_bps: 0,
        minimum_video_bps: 0,
    }
}

fn plan(limit: u64, duration: f64, width: u32, height: u32, fps: FrameRate) -> Result<Plan> {
    ensure!(duration > 0.0, "the video is empty");
    let total_bps = limit as f64 * 8.0 / duration;
    let audio_bps = if total_bps >= 5_000_000.0 {
        320_000
    } else if total_bps >= 1_000_000.0 {
        128_000
    } else {
        LOWEST_AUDIO_BPS
    };
    let source_fps = f64::from(fps.numerator) / f64::from(fps.denominator);
    let video_bps = (limit as f64 - container_bytes(duration, source_fps)) * MARGIN * 8.0
        / duration
        - f64::from(audio_bps);
    let mut required = 0.0;
    for (index, (short_side, max_fps)) in LADDER.into_iter().enumerate() {
        let mut plan = step(width, height, fps, short_side, max_fps);
        let rate = f64::from(plan.fps.numerator) / f64::from(plan.fps.denominator);
        let pixels = f64::from(plan.width) * f64::from(plan.height) * rate;
        let minimum = (pixels * MINIMUM_BPP).max(MINIMUM_VIDEO_BPS);
        let last = index + 1 == LADDER.len();
        let needed = if last { minimum } else { (pixels * READABLE_BPP).max(minimum) };
        if video_bps >= needed {
            // x264 gains nothing visible above this, and FFmpeg takes a 32-bit rate.
            plan.video_bps = video_bps.min(200_000_000.0) as u32;
            plan.audio_bps = audio_bps;
            plan.minimum_video_bps = minimum as u32;
            return Ok(plan);
        }
        required = ((minimum + f64::from(LOWEST_AUDIO_BPS)) * duration / 8.0 / MARGIN
            + container_bytes(duration, source_fps))
            / BYTES_PER_MB as f64;
    }
    anyhow::bail!(too_small(limit, duration, required))
}

fn too_small(limit: u64, duration: f64, required_mb: f64) -> String {
    format!(
        "the video does not fit in {} MB: this {duration:.0}s video needs at least {} MB (--max-size)",
        limit / BYTES_PER_MB,
        required_mb.ceil()
    )
}

fn pass_command(
    options: &VideoExportOptions,
    source: &Path,
    directory: &Path,
    plan: Plan,
    pass: u8,
) -> Command {
    let mut command = encoder::command(&options.ffmpeg);
    command
        .arg("-y")
        .arg("-i")
        .arg(source)
        .args(["-map", "0:v:0", "-vf"])
        .arg(format!(
            "fps={},scale={}:{}:flags=lanczos",
            plan.fps.ffmpeg(),
            plan.width,
            plan.height
        ))
        .args(["-c:v", "libx264", "-preset", "medium", "-pix_fmt", "yuv420p", "-b:v"])
        .arg(plan.video_bps.to_string())
        .arg("-pass")
        .arg(pass.to_string())
        .arg("-passlogfile")
        .arg(directory.join("pass"));
    command
}

fn run(mut command: Command) -> Result<()> {
    let output = command.output()?;
    ensure!(
        output.status.success(),
        "FFmpeg could not fit the video size: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

/// Returns the file to publish and its properties. `source` is H.264 and is kept as it
/// is when it already fits. FFmpeg runs as a child of this process, so cancelling the
/// export stops it, and every file stays in the export's temporary `directory`.
pub(super) fn fit(
    options: &VideoExportOptions,
    max_size_mb: u32,
    source: &Path,
    directory: &Path,
    duration: f64,
) -> Result<(PathBuf, Fitted)> {
    let limit = u64::from(max_size_mb) * BYTES_PER_MB;
    let bytes = fs::metadata(source)?.len();
    if bytes <= limit {
        let fitted =
            Fitted { bytes, width: options.width, height: options.height, fps: options.fps };
        return Ok((source.to_owned(), fitted));
    }
    let mut plan = plan(limit, duration, options.width, options.height, options.fps)?;
    let progress = |step: &str| {
        crate::stdio::stderr_line(format_args!(
            "Fitting file size: {}x{} {step}",
            plan.width, plan.height
        ));
    };
    progress("1/2");
    let mut first = pass_command(options, source, directory, plan, 1);
    first.args(["-an", "-f", "null", "-"]);
    run(first)?;
    let output = directory.join("fitted.mp4");
    for attempt in 1..=ATTEMPTS {
        progress(if attempt == 1 { "2/2" } else { "2/2 (retry)" });
        let mut second = pass_command(options, source, directory, plan, 2);
        second.args(["-map", "0:a:0", "-c:a", "aac", "-b:a"]).arg(plan.audio_bps.to_string());
        encoder::mp4_mux_options(&mut second, options);
        second.arg(&output);
        run(second)?;
        let bytes = fs::metadata(&output)?.len();
        if bytes <= limit {
            let fitted = Fitted { bytes, width: plan.width, height: plan.height, fps: plan.fps };
            return Ok((output, fitted));
        }
        let lower = (f64::from(plan.video_bps) * limit as f64 / bytes as f64 * MARGIN) as u32;
        if lower < plan.minimum_video_bps {
            break;
        }
        plan.video_bps = lower;
    }
    let size = fs::metadata(&output)?.len() as f64 / BYTES_PER_MB as f64;
    anyhow::bail!(too_small(limit, duration, size.ceil() + 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD60: FrameRate = FrameRate { numerator: 60, denominator: 1 };

    fn planned(mb: u64, seconds: f64) -> (u32, u32, u32, u32) {
        let plan = plan(mb * BYTES_PER_MB, seconds, 1920, 1080, HD60).unwrap();
        // The streams and index stay below the limit.
        let bytes = f64::from(plan.video_bps + plan.audio_bps) * seconds / 8.0
            + container_bytes(seconds, 60.0);
        assert!(bytes < (mb * BYTES_PER_MB) as f64, "{plan:?}");
        (plan.width, plan.height, plan.fps.numerator / plan.fps.denominator, plan.audio_bps)
    }

    #[test]
    fn lower_budgets_step_down_resolution_fps_and_audio() {
        assert_eq!(planned(50, 20.0), (1920, 1080, 60, 320_000));
        assert_eq!(planned(50, 120.0), (1280, 720, 60, 128_000));
        assert_eq!(planned(20, 100.0), (1280, 720, 30, 128_000));
        assert_eq!(planned(20, 150.0), (960, 540, 30, 128_000));
        assert_eq!(planned(10, 120.0), (854, 480, 30, 96_000));
    }

    #[test]
    fn a_step_never_enlarges_the_source_and_keeps_the_aspect_ratio() {
        let ntsc = FrameRate { numerator: 60_000, denominator: 1001 };
        let small = step(640, 360, ntsc, 720, 30);
        assert_eq!((small.width, small.height), (640, 360));
        assert_eq!(small.fps.ffmpeg(), "60000/2002");
        let portrait = step(1080, 1920, HD60, 480, 30);
        assert_eq!((portrait.width, portrait.height), (480, 854));
        let film = FrameRate { numerator: 24, denominator: 1 };
        assert_eq!(step(1920, 1080, film, 480, 30).fps, film);
    }

    #[test]
    fn an_impossible_budget_reports_the_size_it_needs() {
        let error = plan(10 * BYTES_PER_MB, 600.0, 1920, 1080, HD60).unwrap_err().to_string();
        assert!(error.contains("does not fit in 10 MB"), "{error}");
        assert!(error.contains("needs at least 28 MB"), "{error}");
        assert!(plan(28 * BYTES_PER_MB, 600.0, 1920, 1080, HD60).is_ok());
    }

    #[test]
    fn the_summary_never_rounds_a_size_down() {
        let fitted = Fitted {
            bytes: 19_999_001,
            width: 960,
            height: 540,
            fps: FrameRate { numerator: 60_000, denominator: 2002 },
        };
        assert_eq!(fitted.summary(), "20.00 MB, 960x540, 29.97 fps");
    }

    /// Runs the real conversion on a moving synthetic clip.
    #[test]
    #[ignore = "requires FFmpeg with libx264 and AAC, set BMZ_TEST_FFMPEG to override"]
    fn real_ffmpeg_fits_short_and_long_videos() {
        let ffmpeg = std::env::var_os("BMZ_TEST_FFMPEG").unwrap_or_else(|| "ffmpeg".into());
        let crate::cli::Command::Export(mut options) =
            crate::cli::parse_command(["export", "video", "chart.bms", "-o", "out.mp4"]).unwrap()
        else {
            panic!("expected video export options");
        };
        options.ffmpeg = ffmpeg.clone().into();
        for (seconds, audio) in [(15, true), (125, true), (125, false)] {
            let root = tempfile::tempdir().unwrap();
            let source = root.path().join("source.mp4");
            let mut generate = encoder::command(&options.ffmpeg);
            generate.args(["-f", "lavfi", "-i"]).arg(format!(
                "testsrc2=size=1920x1080:rate=60:duration={seconds},noise=alls=12:allf=t"
            ));
            if audio {
                generate
                    .args(["-f", "lavfi", "-i"])
                    .arg(format!("anoisesrc=r=48000:d={seconds}:a=0.3"))
                    .args(["-ac", "2", "-c:a", "aac", "-b:a", "320k"]);
            }
            generate.args(["-c:v", "libx264", "-preset", "ultrafast", "-crf", "20"]);
            run({
                generate.arg(&source);
                generate
            })
            .unwrap();
            for limit in [20, 10] {
                // The export always has an audio stream; the silent case checks the video alone.
                let input = if audio {
                    source.clone()
                } else {
                    let silent = root.path().join("silent.mp4");
                    let mut add = encoder::command(&options.ffmpeg);
                    add.arg("-y").arg("-i").arg(&source);
                    add.args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-shortest"]);
                    add.args(["-c:v", "copy", "-c:a", "aac"]).arg(&silent);
                    run(add).unwrap();
                    silent
                };
                let work = tempfile::tempdir_in(root.path()).unwrap();
                let (output, fitted) =
                    fit(&options, limit, &input, work.path(), f64::from(seconds)).unwrap();
                assert!(fitted.bytes <= u64::from(limit) * BYTES_PER_MB);
                assert_eq!(fs::metadata(&output).unwrap().len(), fitted.bytes);
                let probe = Command::new("ffprobe")
                    .args(["-v", "error", "-show_entries"])
                    .arg("stream=codec_name,pix_fmt,width,height,r_frame_rate,duration,bit_rate")
                    .args(["-of", "compact"])
                    .arg(&output)
                    .output()
                    .unwrap();
                eprintln!(
                    "{seconds}s audio={audio} limit={limit}MB: {} bytes, {}\n{}",
                    fitted.bytes,
                    fitted.summary(),
                    String::from_utf8_lossy(&probe.stdout)
                );
            }
        }
    }
}
