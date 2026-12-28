//! Result 画面の組み立てのうち、結果（[`ResultSummary`]）とプロファイルから決まる部分。
//!
//! 本体のリザルトと動画出力で共有する。画面の状態（経過時間・IR・カーソルなど）は
//! [`ResultSceneState`] で呼び出し側が渡す。

use super::*;
use crate::screens::course_session::CourseResultSummary;
use bmz_render::scene::ResultSnapshot;

/// 結果とプロファイルからは決まらない、リザルト画面の状態。
pub(crate) struct ResultSceneState {
    pub difficulty_tables: bmz_render::snapshot::DifficultyTableMemberships,
    pub lr2_progress: bmz_render::skin::Lr2ResultProgress,
    pub skin_attempt: bmz_render::snapshot::SkinAttemptState,
    pub skin_offsets: bmz_render::skin_offset::SkinOffsetValues,
    pub skin_cursor_hidden: bool,
    pub mouse_position: Option<(f32, f32)>,
    pub result_failed: bool,
    pub autoplay: bool,
    pub double_option: DoubleOption,
    pub lane_scores: [Option<bmz_render::scene::ResultLaneScore>; LANE_COUNT],
    pub rule_mode: bmz_gameplay::rule::RuleMode,
    pub ln_score_policy_index: Option<usize>,
    pub result_gauge_graph_type: i32,
    pub result_panel: i32,
    pub result_panel_changed_at_ms: Option<i32>,
    pub favorite_chart: bool,
    pub favorite_song: bool,
    pub score_save_enabled: bool,
    pub elapsed_time: TimeUs,
    pub fadeout_elapsed: Option<TimeUs>,
    pub table_text_primary: String,
    pub table_text_secondary: String,
    pub table_text_fallback: String,
    pub stagefile_background: bool,
    pub stagefile_image_size: Option<bmz_render::skin::SkinImageSize>,
    pub course_stage: Option<CourseStageMarker>,
    pub course_titles: [String; 10],
    pub course_levels: [Option<u16>; 10],
    pub course_result: bmz_render::scene::CourseResultSkinSnapshot,
    pub ir: bmz_render::scene::ResultIrSnapshot,
    pub play_ir: Option<bmz_render::scene::ResultPlayIr>,
    pub player_stats: bmz_render::scene::PlayerStatsSnapshot,
}

