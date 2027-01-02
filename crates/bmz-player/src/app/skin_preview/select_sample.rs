//! 選曲の見本に使う、架空の曲一覧。
//!
//! 架空の譜面を本体と同じ読み込み・解析に通し、曲の行・密度グラフ・傾向レーダーは
//! 本体と同じ組み立てで作る。ノーツ数・密度・判定数・EX score・フォルダの集計は
//! そのため食い違わない。プロフィール・曲 DB・スコア DB・IR・ライバル・難易度表は
//! 読まない。

use std::collections::HashMap;

use bmz_chart::model::PlayableChart;
use bmz_core::input::InputDeviceKind;
use bmz_gameplay::rule::RuleMode;
use bmz_render::scene::{ChartRadar, SelectRowKind};
use bmz_render::snapshot::{DisplayJudgeCounts, FastSlowJudgeCounts};

use super::super::select_flow_mode_config::select_item_source_mode;
use super::super::select_flow_snapshot::{
    FolderNameSources, SelectOptionInputs, folder_directory, select_option_snapshot,
};
use super::super::select_search::SelectSearchRuntime;
use super::*;
use crate::ln_policy::{ChartLnCounts, ChartLnProfile, score_ln_policy};
use crate::play_key_modes::PlayKeyOptions;
use crate::screens::select_model::{
    DifficultyTableText, SelectChartRow, SelectFolderSummary, same_folder_difficulty_slots,
};
use crate::select_options::{ArrangeOption, DoubleOption, DoubleOptionScoreBucket, TargetOption};
use crate::storage::library_db::{
    ChartAnalysis, ChartAnalysisSummary, ChartGraphData, chart_radar,
};
use crate::storage::score_db::BestScoreSummary;

/// 見本のプレイの記録日時 (2026-01-01 12:00:00 UTC)。
const SAMPLE_PLAYED_AT: i64 = 1_767_268_800;
/// 見本の一覧を開いているフォルダ。実在しない。
const SAMPLE_FOLDER_PATH: &str = "preview/SAMPLE FOLDER";

struct SampleSong {
    title: &'static str,
    subtitle: &'static str,
    artist: &'static str,
    genre: &'static str,
    /// `#DIFFICULTY`。
    difficulty: u8,
    level: u32,
    bpm: u32,
    /// 中盤の BPM。`bpm` と同じなら変化しない。
    fast_bpm: u32,
    measures: u32,
    /// 16分いくつごとにノーツを置くか。
    gap: usize,
    long_notes: bool,
    /// `None` は未プレイ。
    clear: Option<ClearType>,
}

#[allow(clippy::too_many_arguments)]
const fn song(
    title: &'static str,
    subtitle: &'static str,
    artist: &'static str,
    genre: &'static str,
    (difficulty, level): (u8, u32),
    (bpm, fast_bpm): (u32, u32),
    (measures, gap): (u32, usize),
    long_notes: bool,
    clear: Option<ClearType>,
) -> SampleSong {
    SampleSong {
        title,
        subtitle,
        artist,
        genre,
        difficulty,
        level,
        bpm,
        fast_bpm,
        measures,
        gap,
        long_notes,
        clear,
    }
}

