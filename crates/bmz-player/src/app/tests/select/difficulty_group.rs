//! 同曲まとめ（難易度表示「まとめる」）。Arena oraja の `BarManagerDifficultyGroupingTest` と
//! 同じ動きを確かめる。譜面の難易度は `#DIFFICULTY` の名前（NORMAL=2 / HYPER=3 / ANOTHER=4）で表す。
use super::*;
use crate::config::profile_config::{DifficultyDisplay, ProfileConfig};

fn row(id: usize, folder: &str, mode: &str, difficulty: &str, level: u32) -> SelectChartRow {
    let mut row = select_chart_row(id);
    let chart = row.chart.as_mut().unwrap();
    chart.title = format!("song-{id}");
    chart.folder_path = folder.to_string();
    chart.mode = mode.to_string();
    chart.difficulty_name = difficulty.to_string();
    chart.play_level = level.to_string();
    row
}

fn chart_id(item: &SelectItem) -> i64 {
    let SelectItem::Chart(row) = item else { panic!("expected a chart row") };
    row.chart.as_ref().unwrap().chart_id
}

fn chart_row(item: &SelectItem) -> &SelectChartRow {
    let SelectItem::Chart(row) = item else { panic!("expected a chart row") };
    row
}

fn variant_ids(row: &SelectChartRow) -> Vec<i64> {
    row.difficulty_group
        .as_ref()
        .unwrap()
        .variants
        .iter()
        .map(|variant| variant.chart.as_ref().unwrap().chart_id)
        .collect()
}

fn representative_id(row: &SelectChartRow) -> i64 {
    row.chart.as_ref().unwrap().chart_id
}

#[test]
fn groups_only_charts_from_the_same_folder_and_key_mode() {
    let hyper = row(1, "same-folder", "7K", "HYPER", 9);
    let double = row(2, "same-folder", "14K", "HYPER", 9);
    let normal = row(3, "same-folder", "7K", "NORMAL", 5);
    let unrelated = row(4, "other-folder", "7K", "BEGINNER", 3);
    let mut items = vec![
        SelectItem::Chart(hyper),
        SelectItem::Chart(double),
        SelectItem::Chart(normal),
        SelectItem::Chart(unrelated),
    ];

    group_select_difficulties(&mut items, 3, Some(3));

    assert_eq!(items.iter().map(chart_id).collect::<Vec<_>>(), [3, 2, 4]);
    let song = chart_row(&items[0]);
    assert_eq!(variant_ids(song), [3, 1]);
    assert_eq!(representative_id(song), 3, "the previously selected chart is the representative");
    assert!(chart_row(&items[1]).difficulty_group.is_none());
    assert!(chart_row(&items[2]).difficulty_group.is_none());
}

#[test]
fn cycles_difficulty_then_level_and_wraps() {
    let another = row(1, "folder", "7K", "ANOTHER", 8);
    let normal = row(2, "folder", "7K", "NORMAL", 5);
    let hyper_low = row(3, "folder", "7K", "HYPER", 8);
    let hyper_high = row(4, "folder", "7K", "HYPER", 9);
    let mut items = vec![
        SelectItem::Chart(hyper_high),
        SelectItem::Chart(another),
        SelectItem::Chart(normal),
        SelectItem::Chart(hyper_low),
    ];
    group_select_difficulties(&mut items, 0, None);

    let mut current = chart_row(&items[0]).clone();
    assert_eq!(variant_ids(&current), [2, 3, 4, 1]);
    let mut seen = vec![representative_id(&current)];
    for _ in 0..4 {
        current = cycle_difficulty_variant(&current).unwrap();
        seen.push(representative_id(&current));
    }
    assert_eq!(seen, [2, 3, 4, 1, 2]);
}

#[test]
fn a_single_chart_has_nothing_to_cycle() {
    let mut items = vec![SelectItem::Chart(row(1, "folder", "7K", "NORMAL", 5))];
    group_select_difficulties(&mut items, 1, None);
    assert!(chart_row(&items[0]).difficulty_group.is_none());
    assert!(cycle_difficulty_variant(chart_row(&items[0])).is_none());
}

#[test]
fn blank_folders_remain_separate_charts() {
    let mut items = vec![
        SelectItem::Chart(row(1, "", "7K", "BEGINNER", 1)),
        SelectItem::Chart(row(2, "", "7K", "NORMAL", 2)),
    ];
    group_select_difficulties(&mut items, 3, None);
    assert_eq!(items.iter().map(chart_id).collect::<Vec<_>>(), [1, 2]);
    assert!(items.iter().all(|item| chart_row(item).difficulty_group.is_none()));
}

