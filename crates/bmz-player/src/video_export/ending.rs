//! 動画出力の終わり。「最後のノーツで終える」の設定に関係なく、曲と BGA を最後まで流す。

use bmz_audio::sample::SampleBank;
use bmz_chart::model::{BgaAssetId, BgaEventKind, PlayableChart};
use std::collections::HashMap;

/// 譜面に置かれた最後の要素と、動画 BGA の再生が終わる譜面時刻。
///
/// 動画は、同じチャンネルの次のイベントで置き換わればそこまで。`videos` は動画の素材と長さ。
/// POOR は判定に応じて出るので数えない。
pub(super) fn bga_end_us(chart: &PlayableChart, videos: &HashMap<BgaAssetId, i64>) -> i64 {
    let mut next = [i64::MAX; 3];
    let mut end = chart.last_placement_time(true).0;
    for event in chart.bga_events.iter().rev() {
        let channel = match event.kind {
            BgaEventKind::Base => 0,
            BgaEventKind::Layer => 1,
            BgaEventKind::Layer2 => 2,
            BgaEventKind::Poor => continue,
        };
        if let Some(duration) = event.asset.and_then(|id| videos.get(&id)) {
            end = end.max(event.time.0.saturating_add(*duration).min(next[channel]));
        }
        next[channel] = event.time.0;
    }
    end
}

/// BGM とキー音が鳴り終わる譜面時刻の見積もり（残り時間の表示用）。
/// 実際の終了は、ミキサーが鳴り終わったかで決める。
pub(super) fn sound_end_us(chart: &PlayableChart, samples: &SampleBank) -> i64 {
    let bgm = chart.bgm_events.iter().map(|event| (event.time.0, event.sound));
    let keys = chart.lane_notes.iter().flatten().flat_map(|note| {
        note.sound
            .into_iter()
            .chain(note.layered_sounds.iter().copied())
            .map(|sound| (note.time.0, sound))
    });
    bgm.chain(keys)
        .filter_map(|(time, sound)| {
            let sample = samples.get(sound)?;
            let rate = u64::from(sample.sample_rate().max(1));
            Some(time.saturating_add((sample.frame_count() as u64 * 1_000_000 / rate) as i64))
        })
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bmz_chart::model::BgaEvent;
    use bmz_core::time::{ChartTick, TimeUs};

    fn chart(events: &[(i64, Option<u32>, BgaEventKind)]) -> PlayableChart {
        let mut chart = bmz_chart::import::import_chart_bytes_with_random_source(
            std::path::Path::new("end.bms"),
            b"#BPM 120\n#00111:01\n",
            bmz_chart::import::BmsRandomSource::Seed(Some(0)),
            false,
        )
        .unwrap()
        .chart;
        chart.bga_events = events
            .iter()
            .map(|&(time, asset, kind)| BgaEvent {
                tick: ChartTick(0),
                time: TimeUs(time),
                asset: asset.map(BgaAssetId),
                kind,
            })
            .collect();
        chart
    }

    #[test]
    fn waits_for_the_end_of_a_bga_video_until_it_is_replaced() {
        use BgaEventKind::{Base, Layer, Poor};
        let videos = HashMap::from([(BgaAssetId(1), 60_000_000)]);
        let end = |events| bga_end_us(&chart(events), &videos);
        assert_eq!(end(&[(1_000_000, Some(1), Base)]), 61_000_000);
        // 同じチャンネルの次のイベント（消去も含む）で終わる。ほかのチャンネルは影響しない。
        assert_eq!(end(&[(1_000_000, Some(1), Base), (5_000_000, None, Base)]), 5_000_000);
        assert_eq!(end(&[(1_000_000, Some(1), Base), (5_000_000, None, Layer)]), 61_000_000);
        // 静止画は置かれた時刻まで。POOR の動画は数えない。
        assert_eq!(end(&[(9_000_000, Some(2), Base)]), 9_000_000);
        assert_eq!(end(&[(1_000_000, Some(1), Poor)]), 2_000_000);
    }
}