/// 曲の並び。先頭の3つは同じ曲の難易度違い。
#[rustfmt::skip]
const SONGS: [SampleSong; 14] = [
    song("SAMPLE SONG", "[NORMAL]", "SAMPLE ARTIST", "SAMPLE GENRE", (2, 4), (150, 150), (40, 4), false, Some(ClearType::FullCombo)),
    song("SAMPLE SONG", "[HYPER]", "SAMPLE ARTIST", "SAMPLE GENRE", (3, 8), (150, 150), (40, 2), false, Some(ClearType::Hard)),
    song("SAMPLE SONG", "[ANOTHER]", "SAMPLE ARTIST", "SAMPLE GENRE", (4, 12), (150, 150), (40, 1), true, Some(ClearType::Easy)),
    song("FIRST STEP", "", "PREVIEW UNIT", "POPS", (1, 2), (120, 120), (32, 4), false, Some(ClearType::Max)),
    song("MORNING LIGHT", "", "PREVIEW UNIT", "AMBIENT", (2, 5), (96, 96), (28, 4), true, Some(ClearType::Perfect)),
    song("CITY RUNNER", "", "SAMPLE BAND", "ROCK", (3, 7), (172, 172), (44, 2), false, Some(ClearType::Normal)),
    song("BLUE CIRCUIT", "", "DEMO MAKER", "TECHNO", (3, 9), (140, 180), (48, 2), false, Some(ClearType::ExHard)),
    song("PAPER PLANE", "", "DEMO MAKER", "HOUSE", (2, 6), (128, 128), (36, 3), true, Some(ClearType::AssistEasy)),
    song("NIGHT PARADE", "", "SAMPLE ORCHESTRA", "ORCHESTRA", (4, 10), (160, 160), (52, 2), true, Some(ClearType::LightAssistEasy)),
    song("IRON GARDEN", "", "PREVIEW WORKS", "HARDCORE", (4, 11), (190, 190), (44, 1), false, Some(ClearType::Failed)),
    song("GLASS TOWER", "", "PREVIEW WORKS", "TRANCE", (5, 12), (174, 200), (56, 1), true, Some(ClearType::Failed)),
    song("LAST SIGNAL", "", "SAMPLE ARTIST", "DRUM AND BASS", (4, 11), (175, 175), (48, 1), false, None),
    song("QUIET HARBOR", "", "SAMPLE BAND", "JAZZ", (1, 3), (88, 88), (24, 3), false, None),
    song("OVER THE HILL", "", "SAMPLE ORCHESTRA", "PROGRESSIVE", (5, 12), (144, 144), (60, 1), true, None),
];

/// 見本の架空の譜面（7K）。
fn sample_chart(index: usize, song: &SampleSong) -> PlayableChart {
    let mut bms = format!(
        "#PLAYER 1\n#TITLE {}\n#SUBTITLE {}\n#ARTIST {}\n#GENRE {}\n#PLAYLEVEL {}\n\
         #DIFFICULTY {}\n#RANK 2\n#TOTAL 400\n#BPM {}\n",
        song.title, song.subtitle, song.artist, song.genre, song.level, song.difficulty, song.bpm,
    );
    if song.fast_bpm != song.bpm {
        let middle = song.measures / 2;
        bms.push_str(&format!(
            "#BPM01 {}\n#BPM02 {}\n#{middle:03}08:01\n#{:03}08:02\n",
            song.fast_bpm,
            song.bpm,
            middle + 6,
        ));
    }
    const KEYS: [&str; 7] = ["11", "12", "13", "14", "15", "18", "19"];
    for measure in 0..song.measures {
        // 始めと終わりはまばらに、中盤は濃くする。
        let thin = measure < 4 || measure + 4 >= song.measures;
        let gap = if thin { song.gap * 2 } else { song.gap };
        let long = song.long_notes && measure % 4 == 3;
        for lane in 0..8 {
            let channel = KEYS.get(lane).copied().unwrap_or("16");
            let data: String = (0..16)
                .map(|slot| {
                    let step = measure as usize * 16 + slot + index * 3;
                    let chord = gap == 1 && step.is_multiple_of(4) && lane == (step * 3 + 4) % 7;
                    let note = if lane == 7 {
                        step.is_multiple_of(8 * gap)
                    } else {
                        // ロングノートの小節は、そのレーンに単押しを置かない。
                        !(long && lane == 0)
                            && slot % gap == 0
                            && (lane == step / gap * 3 % 7 || chord)
                    };
                    if note { "01" } else { "00" }
                })
                .collect();
            bms.push_str(&format!("#{:03}{channel}:{data}\n", measure + 1));
        }
        if long {
            bms.push_str(&format!("#{:03}51:0100000001000000\n", measure + 1));
        }
    }
    bmz_chart::import::import_chart_bytes_with_random_source(
        Path::new("preview.bms"),
        bms.as_bytes(),
        bmz_chart::import::BmsRandomSource::Seed(Some(0)),
        false,
    )
    .expect("the built-in preview chart is valid")
    .chart
}

