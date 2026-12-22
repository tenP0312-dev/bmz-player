//! 譜面傾向レーダー（number 1330〜1335）の値。DB には保存せず、選んだ譜面から作る。

use std::collections::HashMap;

use bmz_render::scene::ChartRadar;

use super::*;

/// 値が 100 になる基準。順に NOTES / PEAK / SCRATCH / SOFLAN / CHARGE / CHORD。
const RADAR_BASES: [f64; 6] = [12.0, 25.0, 0.15, 1.0, 0.2, 0.5];

/// ノーツ数・密度は曲 DB の解析（[`ChartAnalysis`]）と同じ数え方を使う。
/// 同時押しだけは 1 秒ごとの集計から出せないので、ここで時刻ごとに数える。
pub fn chart_radar(chart: &PlayableChart) -> ChartRadar {
    let analysis = ChartAnalysis::from_chart(chart);
    let total = analysis.normal_notes.saturating_add(analysis.long_notes);
    let times = counted_note_times(chart);
    let seconds =
        times.keys().copied().max().map_or(0.0, |time_us| time_us.max(0) as f64 / 1_000_000.0);
    let peak = analysis
        .distribution
        .iter()
        .map(|second| {
            u32::from(second.scratch_long_heads)
                + u32::from(second.scratch_taps)
                + u32::from(second.key_long_heads)
                + u32::from(second.key_taps)
        })
        .max()
        .unwrap_or(0);
    let chord_notes: u32 = times.values().copied().filter(|&count| count >= 2).sum();
    let per_note = |count: u32| ratio(f64::from(count), f64::from(total));

    let raw = [
        ratio(f64::from(total), seconds),
        f64::from(peak),
        per_note(analysis.scratch_notes.saturating_add(analysis.long_scratch_notes)),
        soflan(chart),
        // long_notes は皿の LN も含む。
        per_note(analysis.long_notes),
        per_note(chord_notes),
    ];
    std::array::from_fn(|axis| {
        (raw[axis] / RADAR_BASES[axis] * 100.0).round().clamp(0.0, 200.0) as u16
    })
}

fn ratio(value: f64, divisor: f64) -> f64 {
    if divisor > 0.0 { value / divisor } else { 0.0 }
}

/// 最大 BPM / 最小 BPM − 1。停止は含めない。0 以下の BPM は無視する。
fn soflan(chart: &PlayableChart) -> f64 {
    let (min, max) = std::iter::once(chart.metadata.initial_bpm)
        .chain(chart.timing_events.iter().filter_map(|event| match event.kind {
            TimingEventKind::BpmChange { bpm } => Some(bpm),
            TimingEventKind::Stop { .. } | TimingEventKind::BpmReflection => None,
        }))
        .filter(|bpm| bpm.is_finite() && *bpm > 0.0)
        .fold((f64::INFINITY, 0.0_f64), |(min, max), bpm| (min.min(bpm), max.max(bpm)));
    if max > 0.0 { max / min - 1.0 } else { 0.0 }
}

/// ノーツ数に入るノーツ（`ChartAnalysis` と同じ条件）を、時刻ごとに数える。
fn counted_note_times(chart: &PlayableChart) -> HashMap<i64, u32> {
    let free_zone_notes = FreeZoneNotes::from_chart(chart);
    let long_end_modes = chart
        .long_notes
        .iter()
        .map(|pair| (pair.end_note_id, pair.mode.unwrap_or(chart.metadata.long_note_mode)))
        .collect::<HashMap<_, _>>();
    let mut times = HashMap::new();
    for note in chart.lane_notes.iter().flatten() {
        let counted = match note.kind {
            NoteKind::Tap | NoteKind::FreeZoneEnd | NoteKind::LongStart => true,
            NoteKind::LongEnd => long_end_modes
                .get(&note.id)
                .is_some_and(|mode| matches!(mode, LongNoteMode::Cn | LongNoteMode::Hcn)),
            _ => false,
        };
        if counted && !free_zone_notes.contains(&note.id) {
            *times.entry(note.time.0).or_insert(0) += 1;
        }
    }
    times
}

#[cfg(test)]
mod tests {
    use super::*;

    fn radar(body: &str) -> ChartRadar {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("radar.bms");
        std::fs::write(&path, format!("#TITLE radar\n#BPM 120\n{body}")).unwrap();
        chart_radar(&bmz_chart::import::import_chart(&path, None, false).unwrap().chart)
    }

    #[test]
    fn counts_density_scratch_and_chords_without_mines() {
        // 0 秒に鍵盤 2 つ（と地雷）、1 秒に鍵盤と皿。小節は 2 秒。
        let values = radar("#00011:0101\n#00012:0100\n#00016:0001\n#000D3:01\n");
        assert_eq!(values, [33, 8, 167, 0, 0, 200]);
    }

    #[test]
    fn long_notes_count_the_end_only_for_cn() {
        // タップ 9 個と、重ならない LN 1 本。
        let notes = "#00011:010101010101010101\n#00052:0101\n";
        let ln = radar(&format!("#LNTYPE 1\n#LNMODE 1\n{notes}"));
        let cn = radar(&format!("#LNTYPE 1\n#LNMODE 2\n{notes}"));
        assert_eq!(ln[4], 50); // 1 / 10 / 0.2
        assert_eq!(cn[4], 91); // 2 / 11 / 0.2
    }

    #[test]
    fn a_scratch_long_note_is_counted_once() {
        let notes = "#00011:010101010101010101\n#00056:0101\n";
        let values = radar(&format!("#LNTYPE 1\n#LNMODE 1\n{notes}"));
        assert_eq!([values[2], values[4]], [67, 50]); // 1 / 10
    }

    #[test]
    fn soflan_uses_the_bpm_range() {
        assert_eq!(radar("#00011:01\n#00103:F0\n")[3], 100);
        assert_eq!(radar("#00011:01\n")[3], 0);
    }

    #[test]
    fn empty_and_zero_length_charts_do_not_divide_by_zero() {
        assert_eq!(radar(""), [0; 6]);
        assert_eq!(radar("#00011:01\n"), [0, 4, 0, 0, 0, 0]);
    }
}
