//! Size of the BGA a chart mainly shows, for skins that fit their frame to it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use bmz_chart::model::{BgaAssetId, BgaAssetKind, BgaAssetRef, BgaEventKind, PlayableChart};
use bmz_render::skin::TextureRegion;
use bmz_render::snapshot::RenderSnapshot;
use bmz_video::PictureArea;

use crate::screens::play_snapshot::bga_texture_id;

/// What the play screen needs to know about the chart's BGA files.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BgaPicture {
    /// Size of the mainly shown picture, without the bars that are cut off.
    pub main_size: Option<[u32; 2]>,
    /// Shown part of each video whose black bars are cut off.
    pub crops: HashMap<BgaAssetId, TextureRegion>,
}

impl BgaPicture {
    pub fn apply_to_snapshot(&self, snapshot: &mut RenderSnapshot) {
        snapshot.bga_main_size = self.main_size;
        if let Some(base) = &mut snapshot.bga_base
            && let Some((_, crop)) =
                self.crops.iter().find(|(id, _)| bga_texture_id(**id) == base.texture_id)
        {
            base.crop = *crop;
        }
    }
}

/// Unset until the files are read.
pub type SharedBgaPicture = Arc<OnceLock<BgaPicture>>;

pub fn apply_to_snapshot(picture: &SharedBgaPicture, snapshot: &mut RenderSnapshot) {
    if let Some(picture) = picture.get() {
        picture.apply_to_snapshot(snapshot);
    }
}

/// Files opened per layer. Charts that flip through thousands of images use one size.
const MAX_MEASURED_ASSETS: usize = 32;
/// Videos searched for black bars. This decodes pictures, unlike the size alone.
const MAX_SEARCHED_VIDEOS: usize = 4;

/// The files are read on a separate thread, so the play start does not wait.
pub fn measure_in_background(chart: Arc<PlayableChart>, crop_black_bars: bool) -> SharedBgaPicture {
    let picture = SharedBgaPicture::default();
    if chart.bga_assets.is_empty() {
        return picture;
    }
    let result = Arc::clone(&picture);
    let spawned = std::thread::Builder::new().name("bga-size".to_string()).spawn(move || {
        let _ = result.set(measure(&chart, crop_black_bars));
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "failed to start the BGA size thread");
    }
    picture
}

/// The size shown for the longest time on the base layer, or on the layer above it when
/// the base has no readable file. POOR images never count.
pub fn measure(chart: &PlayableChart, crop_black_bars: bool) -> BgaPicture {
    let mut crops = HashMap::new();
    let mut searches = if crop_black_bars && !has_overlay(chart) { MAX_SEARCHED_VIDEOS } else { 0 };
    let main_size = measure_with(chart, |asset| {
        let video = asset.kind == BgaAssetKind::Video;
        if video && searches > 0 {
            searches -= 1;
            if let Some(area) = picture_area(&asset.path) {
                crops.insert(asset.id, texture_region(area));
                return Some([area.width, area.height]);
            }
        }
        let size = if video {
            bmz_video::video_frame_size(&asset.path)
        } else {
            bmz_render::assets::chart_bga_image_size(&asset.path)
        };
        size.inspect_err(|error| {
            tracing::debug!(path = %asset.path.display(), %error, "BGA size unavailable");
        })
        .ok()
        .filter(|size| !size.contains(&0))
    });
    if let Some([width, height]) = main_size {
        tracing::info!(width, height, cropped = crops.len(), "measured the main BGA size");
    }
    BgaPicture { main_size, crops }
}

/// Images drawn over the base are aligned to its full picture, so it must not be cut.
fn has_overlay(chart: &PlayableChart) -> bool {
    !chart.bga_keybound_events.is_empty()
        || chart.bga_events.iter().any(|event| {
            matches!(event.kind, BgaEventKind::Layer | BgaEventKind::Layer2)
                && event.asset.is_some()
        })
}