fn list_item(index: usize, chart: &PlayableChart) -> ChartListItem {
    let source = &chart.metadata;
    let bpms = chart.timing_events.iter().filter_map(|event| match event.kind {
        bmz_chart::model::TimingEventKind::BpmChange { bpm } => Some(bpm),
        _ => None,
    });
    let (min_bpm, max_bpm) = bpms
        .fold((source.initial_bpm, source.initial_bpm), |(min, max), bpm| {
            (min.min(bpm), max.max(bpm))
        });
    let number = index as u8 + 1;
    ChartListItem {
        chart_id: i64::from(number),
        md5: [number; 16],
        sha256: [number; 32],
        title: source.title.clone(),
        subtitle: source.subtitle.clone(),
        artist: source.artist.clone(),
        subartist: source.subartist.clone(),
        genre: source.genre.clone(),
        difficulty_name: source.difficulty_name.clone(),
        play_level: source.play_level.clone(),
        mode: source.key_modes.source().raw().as_str().to_string(),
        total_notes: chart.total_notes,
        initial_bpm: source.initial_bpm,
        min_bpm,
        max_bpm,
        length_ms: chart.end_time.0 / 1_000,
        // 曲の難易度違いは同じフォルダに置く。
        folder_path: format!("{SAMPLE_FOLDER_PATH}/{}", source.title),
        stage_file: String::new(),
        banner_file: String::new(),
        backbmp_file: String::new(),
        preview_file: String::new(),
        has_document: false,
        has_bga: index.is_multiple_of(3),
        has_long_notes: !chart.long_notes.is_empty(),
        has_mines: false,
        has_bms_random: false,
        judge_rank: source.judge_rank,
        judge_rank_kind: source.judge_rank_spec.map(|spec| spec.kind),
        lr2_rank: None,
        lr2_dsc: false,
        bms_total: source.total.unwrap_or(0.0),
        ln_profile: ChartLnProfile::from_chart(chart),
        ln_counts: ChartLnCounts::from_chart(chart),
        kaleid: Default::default(),
    }
}

/// クリアランプに合う判定の内訳を持つ自己ベスト。
fn best_score(
    index: usize,
    chart: &ChartListItem,
    clear: ClearType,
    profile: &ProfileConfig,
) -> BestScoreSummary {
    let policy = score_ln_policy(profile.play.ln_mode_policy, chart.ln_profile);
    let notes = chart.scored_total_notes(policy);
    // 1000 ノーツあたりの (BAD+POOR, GOOD, GREAT)。
    let (bp_rate, good_rate, great_rate, gauge_type, gauge_value) = match clear {
        ClearType::Max => (0, 0, 0, GaugeType::ExHard, 100.0),
        ClearType::Perfect => (0, 0, 60, GaugeType::Hard, 100.0),
        ClearType::FullCombo => (0, 12, 110, GaugeType::Normal, 100.0),
        ClearType::ExHard => (8, 20, 140, GaugeType::ExHard, 46.0),
        ClearType::Hard => (15, 30, 180, GaugeType::Hard, 62.0),
        ClearType::Normal => (30, 50, 220, GaugeType::Normal, 86.0),
        ClearType::Easy => (40, 70, 250, GaugeType::Easy, 92.0),
        ClearType::LightAssistEasy | ClearType::AssistEasy => {
            (50, 80, 260, GaugeType::AssistEasy, 88.0)
        }
        ClearType::Failed | ClearType::NoPlay => (120, 110, 280, GaugeType::Normal, 38.0),
    };
    let share = |rate: u32| {
        let count = notes * rate / 1000;
        // 0 でない割合は、少なくとも1つ数える。
        if rate > 0 { count.max(1) } else { 0 }
    };
    let (bp, good, great) = (share(bp_rate), share(good_rate), share(great_rate));
    let pgreat = notes.saturating_sub(bp + good + great);
    let bad = bp / 2;
    let poor = bp - bad;
    let empty_poor = bp / 4;
    let judge_counts = DisplayJudgeCounts { pgreat, great, good, bad, poor, empty_poor };
    let split = |count: u32| (count / 2, count - count / 2);
    let (fast_pgreat, slow_pgreat) = split(pgreat);
    let (fast_great, slow_great) = split(great);
    let (fast_good, slow_good) = split(good);
    let (fast_bad, slow_bad) = split(bad);
    let (fast_poor, slow_poor) = split(poor);
    let (fast_empty_poor, slow_empty_poor) = split(empty_poor);
    // BAD / POOR で区切られた区間の長さの目安。
    let max_combo = if bp == 0 {
        notes
    } else {
        let average = (notes - bp) / (bp + 1);
        (average * 2).clamp(1, notes - bp)
    };
    let play_count = 1 + (index as u32 * 5) % 17;
    let clear_count = if clear == ClearType::Failed { 0 } else { 1 + play_count / 3 };
    BestScoreSummary {
        numeric_score_available: true,
        play_options: None,
        chart_sha256: chart.sha256,
        ln_policy: policy,
        double_option: DoubleOptionScoreBucket::Off,
        rule_mode: RuleMode::Beatoraja,
        clear_type: clear.as_str().to_string(),
        gauge_type: gauge_type.as_str().to_string(),
        gauge_value: Some(gauge_value),
        ex_score: pgreat * 2 + great,
        bp,
        cb: bp,
        max_combo,
        judge_counts,
        fast_slow_counts: FastSlowJudgeCounts {
            fast_pgreat,
            slow_pgreat,
            fast_great,
            slow_great,
            fast_good,
            slow_good,
            fast_bad,
            slow_bad,
            fast_poor,
            slow_poor,
            fast_empty_poor,
            slow_empty_poor,
        },
        play_count,
        clear_count,
        device_type: InputDeviceKind::Keyboard,
        played_at: SAMPLE_PLAYED_AT - index as i64 * 86_400,
        replay_path: String::new(),
    }
}

