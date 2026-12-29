//! 動画出力で、プレイ中に録った手元の映像を重ねる。
//!
//! 録画ファイルの各フレームには、譜面の開始を0とした時刻が付いている（`bmz-camera` の録画）。
//! 出力の各フレームの譜面時刻に合う（それ以前で最も新しい）手元のフレームを選び、ライブ表示と同じ
//! 処理（[`crate::hand_camera::place_in_snapshot`]）で、重ね表示・BGA 枠・スキンの `camera` 部品として足す。
//! 映像が途切れた所は手元なしで続ける。録画が読めないときも、手元なしで出力を続ける。
//! 録画が曲より先に終わったら、最後のフレームを約1秒で黒へ落とし、黒い枠のまま出す
//! （BGA 枠に出す設定では、黒が BGA を隠すので手元を消す）。

use super::*;
use crate::{
    config::hand_camera::{HandCameraConfig, HandCameraDisplayMode},
    hand_camera::{BakeKey, FrameRef, place_in_snapshot},
    hand_camera_recording::{EXPORT_MAX_GAP_US, HandCameraExport},
};
use bmz_camera::RecordingIndex;
use bmz_render::{plan::HAND_CAMERA_TEXTURE, snapshot::RenderSnapshot};

struct Decoded {
    time_us: i64,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

pub(super) struct HandCameraTrack {
    path: PathBuf,
    index: RecordingIndex,
    config: HandCameraConfig,
    current: Option<Decoded>,
    /// GPU に上げ済みの内容（フレームの時刻、切り出し、明るさ）。
    uploaded: Option<(i64, Option<BakeKey>, u8)>,
    broken: bool,
}

impl HandCameraTrack {
    /// 録画を開く。読めなければ警告して `None`（手元なしで出力を続ける）。
    pub(super) fn open(spec: &HandCameraExport) -> Option<Self> {
        match RecordingIndex::read(&spec.path) {
            Ok(index) if !index.entries.is_empty() => Some(Self {
                path: spec.path.clone(),
                index,
                config: spec.config.clone(),
                current: None,
                uploaded: None,
                broken: false,
            }),
            Ok(_) => {
                tracing::warn!("hand camera recording has no frames; exporting without it");
                None
            }
            Err(error) => {
                tracing::warn!(%error, "cannot read the hand camera recording; exporting without it");
                None
            }
        }
    }

    /// その譜面時刻に出す手元のフレームと明るさ（255 が元の映像、0 が黒）。
    ///
    /// それ以前で最も新しいもので、途切れた所は `None`。録画の終わりより後は、`darken` なら
    /// 最後のフレームを暗くしながら出し続ける。
    fn pick(&self, chart_us: i64, darken: bool) -> Option<(bmz_camera::recorder::FrameEntry, u8)> {
        let last = *self.index.entries.last()?;
        if darken && chart_us > last.time_us {
            let left = (EXPORT_MAX_GAP_US - (chart_us - last.time_us)).max(0);
            return Some((last, (left * 255 / EXPORT_MAX_GAP_US) as u8));
        }
        self.index.entry_at(chart_us, EXPORT_MAX_GAP_US).map(|entry| (entry, 255))
    }

    /// 出力の1フレームへ手元を足す。`chart_us` はそのフレームの譜面時刻。
    pub(super) fn apply(
        &mut self,
        snapshot: &mut RenderSnapshot,
        renderer: &mut Renderer,
        chart_us: i64,
    ) {
        if self.broken {
            return;
        }
        let skin_part = renderer
            .play_skin_document()
            .is_some_and(|document| document.has_camera_part(&document.enabled_options()));
        let replaces_bga = !skin_part && self.config.display == HandCameraDisplayMode::BgaFrame;
        let Some((entry, level)) = self.pick(chart_us, !replaces_bga) else {
            return;
        };
        if self.current.as_ref().map(|frame| frame.time_us) != Some(entry.time_us) {
            let Some((width, height, rgba)) = self.index.decode(&self.path, entry) else {
                // 壊れたフレームは飛ばし、前のフレームも出さない。
                self.current = None;
                return;
            };
            self.current = Some(Decoded { time_us: entry.time_us, width, height, rgba });
            self.uploaded = None;
        }
        let Some(frame) = &self.current else { return };
        let view = FrameRef { width: frame.width, height: frame.height, rgba: &frame.rgba };
        let Some(placement) = place_in_snapshot(snapshot, &self.config, false, skin_part, view)
        else {
            return;
        };
        let key = (frame.time_us, placement.bake_key(), level);
        if self.uploaded == Some(key) {
            return;
        }
        let (mut rgba, width, height) = placement.texture(view);
        dim(&mut rgba, level);
        if let Err(error) =
            renderer.upsert_rgba_texture_ref(HAND_CAMERA_TEXTURE, width, height, &rgba)
        {
            tracing::warn!(%error, "cannot upload the hand camera frame; exporting without it");
            snapshot.hand_camera = None;
            snapshot.hand_camera_part = None;
            snapshot.hand_camera_bga_stretch = None;
            self.broken = true;
            return;
        }
        self.uploaded = Some(key);
    }

