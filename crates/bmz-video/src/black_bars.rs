//! Black bars baked into a video picture (letterbox and pillarbox).
//!
//! Only a few pictures are decoded. Every rule prefers "no bars" when in doubt, because
//! cutting into the picture is worse than leaving a bar.

use std::path::Path;

use anyhow::Result;

use crate::ffmpeg_decode::{
    RgbaVideoScaler, open_video_decoder, rewind_video_decoder, rgba_frame_from_video_with_scaler,
    seek_video_decoder, select_video_stream, timestamp_raw_to_us,
};

/// Part of the picture inside the bars, in source pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PictureArea {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub source_size: [u32; 2],
}

const SEEK_SAMPLES: i64 = 12;
/// A video with few keyframes is read from its start instead, one picture in this many.
const SEQUENTIAL_STEP: usize = 30;
const SEQUENTIAL_FRAMES: usize = 900;
const MIN_SAMPLES: usize = 3;

/// Compression noise keeps black slightly above 0.
const BLACK_LEVEL: u8 = 24;
/// Stray bright pixels a bar line may hold, per 1000. Text on a bar exceeds this.
const STRAY_PER_MILLE: usize = 2;
/// The picture must fill this much of the line just inside a bar in one sample, in percent.
/// A logo or credits on black never do.
const EDGE_FILL_PERCENT: usize = 60;
/// Bars on opposite sides may differ by this much of the dimension, in percent.
const MAX_ASYMMETRY_PERCENT: u32 = 2;
const MIN_BAR_PERCENT: u32 = 2;
/// Each dimension keeps at least this much, in percent.
const MIN_KEPT_PERCENT: u32 = 50;
/// The line at a bar is blurred by compression, so the cut goes this far into the picture.
const INSET: u32 = 2;

/// `None` when the video has no bars or they are uncertain.
pub fn detect_black_bars(path: &Path) -> Result<Option<PictureArea>> {
    bmz_ffmpeg::ensure_init().map_err(|e| anyhow::anyhow!(e))?;
    let mut input = crate::open_input(path)?;
    let selected = select_video_stream(&input)?;
    let mut decoder = open_video_decoder(&selected)?;
    let duration_us = selected.duration_us.unwrap_or_else(|| input.duration());
    let mut scaler: Option<RgbaVideoScaler> = None;
    let mut analysis = Analysis::default();
    let mut seen = Vec::new();

    if duration_us > 0 {
        for index in 0..SEEK_SAMPLES {
            let target = duration_us / (SEEK_SAMPLES * 2) * (index * 2 + 1);
            // The keyframe at or before the target is enough, and the cheapest to decode.
            if seek_video_decoder(&mut input, &mut decoder, &selected, target).is_err() {
                break;
            }
            let Some(frame) = next_frame(&mut input, &mut decoder, selected.index)? else {
                continue;
            };
            let pts = frame.pts().map(|pts| {
                timestamp_raw_to_us(pts, selected.time_base_num, selected.time_base_den)
            });
            if seen.contains(&pts) {
                continue;
            }
            seen.push(pts);
            analysis.add(&to_rgba(&frame, &mut scaler)?);
        }
    }
    if seen.len() < MIN_SAMPLES {
        analysis = Analysis::default();
        rewind_video_decoder(&mut input, &mut decoder)?;
        for index in 0..SEQUENTIAL_FRAMES {
            let Some(frame) = next_frame(&mut input, &mut decoder, selected.index)? else {
                break;
            };
            if index % SEQUENTIAL_STEP == 0 {
                analysis.add(&to_rgba(&frame, &mut scaler)?);
            }
        }
    }
    Ok(analysis.picture_area())
}

struct Picture {
    size: [u32; 2],
    rgba: Vec<u8>,
}

fn to_rgba(
    frame: &ffmpeg_next::frame::Video,
    scaler: &mut Option<RgbaVideoScaler>,
) -> Result<Picture> {
    let frame = rgba_frame_from_video_with_scaler(frame, 0, scaler, None, [0; 2])?;
    Ok(Picture { size: [frame.width, frame.height], rgba: frame.pixels })
}

fn next_frame(
    input: &mut ffmpeg_next::format::context::Input,
    decoder: &mut ffmpeg_next::decoder::Video,
    stream: usize,
) -> Result<Option<ffmpeg_next::frame::Video>> {
    let mut frame = ffmpeg_next::frame::Video::empty();
    loop {
        if decoder.receive_frame(&mut frame).is_ok() {
            return Ok(Some(frame));
        }
        let mut packet = ffmpeg_next::Packet::empty();
        loop {
            match packet.read(input) {
                Ok(()) if packet.stream() == stream => break,
                Ok(()) => {}
                Err(_) => {
                    // Frame threading holds pictures back until the end is signalled.
                    let _ = decoder.send_eof();
                    return Ok(decoder.receive_frame(&mut frame).is_ok().then_some(frame));
                }
            }
        }
        // A damaged packet must not hide the following pictures.
        let _ = decoder.send_packet(&packet);
    }
}

/// Bright pixels of one picture, counted per line.
struct Lines {
    rows: Vec<usize>,
    columns: Vec<usize>,
}

#[derive(Default)]
struct Analysis {
    size: [u32; 2],
    /// Pictures that are not black as a whole.
    samples: Vec<Lines>,
    /// The picture size changed inside the video.
    mixed: bool,
}