fn player_stats(scores: &[(&ChartListItem, &BestScoreSummary)]) -> PlayerStatsSnapshot {
    let mut stats = PlayerStatsSnapshot::default();
    // どのプレイも自己ベストと同じ内訳だったことにする。
    for (chart, score) in scores {
        let plays = u64::from(score.play_count);
        stats.play_count += plays;
        stats.clear_count += u64::from(score.clear_count);
        stats.playtime_seconds += plays * (chart.length_ms.max(0) as u64 / 1_000);
        stats.max_combo = stats.max_combo.max(score.max_combo);
        let judges = score.fast_slow_counts;
        for (total, count) in [
            (&mut stats.fast_pgreat, judges.fast_pgreat),
            (&mut stats.slow_pgreat, judges.slow_pgreat),
            (&mut stats.fast_great, judges.fast_great),
            (&mut stats.slow_great, judges.slow_great),
            (&mut stats.fast_good, judges.fast_good),
            (&mut stats.slow_good, judges.slow_good),
            (&mut stats.fast_bad, judges.fast_bad),
            (&mut stats.slow_bad, judges.slow_bad),
            (&mut stats.fast_poor, judges.fast_poor),
            (&mut stats.slow_poor, judges.slow_poor),
            (&mut stats.fast_empty_poor, judges.fast_empty_poor),
            (&mut stats.slow_empty_poor, judges.slow_empty_poor),
        ] {
            *total += plays * u64::from(count);
        }
    }
    stats
}

pub(super) struct SelectSample {
    pub(super) items: Vec<SelectItem>,
    pub(super) distributions: HashMap<i64, CachedSelectChartDistribution>,
    radars: HashMap<i64, ChartRadar>,
    pub(super) folder_summary: SelectFolderSummary,
    pub(super) player_stats: PlayerStatsSnapshot,
}

fn summarize<'a>(rows: impl IntoIterator<Item = &'a SelectChartRow>) -> SelectFolderSummary {
    let mut summary = SelectFolderSummary::default();
    for row in rows {
        if let (Some(chart), Some(key)) =
            (row.chart.as_ref(), row.best_score.as_ref().map(|score| score.ln_policy))
        {
            summary.add_chart(chart.scored_total_notes(key), row.best_score.as_ref());
        } else if let Some(chart) = row.chart.as_ref() {
            summary.add_chart(chart.total_notes, None);
        }
    }
    summary
}