fn texture_region(area: PictureArea) -> TextureRegion {
    let [width, height] = area.source_size.map(|size| size as f32);
    TextureRegion {
        x: area.x as f32 / width,
        y: area.y as f32 / height,
        width: area.width as f32 / width,
        height: area.height as f32 / height,
    }
}

/// Search results of this run, so a retry does not decode the video again.
fn picture_area(path: &Path) -> Option<PictureArea> {
    type Key = (PathBuf, Option<u64>);
    static FOUND: Mutex<Option<HashMap<Key, Option<PictureArea>>>> = Mutex::new(None);
    let key = (path.to_path_buf(), bmz_song_resource::file_len(path));
    if let Some(known) = FOUND.lock().ok()?.as_ref().and_then(|found| found.get(&key)) {
        return *known;
    }
    let started = std::time::Instant::now();
    let area = match bmz_video::detect_black_bars(path) {
        Ok(area) => area,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "failed to search a video for black bars");
            None
        }
    };
    tracing::info!(
        path = %path.display(),
        ?area,
        elapsed_ms = started.elapsed().as_millis() as u64,
        "searched a video BGA for black bars"
    );
    FOUND.lock().ok()?.get_or_insert_default().insert(key, area);
    area
}

fn measure_with(
    chart: &PlayableChart,
    mut size_of: impl FnMut(&BgaAssetRef) -> Option<[u32; 2]>,
) -> Option<[u32; 2]> {
    [BgaEventKind::Base, BgaEventKind::Layer].into_iter().find_map(|kind| {
        let mut shown = display_times(chart, kind).into_iter().collect::<Vec<_>>();
        shown.sort_unstable_by_key(|(id, time)| (std::cmp::Reverse(*time), id.0));
        let mut totals: Vec<([u32; 2], i64)> = Vec::new();
        for (id, time) in shown.into_iter().take(MAX_MEASURED_ASSETS) {
            let Some(size) =
                chart.bga_assets.iter().find(|asset| asset.id == id).and_then(&mut size_of)
            else {
                continue;
            };
            match totals.iter_mut().find(|(known, _)| *known == size) {
                Some((_, total)) => *total += time,
                None => totals.push((size, time)),
            }
        }
        // The first of equal totals is the one shown longest as a single file.
        totals.into_iter().rev().max_by_key(|(_, total)| *total).map(|(size, _)| size)
    })
}

/// Microseconds each asset stays on `kind`, until the next event of that layer.
fn display_times(chart: &PlayableChart, kind: BgaEventKind) -> HashMap<BgaAssetId, i64> {
    let mut events = chart.bga_events.iter().filter(|e| e.kind == kind).collect::<Vec<_>>();
    events.sort_by_key(|event| event.time);
    let mut times = HashMap::new();
    for (index, event) in events.iter().enumerate() {
        let end = events.get(index + 1).map_or(chart.end_time, |next| next.time);
        if let Some(asset) = event.asset {
            *times.entry(asset).or_insert(0) += (end.0 - event.time.0).max(0);
        }
    }
    times
}

#[cfg(test)]
mod tests {
    use super::*;
    use bmz_core::time::{ChartTick, TimeUs};

    const SECOND: i64 = 1_000_000;

    fn chart(events: &[(i64, Option<u32>, BgaEventKind)]) -> PlayableChart {
        let mut chart = crate::ir::backfill::tests::test_playable_chart("BGA");
        chart.end_time = TimeUs(100 * SECOND);
        chart.bga_events = events
            .iter()
            .map(|&(second, asset, kind)| bmz_chart::model::BgaEvent {
                tick: ChartTick(0),
                time: TimeUs(second * SECOND),
                asset: asset.map(BgaAssetId),
                kind,
            })
            .collect();
        chart.bga_assets = (1..=4)
            .map(|id| BgaAssetRef {
                id: BgaAssetId(id),
                path: format!("{id}.png").into(),
                kind: BgaAssetKind::Static,
            })
            .collect();
        chart
    }