impl Analysis {
    fn add(&mut self, picture: &Picture) {
        let [width, height] = picture.size;
        if self.size == [0; 2] {
            self.size = picture.size;
        }
        self.mixed |= self.size != picture.size;
        if self.mixed || width == 0 || height == 0 {
            return;
        }
        let mut lines = Lines { rows: vec![0; height as usize], columns: vec![0; width as usize] };
        for (row, pixels) in picture.rgba.chunks_exact(width as usize * 4).enumerate() {
            for (column, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                if pixel[..3].iter().any(|value| *value > BLACK_LEVEL) {
                    lines.rows[row] += 1;
                    lines.columns[column] += 1;
                }
            }
        }
        if lines.rows.iter().any(|count| !is_black(*count, width)) {
            self.samples.push(lines);
        }
    }

    fn picture_area(&self) -> Option<PictureArea> {
        if self.mixed || self.samples.len() < MIN_SAMPLES {
            return None;
        }
        let [width, height] = self.size;
        let (y, kept_height) = self.span(height, width, |lines| &lines.rows)?;
        let (x, kept_width) = self.span(width, height, |lines| &lines.columns)?;
        ([kept_width, kept_height] != self.size).then_some(PictureArea {
            x,
            y,
            width: kept_width,
            height: kept_height,
            source_size: self.size,
        })
    }

    /// First kept line and number of kept lines along one axis. `None` is "uncertain".
    fn span(
        &self,
        lines: u32,
        line_length: u32,
        counts: impl Fn(&Lines) -> &Vec<usize>,
    ) -> Option<(u32, u32)> {
        let bright = |line: &usize| {
            self.samples.iter().any(|sample| !is_black(counts(sample)[*line], line_length))
        };
        let all = 0..lines as usize;
        let first = all.clone().find(bright)? as u32;
        let last = all.rev().find(bright)? as u32;
        let (before, after) = (first, lines - 1 - last);
        if before.max(after) < percent(lines, MIN_BAR_PERCENT).max(INSET + 1) {
            return Some((0, lines));
        }
        let kept = (last - first + 1).saturating_sub(INSET * 2);
        if before.abs_diff(after) > percent(lines, MAX_ASYMMETRY_PERCENT).max(4)
            || kept < percent(lines, MIN_KEPT_PERCENT)
        {
            return None;
        }
        let filled = |line: u32| {
            self.samples.iter().any(|sample| {
                counts(sample)[line as usize] * 100 >= line_length as usize * EDGE_FILL_PERCENT
            })
        };
        (filled(first + INSET) && filled(last - INSET)).then_some((first + INSET, kept))
    }
}

fn is_black(bright: usize, line_length: u32) -> bool {
    bright * 1000 <= line_length as usize * STRAY_PER_MILLE
}

fn percent(value: u32, percent: u32) -> u32 {
    value * percent / 100
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [u32; 2] = [320, 240];

    /// Black, with one filled rectangle `[x, y, width, height]` per entry.
    fn picture(rectangles: &[[u32; 4]]) -> Picture {
        let mut rgba = [4, 4, 4, 255].repeat((SIZE[0] * SIZE[1]) as usize);
        for [x, y, width, height] in rectangles {
            for row in *y..y + height {
                for column in *x..x + width {
                    let at = ((row * SIZE[0] + column) * 4) as usize;
                    rgba[at..at + 3].fill(180);
                }
            }
        }
        Picture { size: SIZE, rgba }
    }

    fn area<P: AsRef<[[u32; 4]]>>(pictures: &[P]) -> Option<[u32; 4]> {
        let mut analysis = Analysis::default();
        for rectangles in pictures {
            analysis.add(&picture(rectangles.as_ref()));
        }
        analysis.picture_area().map(|area| [area.x, area.y, area.width, area.height])
    }

    const WIDE: [u32; 4] = [0, 30, 320, 180];
    const TALL: [u32; 4] = [70, 0, 180, 240];

    #[test]
    fn letterbox_and_pillarbox_are_cut_just_inside_the_picture() {
        assert_eq!(area(&[[WIDE]; 3]), Some([0, 32, 320, 176]));
        assert_eq!(area(&[[TALL]; 3]), Some([72, 0, 176, 240]));
    }

    #[test]
    fn dark_scenes_do_not_widen_the_bars() {
        let dark: [u32; 4] = [100, 100, 60, 40];
        assert_eq!(area(&[vec![dark], vec![WIDE], vec![], vec![dark]]), Some([0, 32, 320, 176]));
    }

    #[test]
    fn a_full_picture_is_kept() {
        assert_eq!(area(&[[[0, 0, 320, 240]], [WIDE], [WIDE]]), None);
        assert_eq!(area(&[[[0, 2, 320, 236]]; 3]), None, "a thin dark edge is no bar");
    }

    #[test]
    fn text_on_a_bar_prevents_the_cut() {
        assert_eq!(area(&[vec![WIDE], vec![WIDE], vec![WIDE, [120, 222, 80, 8]]]), None);
    }

    #[test]
    fn a_logo_on_black_is_not_a_picture() {
        let letters = [[60, 50, 40, 140], [220, 50, 40, 140]];
        assert_eq!(area(&[letters; 4]), None);
    }

    #[test]
    fn uneven_bars_deep_bars_and_few_samples_are_uncertain() {
        assert_eq!(area(&[[[0, 60, 320, 180]]; 3]), None);
        assert_eq!(area(&[[[0, 70, 320, 100]]; 3]), None);
        assert_eq!(area(&[vec![WIDE], vec![WIDE], vec![]]), None);
    }
}
