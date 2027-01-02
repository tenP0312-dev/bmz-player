use bmz_render::scene::{SelectRowKind, SelectRowSnapshot};

use super::*;

fn chart_rows(sample: &SelectSample) -> Vec<&SelectChartRow> {
    sample
        .items
        .iter()
        .filter_map(|item| match item {
            SelectItem::Chart(row) => Some(row),
            _ => None,
        })
        .collect()
}

fn profile() -> ProfileConfig {
    ProfileConfig::new_default("preview", PREVIEW_PLAYER_NAME, 0)
}

#[test]
fn sample_values_agree_with_each_other() {
    let sample = sample_select();
    let rows = chart_rows(&sample);
    assert_eq!((sample.items.len() - rows.len(), rows.len()), (2, 14));
    let mut lamps = [0_u32; 11];
    for row in &rows {
        let chart = row.chart.as_ref().unwrap();
        let graph = &sample.distributions[&chart.chart_id];
        let lane_total: u32 = graph.lane_note_counts.iter().flatten().sum();
        let analysis = row.chart_analysis.as_ref().unwrap();
        let analyzed = analysis.normal_notes + analysis.long_notes;
        assert_eq!(lane_total, analyzed, "{}", chart.title);
        assert_eq!(chart.scored_total_notes_for_setting(profile().play.ln_mode_policy), analyzed);
        assert_eq!(analysis.long_notes > 0, chart.has_long_notes, "{}", chart.title);
        assert!(chart.min_bpm <= analysis.main_bpm && analysis.main_bpm <= chart.max_bpm);
        assert!(graph.notes.iter().any(|second| second.key_taps > 0));
        let Some(score) = &row.best_score else {
            lamps[0] += 1;
            continue;
        };
        lamps[usize::from(ClearType::rank_from_label(&score.clear_type))] += 1;
        let notes = chart.scored_total_notes(score.ln_policy);
        let judges = score.judge_counts;
        assert_eq!(judges.pgreat + judges.great + judges.good + judges.bad + judges.poor, notes);
        assert_eq!(score.ex_score, judges.pgreat * 2 + judges.great);
        assert_eq!(score.bp, judges.bad + judges.poor);
        assert!(score.max_combo <= notes - score.bp);
        assert_eq!(score.max_combo == notes, score.bp == 0);
        let fast_slow = score.fast_slow_counts;
        assert_eq!(fast_slow.fast_great + fast_slow.slow_great, judges.great);
        assert!(score.clear_count <= score.play_count);
        match score.clear_type.as_str() {
            "Max" => assert_eq!(judges.pgreat, notes),
            "Perfect" => assert_eq!((judges.good, score.bp), (0, 0)),
            "FullCombo" => assert_eq!(score.bp, 0),
            _ => assert!(score.bp > 0),
        }
    }
    assert_eq!(sample.folder_summary.lamp_counts, lamps);
    // クリアランプ・レベル・難易度が散らばっている。
    assert!(lamps.iter().filter(|count| **count > 0).count() >= 9, "{lamps:?}");
    let distinct =
        |values: Vec<&str>| values.into_iter().collect::<std::collections::BTreeSet<_>>().len();
    let charts: Vec<_> = rows.iter().filter_map(|row| row.chart.as_ref()).collect();
    assert!(distinct(charts.iter().map(|chart| chart.play_level.as_str()).collect()) >= 8);
    assert_eq!(distinct(charts.iter().map(|chart| chart.difficulty_name.as_str()).collect()), 5);
    let folder_total: u32 = sample
        .items
        .iter()
        .filter_map(|item| match item {
            SelectItem::Folder { summary: Some(summary), .. } => {
                Some(summary.lamp_counts.iter().sum::<u32>())
            }
            _ => None,
        })
        .sum();
    assert_eq!(folder_total, 14);
}

fn selected_row(snapshot: &SelectSnapshot) -> &SelectRowSnapshot {
    let center = snapshot.rows.len() / 2;
    let row = &snapshot.rows[center];
    assert_eq!(row.index, snapshot.selected_index);
    row
}

#[test]
fn the_cursor_walks_folders_and_songs_then_starts_over() {
    let sample = sample_select();
    let profile = profile();
    let at = |duration| sample.snapshot(&profile, duration);

    let folder = at(Duration::ZERO);
    assert_eq!((folder.selected_index, folder.chart_count), (0, 16));
    assert_eq!(selected_row(&folder).kind, SelectRowKind::Folder);
    assert_eq!(folder.selected_chart_id, None);
    assert!(folder.chart_radar.is_none());
    assert_eq!(folder.bar_scroll_progress, 0.0);
    assert_eq!(folder.player_name, PREVIEW_PLAYER_NAME);
    assert_eq!(folder.directory, "SAMPLE FOLDER > ");

    let moving = at(CURSOR_STEP * 3 + Duration::from_millis(10));
    assert_eq!(moving.selected_index, 3);
    assert_eq!(moving.bar_scroll_direction, 1);
    assert!(moving.bar_scroll_progress > 0.0);

    let song = at(CURSOR_STEP * 3 + Duration::from_millis(1_000));
    let row = selected_row(&song);
    assert_eq!(row.kind, SelectRowKind::Song);
    assert_eq!(song.selected_title, row.title);
    assert_eq!(song.bar_scroll_progress, 0.0);
    assert!(song.selected_chart_id.is_some());
    assert!(song.chart_radar.is_some());
    assert_eq!(song.selection_time, TimeUs(1_000_000));
    assert_eq!(song.skin_attempt.keys.source_key_mode().map(|mode| mode.raw()), Some(KeyMode::K7));
    assert!(row.chart_total_gauge > 0.0);
    assert!(!row.chart_distribution.is_empty());
    assert!(!row.chart_bpm_graph_segments.is_empty());
    let slots = row.same_folder_difficulties.unwrap();
    assert_eq!(slots.iter().map(|slot| slot.charts).sum::<u32>(), 3);
    assert!(!song.stage_background && !song.banner_image && !song.backbmp_image);
    assert!(!song.ir.online && song.rival.is_none());

    assert_eq!(sample.loop_duration(), CURSOR_STEP * 16);
    let again = at(sample.loop_duration() + Duration::from_millis(1_000));
    assert_eq!(again.selected_index, 0);
}

#[test]
fn same_folder_difficulties_skip_other_key_modes() {
    let mut sample = sample_select();
    let charts: Vec<_> = sample
        .items
        .iter()
        .filter_map(|item| match item {
            SelectItem::Chart(row) => row.chart.clone(),
            _ => None,
        })
        .collect();
    let total = |sample: &SelectSample, chart: &ChartListItem| {
        sample.same_folder_difficulties(chart).iter().map(|slot| slot.charts).sum::<u32>()
    };
    let selected = charts.iter().find(|chart| total(&sample, chart) == 3).unwrap();
    let sibling = charts
        .iter()
        .find(|c| c.folder_path == selected.folder_path && c.chart_id != selected.chart_id)
        .unwrap();
    for item in &mut sample.items {
        if let SelectItem::Chart(row) = item
            && let Some(chart) = &mut row.chart
            && chart.chart_id == sibling.chart_id
        {
            chart.mode = "9K".into();
        }
    }
    assert_eq!(total(&sample, selected), 2);
}