/// 画面の大きさ・稼働時間・入力などの毎フレームの値は、呼び出し側が後から入れる。
pub(crate) fn result_snapshot(
    summary: &ResultSummary,
    profile: &crate::config::profile_config::ProfileConfig,
    state: ResultSceneState,
) -> ResultSnapshot {
    ResultSnapshot {
        chart_md5: summary.chart_md5,
        chart_sha256: summary.chart_sha256,
        difficulty_tables: state.difficulty_tables,
        screen_size: [0, 0],
        last_played_at: summary.last_played_at,
        fail_measure: summary.fail_measure,
        lr2_progress: state.lr2_progress,
        operating_time_ms: 0,
        player_name: String::new(),
        effective_target_name: summary.effective_target_name.clone(),
        target: summary.target.as_string(),
        current_fps: 0,
        skin_input: Default::default(),
        skin_attempt: state.skin_attempt,
        skin_offsets: state.skin_offsets,
        skin_cursor_hidden: state.skin_cursor_hidden,
        mouse_position: state.mouse_position,
        hispeed_auto_adjust: profile.lane.hispeed_auto_adjust,
        clear_type: summary.clear_type,
        result_failed: state.result_failed,
        autoplay: state.autoplay,
        arrange: summary.arrange.as_str().to_string(),
        arrange_2p: summary.arrange_2p.as_str().to_string(),
        double_option: state.double_option.as_str().to_string(),
        lane_shuffle_pattern: summary.lane_shuffle_pattern.clone(),
        ex_score: summary.ex_score,
        ex_score_rate: summary.ex_score_rate(),
        max_combo: summary.max_combo,
        bp: summary.bp,
        cb: summary.cb,
        gauge_value: summary.gauge_value,
        gauge_type: summary.gauge_type as i32,
        total_notes: summary.total_notes,
        lane_scores: state.lane_scores,
        duration_ms: summary.duration_ms,
        note_display_duration_ms: Some(WinitApp::configured_note_display_duration_ms(
            &profile.play_mode_config(profile.active_play_mode),
        )),
        initial_bpm: summary.initial_bpm,
        min_bpm: result_min_bpm(summary),
        max_bpm: result_max_bpm(summary),
        main_bpm: result_main_bpm(summary),
        total_gauge: summary.total_gauge,
        judge_rank: summary.judge_rank,
        note_judge_window: summary.note_judge_window,
        key_mode: summary.key_mode,
        has_long_notes: summary.has_long_notes,
        ln_mode_index: result_long_note_mode_index(summary.long_note_mode),
        rule_mode_index: crate::skin_extension::rule_mode_index(state.rule_mode),
        judge_plugin_name: summary.judge_plugin.as_deref().map(Into::into),
        ln_score_policy_index: state.ln_score_policy_index,
        result_gauge_graph_type: state.result_gauge_graph_type,
        result_panel: state.result_panel,
        result_panel_changed_at_ms: state.result_panel_changed_at_ms,
        favorite_chart: state.favorite_chart,
        favorite_song: state.favorite_song,
        judge_counts: DisplayJudgeCounts {
            pgreat: summary.judge_counts.pgreat,
            great: summary.judge_counts.great,
            good: summary.judge_counts.good,
            bad: summary.judge_counts.bad,
            poor: summary.judge_counts.poor,
            empty_poor: summary.judge_counts.empty_poor,
        },
        fast_slow_counts: FastSlowJudgeCounts {
            fast_pgreat: summary.fast_slow_counts.fast_pgreat,
            slow_pgreat: summary.fast_slow_counts.slow_pgreat,
            fast_great: summary.fast_slow_counts.fast_great,
            slow_great: summary.fast_slow_counts.slow_great,
            fast_good: summary.fast_slow_counts.fast_good,
            slow_good: summary.fast_slow_counts.slow_good,
            fast_bad: summary.fast_slow_counts.fast_bad,
            slow_bad: summary.fast_slow_counts.slow_bad,
            fast_poor: summary.fast_slow_counts.fast_poor,
            slow_poor: summary.fast_slow_counts.slow_poor,
            fast_empty_poor: summary.fast_slow_counts.fast_empty_poor,
            slow_empty_poor: summary.fast_slow_counts.slow_empty_poor,
        },
        score_save_enabled: state.score_save_enabled,
        assist_flags: profile.play.assist.flags(),
        assist_extra_note_depth: profile.play.assist.extra_note_depth,
        assist_mine_mode: profile.play.assist.mine_mode as i64,
        assist_scroll_mode: profile.play.assist.scroll_mode as i64,
        assist_long_note_mode: profile.play.assist.long_note_mode as i64,
        auto_scratch: profile.play.assist.auto_scratch,
        score_history_id: summary.score_history_id,
        replay_saved: !summary.replay_path.is_empty()
            || summary.saved_replay_slots.iter().any(|saved| *saved),
        replay_slots: summary.replay_slots,
        saved_replay_slots: summary.saved_replay_slots,
        best_ex_score: summary.best_ex_score,
        best_clear_type: summary.best_clear_type,
        target_ex_score: summary.target_ex_score,
        best_max_combo: summary.best_max_combo,
        target_max_combo: summary.target_max_combo,
        best_bp: summary.best_bp,
        target_bp: summary.target_bp,
        previous_best_ex_score: summary.previous_best_ex_score,
        previous_best_clear_type: summary.previous_best_clear_type,
        previous_best_max_combo: summary.previous_best_max_combo,
        previous_best_bp: summary.previous_best_bp,
        target_clear_type: summary.target_clear_type,
        elapsed_time: state.elapsed_time,
        fadeout_elapsed: state.fadeout_elapsed,
        title: summary.title.clone(),
        subtitle: summary.subtitle.clone(),
        artist: summary.artist.clone(),
        subartist: summary.subartist.clone(),
        genre: summary.genre.clone(),
        difficulty_name: summary.difficulty_name.clone(),
        play_level: summary.play_level.clone(),
        table_text_primary: state.table_text_primary,
        table_text_secondary: state.table_text_secondary,
        table_text_fallback: state.table_text_fallback,
        stagefile_background: state.stagefile_background,
        stagefile_image_size: state.stagefile_image_size,
        course_stage: state.course_stage,
        course_titles: state.course_titles,
        battle_opponent: summary.battle_opponent.clone(),
        course_levels: state.course_levels,
        course_result: state.course_result,
        graph: summary.graph.clone(),
        overlay: OverlaySnapshot::default(),
        ir: state.ir,
        play_ir: state.play_ir,
        player_stats: state.player_stats,
    }
}