#[test]
fn missing_table_entries_are_not_grouped() {
    let mut missing = row(1, "folder", "7K", "NORMAL", 2);
    missing.chart = None;
    let mut items = vec![
        SelectItem::Chart(missing),
        SelectItem::Chart(row(2, "folder", "7K", "HYPER", 3)),
        SelectItem::Chart(row(3, "folder", "7K", "ANOTHER", 4)),
    ];
    group_select_difficulties(&mut items, 1, None);
    assert_eq!(items.len(), 2);
    assert!(chart_row(&items[0]).chart.is_none());
    assert_eq!(variant_ids(chart_row(&items[1])), [2, 3]);
}

#[test]
fn the_difficulty_stage_applies_to_every_grouped_song() {
    let mut items = vec![
        SelectItem::Chart(row(1, "first", "7K", "NORMAL", 5)),
        SelectItem::Chart(row(2, "first", "7K", "HYPER", 9)),
        SelectItem::Chart(row(3, "second", "7K", "BEGINNER", 2)),
        SelectItem::Chart(row(4, "second", "7K", "HYPER", 8)),
    ];
    group_select_difficulties(&mut items, 3, None);
    assert_eq!(items.iter().map(chart_id).collect::<Vec<_>>(), [2, 4]);
}

#[test]
fn the_stage_falls_back_to_the_nearest_lower_difficulty_then_the_lowest() {
    let charts = || {
        vec![
            SelectItem::Chart(row(1, "first", "7K", "NORMAL", 5)),
            SelectItem::Chart(row(2, "first", "7K", "ANOTHER", 11)),
        ]
    };
    let mut stage_three = charts();
    group_select_difficulties(&mut stage_three, 3, None);
    let mut stage_one = charts();
    group_select_difficulties(&mut stage_one, 1, None);
    assert_eq!(chart_id(&stage_three[0]), 1);
    assert_eq!(chart_id(&stage_one[0]), 1);
}

#[test]
fn the_previously_selected_chart_beats_the_stage() {
    let mut items = vec![
        SelectItem::Chart(row(1, "first", "7K", "NORMAL", 5)),
        SelectItem::Chart(row(2, "first", "7K", "HYPER", 9)),
    ];
    group_select_difficulties(&mut items, 3, Some(1));
    assert_eq!(chart_id(&items[0]), 1);
}

#[test]
fn a_difficulty_filter_keeps_the_requested_stage_or_the_highest_per_song() {
    let mut items = vec![
        SelectItem::Chart(row(1, "first", "7K", "NORMAL", 5)),
        SelectItem::Chart(row(2, "first", "7K", "HYPER", 9)),
        SelectItem::Chart(row(3, "second", "7K", "BEGINNER", 2)),
        SelectItem::Chart(row(4, "second", "7K", "ANOTHER", 11)),
    ];
    apply_select_difficulty_filter(&mut items, SelectDifficultyFilter::Hyper);
    assert_eq!(items.iter().map(chart_id).collect::<Vec<_>>(), [2, 4]);
    // The filter runs before grouping, so every song is already a single chart.
    group_select_difficulties(&mut items, 1, None);
    assert!(items.iter().all(|item| chart_row(item).difficulty_group.is_none()));
}

#[test]
fn each_variant_keeps_its_own_table_level() {
    let mut normal = row(1, "folder", "7K", "NORMAL", 5);
    normal.table_level = "★4".to_string();
    let mut hyper = row(2, "folder", "7K", "HYPER", 9);
    hyper.table_level = "★6".to_string();
    let mut items = vec![SelectItem::Chart(normal), SelectItem::Chart(hyper)];
    group_select_difficulties(&mut items, 2, None);

    let normal = chart_row(&items[0]);
    assert_eq!(normal.table_level, "★4");
    let hyper = cycle_difficulty_variant(normal).unwrap();
    assert_eq!(hyper.table_level, "★6");
}

#[test]
fn a_slot_selects_the_chart_of_that_difficulty() {
    let mut items = vec![
        SelectItem::Chart(row(1, "folder", "7K", "NORMAL", 5)),
        SelectItem::Chart(row(2, "folder", "7K", "HYPER", 8)),
        SelectItem::Chart(row(3, "folder", "7K", "HYPER", 9)),
    ];
    group_select_difficulties(&mut items, 2, None);
    let normal = chart_row(&items[0]);

    // The higher level wins when a slot holds several charts, like the LR2 slot lamps.
    assert_eq!(representative_id(&difficulty_variant_for_code(normal, 3).unwrap()), 3);
    assert!(difficulty_variant_for_code(normal, 2).is_none(), "already the representative");
    assert!(difficulty_variant_for_code(normal, 4).is_none(), "no ANOTHER chart");
    assert_eq!(difficulty_stage_of(normal), Some(2));
}