/// 見本の曲一覧。フォルダ2つと、その下に曲が並ぶ。
pub(super) fn sample_select() -> SelectSample {
    let profile = ProfileConfig::new_default("preview", PREVIEW_PLAYER_NAME, 0);
    let mut distributions = HashMap::new();
    let mut radars = HashMap::new();
    let mut rows = Vec::with_capacity(SONGS.len());
    for (index, song) in SONGS.iter().enumerate() {
        let playable = sample_chart(index, song);
        let chart = list_item(index, &playable);
        let analysis = ChartAnalysis::from_chart(&playable);
        let summary = ChartAnalysisSummary {
            normal_notes: analysis.normal_notes,
            long_notes: analysis.long_notes,
            scratch_notes: analysis.scratch_notes,
            long_scratch_notes: analysis.long_scratch_notes,
            density: analysis.density,
            peak_density: analysis.peak_density,
            end_density: analysis.end_density,
            main_bpm: analysis.main_bpm,
        };
        let graph = ChartGraphData {
            distribution: analysis.distribution,
            speed_changes: analysis.speed_changes,
            lane_notes: analysis.lane_notes,
        };
        distributions.insert(chart.chart_id, CachedSelectChartDistribution::new(graph, &chart));
        radars.insert(chart.chart_id, chart_radar(&playable));
        let best_score = song.clear.map(|clear| best_score(index, &chart, clear, &profile));
        let played = best_score.is_some();
        rows.push(SelectChartRow {
            table_mode: None,
            chart_analysis: Some(summary),
            has_document: false,
            fallback_title: chart.title.clone(),
            fallback_artist: chart.artist.clone(),
            entry_sha256: None,
            download_metadata: Default::default(),
            last_played_at: best_score.as_ref().map(|score| score.played_at),
            best_score,
            lr2_added_at: None,
            replay_slots: [played, played && index.is_multiple_of(2), false, false],
            favorite_chart: index == 2,
            favorite_song: index == 6,
            table_level: String::new(),
            table_text: DifficultyTableText::default(),
            difficulty_group: None,
            chart: Some(chart),
        });
    }

    let scores: Vec<_> = rows
        .iter()
        .filter_map(|row| Some((row.chart.as_ref()?, row.best_score.as_ref()?)))
        .collect();
    let player_stats = player_stats(&scores);
    let folder_summary = summarize(&rows);
    let folder = |name: &str, rows: &[SelectChartRow]| SelectItem::Folder {
        path: format!("{SAMPLE_FOLDER_PATH}/{name}"),
        name: name.to_string(),
        kind: SelectRowKind::Folder,
        summary: Some(summarize(rows)),
    };
    let mut items = vec![folder("SAMPLE PACK A", &rows[..9]), folder("SAMPLE PACK B", &rows[9..])];
    items.extend(rows.into_iter().map(SelectItem::Chart));
    SelectSample { items, distributions, radars, folder_summary, player_stats }
}

impl SelectSample {
    /// カーソルが一覧を1周する長さ。
    pub(super) fn loop_duration(&self) -> Duration {
        CURSOR_STEP * self.items.len() as u32
    }