    fn size(asset: &BgaAssetRef) -> Option<[u32; 2]> {
        match asset.id.0 {
            1 => Some([256, 256]),
            2 | 3 => Some([1280, 720]),
            _ => None,
        }
    }

    use BgaEventKind::{Base, Layer, Poor};

    #[test]
    fn the_longest_shown_size_wins_over_a_title_image() {
        let chart = chart(&[(0, Some(1), Base), (10, Some(2), Base)]);
        assert_eq!(measure_with(&chart, size), Some([1280, 720]));
    }

    #[test]
    fn images_of_one_size_are_counted_together() {
        let chart = chart(&[(0, Some(1), Base), (40, Some(2), Base), (70, Some(3), Base)]);
        assert_eq!(measure_with(&chart, size), Some([1280, 720]));
    }

    #[test]
    fn a_cleared_layer_stops_counting() {
        let chart = chart(&[(0, Some(2), Base), (10, None, Base), (80, Some(1), Base)]);
        assert_eq!(measure_with(&chart, size), Some([256, 256]));
    }

    #[test]
    fn the_layer_stands_in_and_poor_images_never_count() {
        let layer = chart(&[(0, Some(4), Base), (0, Some(1), Poor), (5, Some(2), Layer)]);
        assert_eq!(measure_with(&layer, size), Some([1280, 720]));
        let poor = chart(&[(0, Some(1), Poor)]);
        assert_eq!(measure_with(&poor, size), None);
    }

    #[test]
    fn the_background_measurement_reads_image_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut chart = chart(&[(0, Some(1), Base), (10, Some(2), Base)]);
        chart.bga_assets.truncate(2);
        for (asset, [width, height]) in chart.bga_assets.iter_mut().zip([[100, 50], [640, 360]]) {
            asset.path = dir.path().join(&asset.path);
            image::RgbaImage::new(width, height).save(&asset.path).unwrap();
        }
        assert_eq!(measure(&chart, true).main_size, Some([640, 360]));
        // Small images are padded like the displayed texture.
        chart.bga_events.truncate(1);
        let size = measure_in_background(Arc::new(chart), false);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while size.get().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(size.get().unwrap().main_size, Some([256, 256]));
    }

    #[test]
    fn only_a_base_without_overlays_is_cut() {
        assert!(!has_overlay(&chart(&[(0, Some(1), Base), (0, Some(2), Poor), (5, None, Layer)])));
        assert!(has_overlay(&chart(&[(0, Some(1), Base), (5, Some(2), Layer)])));
    }

    #[test]
    fn the_crop_belongs_to_the_base_video_alone() {
        use bmz_render::snapshot::DisplayBgaFrame;
        let area = PictureArea { x: 0, y: 60, width: 640, height: 360, source_size: [640, 480] };
        let picture = BgaPicture {
            main_size: Some([640, 360]),
            crops: HashMap::from([(BgaAssetId(2), texture_region(area))]),
        };
        let frame =
            |id| Some(DisplayBgaFrame::opaque_video(bga_texture_id(BgaAssetId(id)), 640.0, 480.0));
        let mut snapshot =
            RenderSnapshot { bga_base: frame(2), bga_poor: frame(2), ..Default::default() };
        picture.apply_to_snapshot(&mut snapshot);
        let crop = TextureRegion { x: 0.0, y: 0.125, width: 1.0, height: 0.75 };
        assert_eq!(snapshot.bga_base.unwrap().crop, crop);
        assert_eq!(snapshot.bga_poor.unwrap().crop, TextureRegion::default());
        snapshot.bga_base = frame(3);
        picture.apply_to_snapshot(&mut snapshot);
        assert_eq!(snapshot.bga_base.unwrap().crop, TextureRegion::default());
    }
}