#[test]
fn switching_keeps_updates_made_to_the_previous_representative() {
    let mut items = vec![
        SelectItem::Chart(row(1, "folder", "7K", "NORMAL", 5)),
        SelectItem::Chart(row(2, "folder", "7K", "HYPER", 9)),
    ];
    group_select_difficulties(&mut items, 2, None);
    let SelectItem::Chart(normal) = &mut items[0] else { unreachable!() };
    normal.best_score = Some(best_score_with_replay(120, ""));
    normal.favorite_chart = true;

    let hyper = cycle_difficulty_variant(normal).unwrap();
    let back = cycle_difficulty_variant(&hyper).unwrap();

    assert_eq!(representative_id(&back), 1);
    assert_eq!(back.best_score.as_ref().map(|score| score.ex_score), Some(120));
    assert!(back.favorite_chart);
    assert!(hyper.best_score.is_none());
}

#[test]
fn row_updates_reach_every_variant() {
    let mut items = vec![
        SelectItem::Chart(row(1, "folder", "7K", "NORMAL", 5)),
        SelectItem::Chart(row(2, "folder", "7K", "HYPER", 9)),
    ];
    group_select_difficulties(&mut items, 2, None);
    let SelectItem::Chart(song) = &mut items[0] else { unreachable!() };

    song.for_each_variant_mut(|row| {
        if row.chart.as_ref().is_some_and(|chart| chart.chart_id == 2) {
            row.best_score = Some(best_score_with_replay(150, ""));
        }
    });

    let hyper = cycle_difficulty_variant(song).unwrap();
    assert_eq!(hyper.best_score.as_ref().map(|score| score.ex_score), Some(150));
    assert_eq!(song.variant_charts().count(), 3, "the representative plus both variants");
}

#[test]
fn sorting_uses_the_representative_of_each_group() {
    let mut items = vec![
        SelectItem::Chart(row(1, "low", "7K", "NORMAL", 3)),
        SelectItem::Chart(row(2, "low", "7K", "ANOTHER", 12)),
        SelectItem::Chart(row(3, "mid", "7K", "NORMAL", 8)),
    ];
    group_select_difficulties(&mut items, 4, None);
    apply_select_sort(&mut items, SelectSort::Level);
    assert_eq!(items.iter().map(chart_id).collect::<Vec<_>>(), [3, 2]);
}

#[test]
fn only_the_grouped_display_groups_lists_other_than_same_folder() {
    let mut profile = ProfileConfig::new_default("default", "Player", 0);
    let folder = vec!["folder".to_string()];
    assert!(!select_groups_difficulties(&profile, &folder));
    profile.select.difficulty_display = DifficultyDisplay::Grouped;
    assert!(select_groups_difficulties(&profile, &[]));
    assert!(select_groups_difficulties(&profile, &folder));
    assert!(!select_groups_difficulties(&profile, &[same_folder_path("songs/example")]));
}

#[test]
fn separate_display_moves_by_difficulty_slot_not_visual_order() {
    let items = vec![
        SelectItem::Chart(row(1, "same", "7K", "HYPER", 9)),
        SelectItem::Chart(row(2, "other", "7K", "BEGINNER", 1)),
        SelectItem::Chart(row(3, "same", "7K", "NORMAL", 5)),
        SelectItem::Chart(row(4, "same", "7K", "HYPER", 8)),
        SelectItem::Chart(row(5, "same", "9K", "HYPER", 38)),
        SelectItem::Chart(row(6, "same", "9K", "ANOTHER", 46)),
    ];
    // HYPER in the same folder: the higher level wins and the other folder is ignored.
    assert_eq!(sibling_chart_index(&items, "same", "7K", 3), Some(0));
    assert_eq!(sibling_chart_index(&items, "same", "7K", 2), Some(2));
    // Another key mode is never a target, even when only it has the difficulty.
    assert_eq!(sibling_chart_index(&items, "same", "7K", 4), None);
    assert_eq!(sibling_chart_index(&items, "same", "9K", 3), Some(4));
    assert_eq!(sibling_chart_index(&items, "same", "9K", 4), Some(5));
    assert_eq!(sibling_chart_index(&items, "same", "9K", 2), None);
}

#[test]
fn random_select_picks_from_every_variant_of_a_group() {
    let mut items = vec![
        SelectItem::Chart(row(1, "folder", "7K", "NORMAL", 5)),
        SelectItem::Chart(row(2, "folder", "7K", "HYPER", 9)),
        SelectItem::Chart(row(3, "other", "7K", "NORMAL", 4)),
    ];
    group_select_difficulties(&mut items, 2, None);
    assert_eq!(items.len(), 2);
    let config = crate::config::profile_config::SelectStateConfig {
        random_select: true,
        ..Default::default()
    };
    let random = crate::screens::select_model::random_select_items_from_items(&items, &config);
    let [SelectItem::Executable(row)] = random.as_slice() else { panic!("one random item") };
    assert_eq!(row.chart_ids, [1, 2, 3]);
}