    /// `elapsed` の時点の選曲画面。`profile` は利用者のものではなく
    /// [`sample_profile`](super::result_sample::sample_profile) と同じ作りのもの。
    pub(super) fn snapshot(&self, profile: &ProfileConfig, elapsed: Duration) -> SelectSnapshot {
        let step_us = CURSOR_STEP.as_micros();
        let step = (elapsed.as_micros() / step_us) as usize;
        let since = Duration::from_micros((elapsed.as_micros() % step_us) as u64);
        let index = step % self.items.len();
        let selected = &self.items[index];
        let app_config = AppConfig::default();

        // 曲バーは本体と同じ時計で1行ぶん動かす。
        let scroll_remaining = if step == 0 {
            0.0
        } else {
            let started = Instant::now();
            let mut scroll = SelectBarScroll::default();
            let duration = u64::from(select_scroll_duration_low_ms(&app_config));
            scroll.move_by(1, started, Duration::from_millis(duration));
            scroll.remaining_at(started + since)
        };
        let rows_around = |center: usize| {
            select_snapshot_rows_with_rival(
                &self.items,
                center,
                SELECT_VISIBLE_ROWS,
                profile,
                &app_config,
                false,
                None,
                &self.distributions,
                None,
            )
        };
        let mut rows = rows_around(index);
        let chart = match selected {
            SelectItem::Chart(row) => row.chart.as_ref(),
            _ => None,
        };
        if let Some(chart) = chart
            && let Some(row) = rows.iter_mut().find(|row| row.index as usize == index)
        {
            row.same_folder_difficulties = Some(self.same_folder_difficulties(chart));
        }
        let bar_scroll_rows = (scroll_remaining.trunc() != 0.0).then(|| {
            let mut displayed =
                rows_around(select_scroll_center_index(index, self.items.len(), scroll_remaining));
            for row in &mut displayed {
                if let Some(selected_row) = rows.iter().find(|other| other.index == row.index) {
                    row.clone_from(selected_row);
                }
            }
            displayed
        });

        let key_options = PlayKeyOptions::for_profile(
            SessionMode::Normal,
            false,
            DoubleOption::Off,
            Default::default(),
        );
        let planned = select_item_source_mode(Some(selected), SelectModeFilter::All)
            .map(|source| key_options.resolve(source));
        let mode_config =
            planned.map(|keys| keys.modes().input()).map(|mode| profile.play_mode_config(mode));
        let options = select_option_snapshot(SelectOptionInputs {
            profile,
            selected: Some(selected),
            ir_battle_active: false,
            planned,
            conversion_buttons: conversion_buttons_for_profile(profile, DoubleOption::Off),
            mode_config: mode_config.as_ref(),
            arrange: ArrangeOption::Normal,
            arrange_2p: ArrangeOption::Normal,
            target: &TargetOption::RankAaa,
            gauge: GaugeTypeConfig::Normal,
            gauge_auto_shift: GaugeAutoShiftConfig::Off,
            bottom_shiftable_gauge: profile.play.bottom_shiftable_gauge,
            double_option: DoubleOption::Off,
            hs_fix: HsFixOption::Off,
            session_mode: SessionMode::Normal,
            effective_session_mode: SessionMode::Normal,
            mode_filter: SelectModeFilter::All,
            difficulty_filter: SelectDifficultyFilter::All,
            sort: SelectSort::Title,
        });

        let locale = profile.ui.locale();
        let text = Localizer::new(locale);
        let table = |url: &str| TableBreadcrumb {
            name: crate::screens::select_model::fallback_table_name(url),
            symbol: String::new(),
        };
        let folder_stack = [SAMPLE_FOLDER_PATH.to_string()];
        let directory = folder_directory(
            &folder_stack,
            &[None],
            &FolderNameSources { text, virtual_folders: None, table: &table },
        );
        let (search_word, search_word_alpha, search_caret_byte_index) =
            SelectSearchRuntime::new(Instant::now())
                .display_word(false, text.text("select-search-placeholder"));
        let micros =
            |duration: Duration| TimeUs(i64::try_from(duration.as_micros()).unwrap_or(i64::MAX));
        let chart_id = chart.map(|chart| chart.chart_id);
        SelectSnapshot {
            time: micros(elapsed),
            player_name: PREVIEW_PLAYER_NAME.to_string(),
            selection_time: micros(since),
            option_panel_time: micros(elapsed),
            chart_count: self.items.len() as u32,
            selected_index: index as u32,
            bar_scroll_direction: if scroll_remaining == 0.0 {
                0
            } else {
                scroll_remaining.signum() as i32
            },
            bar_scroll_progress: select_scroll_fraction(scroll_remaining),
            bar_scroll_rows,
            selected_chart_id: chart_id,
            chart_radar: chart_id.and_then(|id| self.radars.get(&id).copied()),
            lane_note_counts: chart_id
                .and_then(|id| self.distributions.get(&id))
                .map(|chart| chart.lane_note_counts)
                .unwrap_or([None; LANE_COUNT]),
            selected_replay_slot: match selected {
                SelectItem::Chart(row) => (0..4).find(|slot| row.replay_slots[usize::from(*slot)]),
                _ => None,
            },
            selected_title: selected.display_name_for_locale(locale),
            rows,
            current_folder: "SAMPLE FOLDER".to_string(),
            directory,
            current_folder_lamp_counts: Some(self.folder_summary.lamp_counts),
            current_folder_score_rank_counts: Some(self.folder_summary.score_rank_counts),
            player_stats: self.player_stats.clone(),
            search_word,
            search_word_alpha,
            search_caret_byte_index,
            skin_cursor_hidden: true,
            ..options
        }
    }

    fn same_folder_difficulties(
        &self,
        selected: &ChartListItem,
    ) -> [bmz_render::scene::SelectSameFolderDifficulty; 5] {
        same_folder_difficulty_slots(self.items.iter().filter_map(|item| {
            let SelectItem::Chart(row) = item else {
                return None;
            };
            let chart = row.chart.as_ref().filter(|chart| {
                chart.folder_path == selected.folder_path && chart.mode == selected.mode
            })?;
            let clear = row
                .best_score
                .as_ref()
                .map_or(0, |score| i64::from(ClearType::rank_from_label(&score.clear_type)));
            Some((chart, clear))
        }))
    }
}

#[cfg(test)]
#[path = "select_sample_tests.rs"]
mod tests;