    pub(super) fn frames(&self) -> usize {
        self.index.entries.len()
    }
}

/// 色を `level / 255` 倍にする。不透明度は変えない。
fn dim(rgba: &mut [u8], level: u8) {
    if level == 255 {
        return;
    }
    for pixel in rgba.chunks_exact_mut(4) {
        for color in &mut pixel[..3] {
            *color = (u16::from(*color) * u16::from(level) / 255) as u8;
        }
    }
}

/// 設定が空でない録画だけを開く。
pub(super) fn open_track(options: &VideoExportOptions) -> Option<HandCameraTrack> {
    options.hand_camera.as_ref().and_then(HandCameraTrack::open)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bmz_camera::{CameraFrame, HandcamRecorder, RecorderConfig};
    use std::time::Instant;

    fn frame(seq: u64) -> Arc<CameraFrame> {
        Arc::new(CameraFrame {
            width: 16,
            height: 12,
            rgba: [90, 60, 30, 255].repeat(16 * 12),
            seq,
            captured_at: Instant::now(),
        })
    }

    fn record(dir: &Path, times_us: &[i64]) -> bmz_camera::RecordingFile {
        let mut recorder = HandcamRecorder::start(dir, RecorderConfig::default()).unwrap();
        for (index, time) in times_us.iter().enumerate() {
            // 書き込みの待ち行列があふれないように、少し待ってから渡す。
            std::thread::sleep(std::time::Duration::from_millis(30));
            assert!(recorder.push(&frame(index as u64 + 1), *time));
        }
        recorder.finish().unwrap()
    }

    fn spec(file: &bmz_camera::RecordingFile) -> HandCameraExport {
        HandCameraExport { path: file.path().to_owned(), config: HandCameraConfig::default() }
    }

    #[test]
    fn picks_the_frame_at_or_before_the_chart_time_and_leaves_gaps_empty() {
        let dir = tempfile::tempdir().unwrap();
        // READY中（負）から始まり、3秒の途切れがある録画。
        let file = record(dir.path(), &[-2_000_000, -1_000_000, 0, 500_000, 4_000_000]);
        let track = HandCameraTrack::open(&spec(&file)).unwrap();
        assert_eq!(track.frames(), 5);
        let at = |us| track.pick(us, false).map(|(entry, _)| entry.time_us);
        // 録り始めより前は手元なし。
        assert_eq!(at(-2_500_000), None);
        assert_eq!(at(-2_000_000), Some(-2_000_000));
        assert_eq!(at(-1_500_000), Some(-2_000_000));
        // 同じ時刻なら、その時刻のフレーム。
        assert_eq!(at(0), Some(0));
        assert_eq!(at(499_999), Some(0));
        assert_eq!(at(1_400_000), Some(500_000));
        // 途切れた所（最後のフレームから1秒超）は手元なし。
        assert_eq!(at(1_600_000), None);
        assert_eq!(at(3_900_000), None);
        assert_eq!(at(4_000_000), Some(4_000_000));
        assert_eq!(at(4_900_000), Some(4_000_000));
        assert_eq!(at(5_100_000), None);
    }

    #[test]
    fn the_last_frame_fades_to_black_in_a_second_and_keeps_its_place() {
        let dir = tempfile::tempdir().unwrap();
        let file = record(dir.path(), &[0, 3_000_000]);
        let track = HandCameraTrack::open(&spec(&file)).unwrap();
        let level = |us| track.pick(us, true).map(|(entry, level)| (entry.time_us, level));
        // 途中の途切れは暗くせず、手元なしのまま。
        assert_eq!(level(500_000), Some((0, 255)));
        assert_eq!(level(2_000_000), None);
        assert_eq!(level(3_000_000), Some((3_000_000, 255)));
        assert_eq!(level(3_500_000), Some((3_000_000, 127)));
        assert_eq!(level(4_000_000), Some((3_000_000, 0)));
        assert_eq!(level(60_000_000), Some((3_000_000, 0)));
        let mut pixel = [200, 100, 50, 255];
        dim(&mut pixel, 127);
        assert_eq!(pixel, [99, 49, 24, 255]);
        dim(&mut pixel, 0);
        assert_eq!(pixel, [0, 0, 0, 255]);
    }

    /// その譜面時刻の出力フレームに手元が載るか（重ね表示, BGA 枠）。
    fn placed(track: &mut HandCameraTrack, chart_us: i64) -> (bool, bool) {
        let mut snapshot = RenderSnapshot::default();
        track.apply(&mut snapshot, &mut Renderer::default(), chart_us);
        (snapshot.hand_camera.is_some(), snapshot.bga_base.is_some())
    }

    #[test]
    fn the_frame_stays_after_the_recording_ends_but_gaps_stay_empty() {
        let dir = tempfile::tempdir().unwrap();
        let file = record(dir.path(), &[0, 3_000_000]);
        let mut track = HandCameraTrack::open(&spec(&file)).unwrap();
        assert_eq!(placed(&mut track, 2_000_000), (false, false));
        assert_eq!(placed(&mut track, 3_500_000), (true, false));
        assert_eq!(placed(&mut track, 60_000_000), (true, false));
    }

    #[test]
    fn the_bga_frame_shows_the_bga_again_after_the_recording_ends() {
        let dir = tempfile::tempdir().unwrap();
        let file = record(dir.path(), &[0]);
        let mut spec = spec(&file);
        spec.config.display = HandCameraDisplayMode::BgaFrame;
        let mut track = HandCameraTrack::open(&spec).unwrap();
        assert_eq!(placed(&mut track, 500_000), (false, true));
        assert_eq!(placed(&mut track, 1_500_000), (false, false));
    }

    #[test]
    fn unreadable_or_empty_recordings_export_without_the_camera() {
        let dir = tempfile::tempdir().unwrap();
        let missing = HandCameraExport {
            path: dir.path().join("gone.bin"),
            config: HandCameraConfig::default(),
        };
        assert!(HandCameraTrack::open(&missing).is_none());
        let empty = record(dir.path(), &[]);
        assert!(HandCameraTrack::open(&spec(&empty)).is_none());
        let garbage = dir.path().join("garbage.bin");
        std::fs::write(&garbage, b"not a recording").unwrap();
        let spec = HandCameraExport { path: garbage, config: HandCameraConfig::default() };
        assert!(HandCameraTrack::open(&spec).is_none());
    }

    #[test]
    fn export_spec_survives_the_worker_request_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let file = record(dir.path(), &[0]);
        let spec = spec(&file);
        let queued = queued::QueuedExport {
            profile: queued::QueuedExportProfile {
                profile_toml: String::new(),
                ir_table_source_prefix: None,
                result_source_mode: None,
                result_replay: None,
            },
            workspace: None,
            hand_camera: Some(spec.clone()),
            judge_plugin: None,
            result_values: None,
        };
        let line = serde_json::to_string(&queued).unwrap();
        let back: queued::QueuedExport = serde_json::from_str(&line).unwrap();
        assert_eq!(back.hand_camera, Some(spec));
        // 手元なしの要求（以前の形式）も読める。
        let old: queued::QueuedExport = serde_json::from_str(
            r#"{"profile_toml":"","ir_table_source_prefix":null,"workspace":null}"#,
        )
        .unwrap();
        assert!(old.hand_camera.is_none());
        assert!(old.judge_plugin.is_none());
    }

    #[test]
    fn judge_plugin_spec_survives_the_worker_request_round_trip() {
        let queued = queued::QueuedExport {
            profile: queued::QueuedExportProfile {
                profile_toml: String::new(),
                ir_table_source_prefix: None,
                result_source_mode: None,
                result_replay: None,
            },
            workspace: None,
            hand_camera: None,
            judge_plugin: Some(crate::cli::ExportJudgePlugin {
                id: "iidx".into(),
                gauge_kind: Some(12),
            }),
            result_values: None,
        };
        let line = serde_json::to_string(&queued).unwrap();
        let back: queued::QueuedExport = serde_json::from_str(&line).unwrap();
        assert_eq!(back.judge_plugin, queued.judge_plugin);
    }
}