#[test]
fn separate_button_cycle_follows_difficulty_order_and_wraps() {
    let items = vec![
        SelectItem::Chart(row(1, "same", "7K", "HYPER", 9)),
        SelectItem::Chart(row(2, "other", "7K", "BEGINNER", 1)),
        SelectItem::Chart(row(3, "same", "7K", "NORMAL", 5)),
        SelectItem::Chart(row(4, "same", "7K", "ANOTHER", 12)),
        SelectItem::Chart(row(5, "same", "14K", "NORMAL", 5)),
    ];
    // NORMAL(2) -> HYPER(0) -> ANOTHER(3) -> NORMAL(2). Other folders and key modes are skipped.
    assert_eq!(next_difficulty_chart_index(&items, 2), Some(0));
    assert_eq!(next_difficulty_chart_index(&items, 0), Some(3));
    assert_eq!(next_difficulty_chart_index(&items, 3), Some(2));
    // A chart with no sibling stays put.
    assert_eq!(next_difficulty_chart_index(&items, 1), None);
    assert_eq!(next_difficulty_chart_index(&items, 4), None);
    assert_eq!(next_difficulty_chart_index(&items, 99), None);
}

#[test]
fn separate_button_cycle_ignores_folders_without_a_path_and_non_charts() {
    let items = vec![
        SelectItem::Chart(row(1, "", "7K", "NORMAL", 5)),
        SelectItem::Chart(row(2, "", "7K", "HYPER", 9)),
    ];
    assert_eq!(next_difficulty_chart_index(&items, 0), None);
}

fn two_songs() -> Vec<SelectItem> {
    vec![
        SelectItem::Chart(row(1, "first", "7K", "NORMAL", 5)),
        SelectItem::Chart(row(2, "first", "7K", "HYPER", 9)),
        SelectItem::Chart(row(3, "second", "7K", "BEGINNER", 2)),
        SelectItem::Chart(row(4, "second", "7K", "ANOTHER", 11)),
        SelectItem::Chart(row(5, "single", "7K", "HYPER", 7)),
    ]
}

#[test]
fn switching_the_stage_redisplays_every_grouped_song_at_that_stage() {
    let mut items = two_songs();
    group_select_difficulties(&mut items, 2, None);
    assert_eq!(items.iter().map(chart_id).collect::<Vec<_>>(), [1, 3, 5]);

    // HYPER (3): "first" has it; "second" falls back to BEGINNER (nearest lower).
    assert!(apply_difficulty_stage_to_groups(&mut items, 3, None));
    assert_eq!(items.iter().map(chart_id).collect::<Vec<_>>(), [2, 3, 5]);
    // ANOTHER (4): "first" has none, so its nearest lower HYPER stays; "second" has it.
    assert!(apply_difficulty_stage_to_groups(&mut items, 4, None));
    assert_eq!(items.iter().map(chart_id).collect::<Vec<_>>(), [2, 4, 5]);
    // Nothing changes when every row already shows that stage.
    assert!(!apply_difficulty_stage_to_groups(&mut items, 4, None));
    // The row count and order never change, so the cursor stays on the same song.
    assert_eq!(items.len(), 3);
}

#[test]
fn the_stage_skips_the_selected_row_and_keeps_updates_to_other_rows() {
    let mut items = two_songs();
    group_select_difficulties(&mut items, 2, None);
    let SelectItem::Chart(first) = &mut items[0] else { unreachable!() };
    first.best_score = Some(best_score_with_replay(77, ""));

    assert!(apply_difficulty_stage_to_groups(&mut items, 3, Some(1)));
    // Row 1 ("second") is skipped, so it still shows NORMAL-side BEGINNER.
    assert_eq!(items.iter().map(chart_id).collect::<Vec<_>>(), [2, 3, 5]);
    // Going back to NORMAL restores the chart whose update was written back.
    assert!(apply_difficulty_stage_to_groups(&mut items, 2, None));
    let first = chart_row(&items[0]);
    assert_eq!(representative_id(first), 1);
    assert!(first.best_score.is_some());
}

#[test]
fn the_stage_leaves_ungrouped_rows_alone() {
    let mut items = vec![SelectItem::Chart(row(1, "only", "7K", "HYPER", 7))];
    group_select_difficulties(&mut items, 1, None);
    assert!(!apply_difficulty_stage_to_groups(&mut items, 5, None));
    assert_eq!(chart_id(&items[0]), 1);
}
