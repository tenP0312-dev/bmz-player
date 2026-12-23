use bmz_render::scene::ResultSnapshot;

use super::*;

fn snapshot(sample: &ResultSample) -> ResultSnapshot {
    let profile = sample_profile(&SkinConfig::default(), sample.course.is_some());
    sample.snapshot(&profile, None, Duration::from_secs(5))
}

/// 判定数・EX score・BP・グラフが互いに合う。
fn assert_consistent(sample: &ResultSample, notes: u32) {
    let summary = &sample.summary;
    let counts = &summary.judge_counts;
    let timed = summary.fast_slow_counts;
    assert_eq!(summary.total_notes, notes);
    assert_eq!(counts.pgreat + counts.great + counts.good + counts.bad + counts.poor, notes);
    assert_eq!(counts.pgreat, timed.fast_pgreat + timed.slow_pgreat);
    assert_eq!(counts.great, timed.fast_great + timed.slow_great);
    assert_eq!(counts.good, timed.fast_good + timed.slow_good);
    assert_eq!(counts.bad, timed.fast_bad + timed.slow_bad);
    assert_eq!(counts.poor, timed.fast_poor + timed.slow_poor);
    assert_eq!(counts.empty_poor, timed.fast_empty_poor + timed.slow_empty_poor);
    assert_eq!(summary.ex_score, counts.pgreat * 2 + counts.great);
    assert_eq!(summary.bp, counts.bad + counts.poor + counts.empty_poor);
    assert!(summary.max_combo > 0 && summary.max_combo < notes);
    for (name, count) in [
        ("good", counts.good),
        ("bad", counts.bad),
        ("poor", counts.poor),
        ("empty poor", counts.empty_poor),
    ] {
        assert!(count > 0, "no {name}");
    }
    assert!(!matches!(summary.clear_type, ClearType::Failed | ClearType::NoPlay));

    let graph = &summary.graph;
    assert_eq!(graph.timing_points.len(), notes as usize);
    // 分布は表示範囲の中のずれだけを数える。
    let range_us = i64::from(graph.timing_distribution.range_ms) * 1_000;
    let in_range = graph.timing_points.iter().filter(|p| p.delta_us.abs() <= range_us).count();
    assert_eq!(graph.timing_distribution.counts.iter().sum::<u32>(), in_range as u32);
    assert!(graph.timing_metrics.stats.is_some());
    let bucket_notes = |values: &[u32]| values.iter().sum::<u32>();
    assert_eq!(
        graph.judge_graph_buckets.iter().map(|b| bucket_notes(&b.values)).sum::<u32>(),
        notes
    );
    assert_eq!(
        graph.early_late_graph_buckets.iter().map(|b| bucket_notes(&b.values)).sum::<u32>(),
        notes
    );
    assert!(!graph.note_graph_buckets.is_empty() && !graph.judge_graph_density.is_empty());
    assert!(graph.bpm_graph_segments.len() > 1);
    // 表示するゲージの推移は、下がって戻り、最後がリザルトの値になる。
    let gauge: Vec<f32> = graph
        .gauge_points
        .iter()
        .filter(|point| point.gauge_type == summary.gauge_type as i32)
        .map(|point| point.value)
        .collect();
    assert_eq!(gauge.last(), Some(&summary.gauge_value));
    assert!(gauge.windows(2).any(|pair| pair[1] < pair[0]));
    assert!(gauge.windows(2).any(|pair| pair[1] > pair[0]));

    assert!(summary.ex_score > summary.previous_best_ex_score.unwrap());
    assert!(summary.bp < summary.previous_best_bp.unwrap());
    assert!(summary.max_combo >= summary.previous_best_max_combo.unwrap());
    assert!(summary.effective_target_name.is_some() && summary.target_ex_score.is_some());
    assert_eq!((summary.chart_md5, summary.chart_sha256), (None, None));
    assert_eq!(summary.ir_queued_jobs, 0);
}

#[test]
fn the_sample_result_is_consistent() {
    let sample = sample_result();
    let chart = sample_chart(0);
    let notes = bmz_gameplay::score::scored_note_count(&chart);
    assert_consistent(&sample, notes);
    let lanes = sample.lane_scores.iter().flatten();
    assert_eq!(lanes.clone().map(|lane| lane.notes).sum::<u32>(), notes);
    assert_eq!(lanes.map(|lane| lane.ex_score).sum::<u32>(), sample.summary.ex_score);

    let snapshot = snapshot(&sample);
    assert_eq!(snapshot.player_name, PREVIEW_PLAYER_NAME);
    assert_eq!(snapshot.title, "SAMPLE SONG [ANOTHER]");
    assert!(!snapshot.ir.online);
    assert_eq!(snapshot.course_result.stage_count, 0);
    assert_eq!(snapshot.result_gauge_graph_type, snapshot.gauge_type);
}

#[test]
fn the_sample_course_result_is_consistent() {
    let sample = sample_course_result();
    let course = sample.course.as_ref().unwrap();
    let notes: u32 = (0..SAMPLE_STAGES.len())
        .map(|stage| bmz_gameplay::score::scored_note_count(&sample_chart(stage)))
        .sum();
    assert_consistent(&sample, notes);
    assert!(course.course_clear && !course.course_failed);
    assert_eq!((course.played_entries, course.total_entries), (4, 4));
    assert_eq!(sample.summary.gauge_type, GaugeType::Class);
    assert_eq!(
        course.entry_summaries.iter().map(|stage| stage.ex_score).sum::<u32>(),
        sample.summary.ex_score
    );
    assert!(course.course_titles[..4].iter().all(|title| title.starts_with("SAMPLE SONG")));
    assert!(course.trophy_results.iter().any(|trophy| trophy.achieved));

    let snapshot = snapshot(&sample);
    assert_eq!(snapshot.title, "SAMPLE COURSE");
    assert_eq!(snapshot.course_result.stage_count, 4);
    assert_eq!(snapshot.course_levels[..4], [Some(12), Some(10), Some(11), Some(12)]);
    let state = sample.lua_load_state(&SkinConfig::default());
    assert_eq!(state.text_values[&2], PREVIEW_PLAYER_NAME);
    assert_eq!(state.text_values[&150], "SAMPLE SONG [ANOTHER]");
    assert!(state.option_values[&290]);
}
