//! Size of the BGA a chart mainly shows, for skins that fit their frame to it.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use bmz_chart::model::{BgaAssetId, BgaAssetKind, BgaAssetRef, BgaEventKind, PlayableChart};

/// Unset until the size is known, and forever for a chart without a readable BGA.
pub type SharedBgaSize = Arc<OnceLock<[u32; 2]>>;

/// Files opened per layer. Charts that flip through thousands of images use one size.
const MAX_MEASURED_ASSETS: usize = 32;

/// The file headers are read on a separate thread, so the play start does not wait.
pub fn measure_in_background(chart: Arc<PlayableChart>) -> SharedBgaSize {
    let size = SharedBgaSize::default();
    if chart.bga_assets.is_empty() {
        return size;
    }
    let result = Arc::clone(&size);
    let spawned = std::thread::Builder::new().name("bga-size".to_string()).spawn(move || {
        if let Some(size) = measure(&chart) {
            let _ = result.set(size);
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "failed to start the BGA size thread");
    }
    size
}

/// The size shown for the longest time on the base layer, or on the layer above it when
/// the base has no readable file. POOR images never count.
pub fn measure(chart: &PlayableChart) -> Option<[u32; 2]> {
    let size = measure_with(chart, |asset| {
        let size = match asset.kind {
            BgaAssetKind::Video => bmz_video::video_frame_size(&asset.path),
            BgaAssetKind::Static => bmz_render::assets::chart_bga_image_size(&asset.path),
        };
        size.inspect_err(|error| {
            tracing::debug!(path = %asset.path.display(), %error, "BGA size unavailable");
        })
        .ok()
        .filter(|size| !size.contains(&0))
    });
    if let Some([width, height]) = size {
        tracing::info!(width, height, "measured the main BGA size");
    }
    size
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
        assert_eq!(measure(&chart), Some([640, 360]));
        // Small images are padded like the displayed texture.
        chart.bga_events.truncate(1);
        let size = measure_in_background(Arc::new(chart));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while size.get().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(size.get(), Some(&[256, 256]));
    }
}