/// Result を開いたときに表示する展開パネル（0=非表示、1=IR、2=グラフ）。
pub(crate) fn initial_result_panel(
    document: Option<&bmz_render::skin::SkinDocument>,
    ranking_available: bool,
) -> i32 {
    document
        .and_then(|document| {
            document
                .result_panel
                .map(|config| match config.default {
                    bmz_render::skin::ResultPanelDefault::Graph => 2,
                    // A ranking task may only be created on the first Result frame.
                    bmz_render::skin::ResultPanelDefault::Ranking => i32::from(ranking_available),
                })
                .or(document.result_panel_default)
        })
        .filter(|panel| (0..=2).contains(panel))
        .unwrap_or(0)
}

/// 結果に依存する、Result スキンの Lua 読み込み状態。
pub(crate) struct ResultLuaValues<'a> {
    /// 主ルールと、比較表示しているルール。
    pub rules: Option<(bmz_gameplay::rule::RuleMode, Option<bmz_gameplay::rule::RuleMode>)>,
    pub result_gauge: Option<i32>,
    pub freq_semitones: i8,
    /// コース曲間の実際のクリア種別（表示は NoPlay に丸めるため）。
    pub raw_clear_type: Option<ClearType>,
    pub skin_attempt: bmz_render::snapshot::SkinAttemptState,
    pub table_texts: (&'a str, &'a str, &'a str),
}

pub(crate) fn apply_result_lua_values(
    runtime_state: &mut bmz_skin::LuaLoadRuntimeState,
    summary: &ResultSummary,
    values: ResultLuaValues<'_>,
) {
    if let Some((primary, comparison)) = values.rules {
        apply_scoring_rule_lua_load_state(runtime_state, primary, comparison, values.result_gauge);
    }
    runtime_state.freq_semitones = values.freq_semitones;
    let failed = result_failed_for_skin_ops(summary.clear_type, values.raw_clear_type);
    runtime_state.option_values.extend([(90, !failed), (91, failed)]);
    apply_skin_attempt_lua_load_state(runtime_state, values.skin_attempt);
    let (primary, secondary, fallback) = values.table_texts;
    apply_result_summary_lua_load_state(runtime_state, summary, primary, secondary, fallback);
}

/// 本体の外（動画出力・スキンの見本）で、本体のリザルトと同じ Lua 読み込み状態を作るための値。
pub(crate) struct OfflineResultSkin<'a> {
    pub summary: &'a ResultSummary,
    pub profile: &'a crate::config::profile_config::ProfileConfig,
    pub table_texts: &'a (String, String, String),
    pub autoplay: bool,
    pub score_save_enabled: bool,
    pub lane_scores: [Option<bmz_render::scene::ResultLaneScore>; LANE_COUNT],
    pub rule_mode: bmz_gameplay::rule::RuleMode,
    pub freq_semitones: i8,
    /// コースリザルトなら、その結果。
    pub course: Option<&'a CourseResultSummary>,
}

pub(crate) fn offline_result_skin_load_state(
    values: OfflineResultSkin<'_>,
) -> bmz_skin::LuaLoadRuntimeState {
    let OfflineResultSkin { summary, profile, table_texts, .. } = values;
    let (primary, secondary, fallback) = table_texts;
    let mut runtime_state = lua_runtime_state_for_result(
        !primary.is_empty(),
        None,
        values.score_save_enabled,
        values.autoplay,
        summary.key_mode,
        result_lua_runtime_number_values_for_summary(summary),
        values.lane_scores,
        &profile.display_name,
    );
    apply_result_lua_values(
        &mut runtime_state,
        summary,
        ResultLuaValues {
            rules: Some((values.rule_mode, None)),
            // 本体と同じく、コースリザルトはルール表示にゲージ名を付けない。
            result_gauge: values.course.is_none().then_some(summary.gauge_type as i32),
            freq_semitones: values.freq_semitones,
            raw_clear_type: None,
            skin_attempt: summary.skin_attempt,
            table_texts: (primary, secondary, fallback),
        },
    );
    if let Some(course) = values.course {
        apply_course_mode_lua_options(&mut runtime_state, None);
        apply_course_result_lua_load_state(&mut runtime_state, course);
    }
    apply_result_ir_lua_load_numbers(&mut runtime_state, Default::default());
    runtime_state.option_values.entry(2340).or_insert(false);
    apply_skin_offsets_to_lua_runtime_state(&mut runtime_state, &profile.skin.result_offsets);
    runtime_state
}
