//! リザルト・コースリザルトの見本に使う、架空のプレイ。
//!
//! ここで書く架空の譜面に決まった順で判定を付け、本体と同じ集計・ゲージ・グラフ・
//! リザルト要約・コース集計へ通す。判定数・EX score・ゲージの推移・グラフはこうして
//! 揃うため、値どうしが食い違わない。自己ベストとの比較だけは固定の差を付ける。
//! プロフィール・曲 DB・スコア DB・IR・ライバルは読まない。

use std::collections::HashMap;

use bmz_chart::model::{NoteKind, PlayableChart};
use bmz_core::course::{
    CourseConstraints, CourseDefinition, CourseEntry, CourseKind, CourseTrophy,
};
use bmz_core::judge::{Judge, TimingSide};
use bmz_core::key_mode::RuleKeyMode;
use bmz_gameplay::gauge::{GaugeProperty, GaugeState, gauge_total_for_key_mode};
use bmz_gameplay::hit_error::HitErrorRing;
use bmz_gameplay::judge::model::JudgementEvent;
use bmz_gameplay::result::PlayResult;
use bmz_gameplay::rule::RuleMode;
use bmz_gameplay::score::ScoreState;
use bmz_gameplay::session::{PlayState, ResultJudgementDetail, skin_judge_percent};
use bmz_render::scene::{ResultLaneScore, ResultSnapshot};

use super::*;
use crate::ln_policy::LnScorePolicy;
use crate::screens::course_session::{ActiveCourseSession, CourseEntryResult};
use crate::screens::play_finish::FinishedPlaySession;
use crate::screens::result_model::{ResultGraphCollector, ResultLaneDetails};
use crate::select_options::{ResolvedTarget, TargetOption};
use crate::storage::course_score_db::CourseBestScore;
use crate::storage::play_result::StoredPlayResult;

/// 見本のプレイの記録日時 (2026-01-01 12:00:00 UTC)。
const SAMPLE_PLAYED_AT: i64 = 1_767_268_800;
const SAMPLE_RULE: RuleMode = RuleMode::Beatoraja;
const SAMPLE_LN_POLICY: LnScorePolicy = LnScorePolicy::AutoLn;
const SAMPLE_MEASURES: u32 = 32;
const SAMPLE_STAGES: [(&str, &str, &str, u8); 4] = [
    ("SAMPLE SONG", "ANOTHER", "12", 4),
    ("SAMPLE SONG 2", "HYPER", "10", 3),
    ("SAMPLE SONG 3", "ANOTHER", "11", 4),
    ("SAMPLE SONG 4", "INSANE", "12", 5),
];

pub(super) struct ResultSample {
    pub(super) summary: ResultSummary,
    pub(super) course: Option<CourseResultSummary>,
    lane_scores: [Option<ResultLaneScore>; LANE_COUNT],
}

/// 見本のリザルトで使う、利用者のものではないプロフィール。位置調整だけを受け取る。
pub(super) fn sample_profile(skin: &SkinConfig, course: bool) -> ProfileConfig {
    let mut profile = ProfileConfig::new_default("preview", PREVIEW_PLAYER_NAME, 0);
    profile.skin.result_offsets =
        if course { skin.course_result_offsets.clone() } else { skin.result_offsets.clone() };
    let slot = if course { SkinSlot::CourseResult } else { SkinSlot::Result };
    profile.skin.set_numeric(SkinSlot::Result, skin.numeric(slot).clone());
    profile
}

/// 架空の譜面の `step` 番目（16分）に、そのレーン（0〜6 は鍵盤、7 は皿）のノーツがあるか。
fn sample_note(lane: usize, step: usize) -> bool {
    if lane == 7 {
        step.is_multiple_of(8)
    } else {
        lane == step * 3 % 7 || (step.is_multiple_of(3) && lane == (step * 3 + 4) % 7)
    }
}

/// 見本の架空の譜面（7K）。
fn sample_chart(stage: usize) -> PlayableChart {
    let (title, difficulty_name, level, difficulty) = SAMPLE_STAGES[stage];
    let mut bms = format!(
        "#PLAYER 1\n#TITLE {title} [{difficulty_name}]\n#SUBTITLE [PREVIEW]\n\
         #ARTIST SAMPLE ARTIST\n#GENRE SAMPLE GENRE\n#PLAYLEVEL {level}\n\
         #DIFFICULTY {difficulty}\n#RANK 2\n#TOTAL 400\n#BPM 150\n#STOP01 48\n"
    );
    // 中盤だけ速くし、戻る前に一度止める（BPM グラフが平らにならないように）。
    bms.push_str("#01303:B4\n#02103:96\n#02009:00000001\n");
    const KEYS: [&str; 7] = ["11", "12", "13", "14", "15", "18", "19"];
    for measure in 0..SAMPLE_MEASURES {
        for lane in 0..8 {
            let channel = KEYS.get(lane).copied().unwrap_or("16");
            let data: String = (0..16)
                .map(|slot| {
                    let step = measure as usize * 16 + slot + stage * 3;
                    if sample_note(lane, step) { "01" } else { "00" }
                })
                .collect();
            bms.push_str(&format!("#{:03}{channel}:{data}\n", measure + 1));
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

/// `index` 番目のノーツの判定と、ずれ（ms、正が遅い）。曲の中盤はミスを増やし、
/// ゲージの推移に谷を作る。
fn sample_judge(index: usize, stage: usize, hard: bool) -> (Judge, i64) {
    let mut hash = (index as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (stage as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    hash ^= hash >> 29;
    let roll = hash % 1000;
    let spread = i64::try_from((hash >> 16) % 1000).unwrap_or(0);
    let limits = if hard { [560, 830, 920, 960] } else { [780, 955, 988, 994] };
    let (judge, from, to) = match limits.iter().position(|limit| roll < *limit) {
        Some(0) => (Judge::PGreat, 0, 16),
        Some(1) => (Judge::Great, 21, 55),
        Some(2) => (Judge::Good, 61, 110),
        Some(3) => (Judge::Bad, 130, 190),
        _ => (Judge::Poor, 210, 240),
    };
    let magnitude = from + spread % (to - from);
    // 遅い方へ少し偏らせる。
    let slow = judge == Judge::Poor || (hash >> 40) % 5 < 3;
    (judge, if slow { magnitude } else { -magnitude })
}

struct SampleStage {
    finished: FinishedPlaySession,
    lane_scores: [Option<ResultLaneScore>; LANE_COUNT],
}

/// 架空の1曲を遊んだことにする。`course_score` は曲をまたぐコンボを数える。
fn sample_stage(
    stage: usize,
    gauge_type: GaugeType,
    carry: &[bmz_gameplay::gauge::GaugeCarryValue],
    course_score: &mut ScoreState,
) -> SampleStage {
    let chart = sample_chart(stage);
    let key_modes = chart.metadata.key_modes;
    let rule_key_mode = key_modes.rule();
    let total_notes = bmz_gameplay::score::scored_note_count(&chart);
    let mut notes: Vec<_> =
        chart.lane_notes.iter().flatten().filter(|note| note.kind == NoteKind::Tap).collect();
    notes.sort_by_key(|note| (note.time.0, note.lane.index()));

    let mut gauge = GaugeState::new_with_property(
        gauge_type,
        gauge_total_for_key_mode(rule_key_mode, chart.metadata.total, total_notes),
        total_notes,
        GaugeProperty::from_keymode(rule_key_mode),
    );
    gauge.set_initial_values(carry);
    let mut score = ScoreState::for_rule_mode(rule_key_mode, SAMPLE_RULE);
    let mut collector = ResultGraphCollector::for_runtime(&chart);
    let mut ring = HitErrorRing::default();
    let mut judgements = HashMap::new();

    for (index, note) in notes.iter().enumerate() {
        let hard = (notes.len() * 9 / 20..notes.len() * 3 / 5).contains(&index);
        let (judge, delta_ms) = sample_judge(index, stage, hard);
        let delta = TimeUs(delta_ms * 1_000);
        let time = TimeUs(note.time.0 + delta.0);
        let side = if delta.0 > 0 { TimingSide::Slow } else { TimingSide::Fast };
        let mut events =
            vec![JudgementEvent::new(Some(note.id), note.lane, judge, side, delta, time)];
        if index % 97 == 50 {
            events.push(
                JudgementEvent::new(
                    None,
                    note.lane,
                    Judge::EmptyPoor,
                    TimingSide::Fast,
                    delta,
                    time,
                )
                .advancing(false),
            );
        }
        collector
            .record_gauge_state(&gauge, i32::try_from(time.0.max(0) / 1_000).unwrap_or(i32::MAX));
        for event in events {
            score.apply(&event);
            course_score.apply(&event);
            gauge.apply_judge(event.judge, 1.0);
            ring.push_at(event.judge, event.delta.0, event.time.0);
        }
        judgements.insert(note.id, ResultJudgementDetail { judge, side, delta, time });
    }

    collector.record_hit_error_ring(&ring);
    collector.record_terminal_gauges(&gauge, chart.end_time);
    let graph = collector.snapshot_for_result_parts(&chart, &judgements, None);
    let result = PlayResult::from_states_with_total_notes(
        &chart,
        &score,
        &gauge,
        total_notes,
        PlayState::Finished,
        false,
        SAMPLE_RULE,
    );
    let stored = StoredPlayResult {
        score_history_id: 0,
        played_at: SAMPLE_PLAYED_AT,
        replay_path: String::new(),
        replay_sha256: None,
        replay_sizes: Default::default(),
        replay_save_failed: false,
        pending_replay: None,
        slot_paths: [None, None, None, None],
        device_type: bmz_core::input::InputDeviceKind::Keyboard,
    };
    let applied_arrange = crate::screens::play_session::AppliedArrange {
        arrange: crate::select_options::ArrangeOption::Random,
        ..Default::default()
    };
    let auto_scratch = [false; LANE_COUNT];
    let lane_scores =
        ResultLaneDetails::new(&chart, &result, &applied_arrange, &auto_scratch).skin_scores();
    let mut summary = ResultSummary::from_play_result(
        &result,
        &stored,
        &chart,
        skin_judge_percent(&chart, None, SAMPLE_RULE),
    );
    summary.graph = Arc::new(graph);
    // 実在しない譜面なので、難易度表などを引く手がかりは残さない。
    summary.chart_md5 = None;
    summary.chart_sha256 = None;
    summary.last_played_at = Some(SAMPLE_PLAYED_AT);
    summary.skin_attempt.keys = bmz_render::snapshot::SkinAttemptState::resolved(key_modes).keys;
    summary.skin_attempt.session_mode_index = Some(0);
    summary.arrange = applied_arrange.arrange.as_str().to_string();
    summary.lane_shuffle_pattern = vec![3, 1, 4, 2, 7, 5, 6];
    let finished = FinishedPlaySession {
        gauge_carry: gauge.carry_values(),
        course_combo: course_score.combo,
        course_max_combo: course_score.max_combo,
        arrange: applied_arrange.arrange,
        applied_arrange,
        rule_mode: SAMPLE_RULE,
        ln_policy: SAMPLE_LN_POLICY,
        summary,
        result,
        stored,
        ..debug_boot_finished_play_session()
    };
    SampleStage { finished, lane_scores }
}

/// 今回より少し低い自己ベストと、RANK AAA の目標を付ける。
fn apply_sample_comparison(summary: &mut ResultSummary) {
    let previous_ex = summary.ex_score.saturating_sub(45);
    let previous_combo = summary.max_combo * 3 / 4;
    let previous_bp = summary.bp + 12;
    summary.previous_best_ex_score = Some(previous_ex);
    summary.previous_best_clear_type = Some(ClearType::Easy);
    summary.previous_best_max_combo = Some(previous_combo);
    summary.previous_best_bp = Some(previous_bp);
    summary.best_ex_score = Some(summary.ex_score);
    summary.best_clear_type = Some(summary.clear_type);
    summary.best_max_combo = Some(summary.max_combo);
    summary.best_bp = Some(summary.bp);
    let target =
        ResolvedTarget::for_prepared_chart(None, TargetOption::RankAaa, summary.total_notes);
    summary.target = TargetOption::RankAaa;
    summary.apply_effective_target(target.as_ref());
    summary.replay_slots = [true, false, true, false];
    summary.saved_replay_slots = [true, false, false, false];
}

/// 1曲のリザルトの見本。
pub(super) fn sample_result() -> ResultSample {
    let mut combo = ScoreState::for_rule_mode(RuleKeyMode::K7, SAMPLE_RULE);
    let stage = sample_stage(0, GaugeType::Normal, &[], &mut combo);
    let mut summary = stage.finished.summary;
    apply_sample_comparison(&mut summary);
    ResultSample { summary, course: None, lane_scores: stage.lane_scores }
}

/// 4曲の段位コースのリザルトの見本。
pub(super) fn sample_course_result() -> ResultSample {
    let mut combo = ScoreState::for_rule_mode(RuleKeyMode::K7, SAMPLE_RULE);
    let mut carry = Vec::new();
    let mut entry_results = Vec::new();
    for stage in 0..SAMPLE_STAGES.len() {
        let mut played = sample_stage(stage, GaugeType::Class, &carry, &mut combo).finished;
        carry.clone_from(&played.gauge_carry);
        apply_sample_comparison(&mut played.summary);
        entry_results.push(CourseEntryResult { chart_id: stage as i64 + 1, finished: played });
    }
    let total_notes = entry_results.iter().map(|entry| entry.finished.result.total_notes).sum();
    let definition = CourseDefinition {
        key: "preview".to_string(),
        title: "SAMPLE COURSE".to_string(),
        kind: CourseKind::Dan,
        entries: entry_results
            .iter()
            .map(|entry| CourseEntry {
                title_hint: entry.finished.summary.title.clone(),
                md5: None,
                sha256: None,
                chart_id: Some(entry.chart_id),
            })
            .collect(),
        constraints: CourseConstraints::default(),
        trophies: vec![CourseTrophy {
            name: "silvermedal".to_string(),
            max_miss_rate: 5.0,
            min_score_rate: 70.0,
        }],
        release: false,
    };
    let mut course = ActiveCourseSession {
        ir_charts: Vec::new(),
        folder_ir_disabled: false,
        course_id: 0,
        definition,
        ln_policy_setting: Default::default(),
        ln_policy: SAMPLE_LN_POLICY,
        rule_mode: SAMPLE_RULE,
        score_save_disabled: false,
        course_total_notes: total_notes,
        course_ln_mode: None,
        current_index: SAMPLE_STAGES.len() - 1,
        entry_results,
        entry_start_options: Vec::new(),
        stage_charts: Vec::new(),
        replay_stage_limit: None,
        auto_advance_intermediate_results: false,
    }
    .into_result();
    course.course_played_at = Some(SAMPLE_PLAYED_AT);
    course.replay_slots = [true, false, true, false];
    course.saved_replay_slots = [true, false, false, false];
    let previous = CourseBestScore {
        last_played_at: Some(SAMPLE_PLAYED_AT - 86_400),
        course_score_id: 0,
        course_hash: String::new(),
        ln_policy: SAMPLE_LN_POLICY,
        rule_mode: SAMPLE_RULE,
        ex_score: course.total_ex_score.saturating_sub(160),
        max_ex_score: course.max_ex_score,
        clear_type: ClearType::Failed.as_str().to_string(),
        gauge_type: course.final_gauge_type.as_str().to_string(),
        gauge_value: 0.0,
        max_combo: course.course_max_combo * 3 / 4,
        bp: course.bp + 40,
        cb: course.bp + 30,
        judge_counts: Default::default(),
        fast_slow_counts: Default::default(),
        course_failed: true,
        course_clear: false,
        play_count: 3,
        clear_count: 1,
        played_at: SAMPLE_PLAYED_AT - 86_400,
    };
    course.best_score = Some(CourseBestScore {
        last_played_at: Some(SAMPLE_PLAYED_AT),
        played_at: SAMPLE_PLAYED_AT,
        ex_score: course.total_ex_score,
        clear_type: course.final_clear_type.as_str().to_string(),
        gauge_value: course.final_gauge_value,
        max_combo: course.course_max_combo,
        bp: course.bp,
        cb: course.bp,
        course_failed: false,
        course_clear: true,
        ..previous.clone()
    });
    course.previous_best_score = Some(previous);
    let summary = course_result_summary_for_skin(&course);
    ResultSample { summary, course: Some(course), lane_scores: [None; LANE_COUNT] }
}

impl ResultSample {
    /// 見本の読み込み時に Lua へ渡す値。本体の外で描く動画出力と同じ関数で作る。
    pub(super) fn lua_load_state(&self, skin: &SkinConfig) -> bmz_skin::LuaLoadRuntimeState {
        let profile = sample_profile(skin, self.course.is_some());
        offline_result_skin_load_state(OfflineResultSkin {
            summary: &self.summary,
            profile: &profile,
            table_texts: &sample_table_texts(self.course.is_some()),
            autoplay: false,
            score_save_enabled: true,
            lane_scores: self.lane_scores,
            rule_mode: SAMPLE_RULE,
            freq_semitones: 0,
            course: self.course.as_ref(),
        })
    }

    /// `document` は見本に入っているスキン（展開パネルの初期値を決める）。
    pub(super) fn snapshot(
        &self,
        profile: &ProfileConfig,
        document: Option<&bmz_render::skin::SkinDocument>,
        elapsed: Duration,
    ) -> ResultSnapshot {
        let elapsed_us = i64::try_from(elapsed.as_micros()).unwrap_or(i64::MAX);
        let summary = &self.summary;
        let (primary, secondary, fallback) = sample_table_texts(self.course.is_some());
        let course = self.course.as_ref();
        let mut snapshot = result_snapshot(
            summary,
            profile,
            ResultSceneState {
                difficulty_tables: Default::default(),
                lr2_progress: Default::default(),
                skin_attempt: summary.skin_attempt,
                skin_offsets: skin_offset_values_from_config(&profile.skin.result_offsets),
                skin_cursor_hidden: true,
                mouse_position: None,
                result_failed: result_failed_for_skin_ops(summary.clear_type, None),
                autoplay: false,
                double_option: DoubleOption::Off,
                lane_scores: self.lane_scores,
                rule_mode: SAMPLE_RULE,
                ln_score_policy_index: Some(crate::skin_extension::ln_score_policy_index(
                    SAMPLE_LN_POLICY,
                )),
                result_gauge_graph_type: summary.gauge_type as i32,
                result_panel: initial_result_panel(document, false),
                result_panel_changed_at_ms: None,
                favorite_chart: false,
                favorite_song: false,
                score_save_enabled: true,
                elapsed_time: TimeUs(elapsed_us),
                fadeout_elapsed: None,
                table_text_primary: primary,
                table_text_secondary: secondary,
                table_text_fallback: fallback,
                stagefile_background: false,
                stagefile_image_size: None,
                course_stage: None,
                course_titles: course
                    .map(|course| course.course_titles.clone())
                    .unwrap_or_default(),
                course_levels: course.map_or([None; 10], course_stage_levels),
                course_result: course.map(course_result_skin_snapshot).unwrap_or_default(),
                ir: Default::default(),
                play_ir: None,
                player_stats: Default::default(),
            },
        );
        snapshot.operating_time_ms = i32::try_from(elapsed.as_millis()).unwrap_or(i32::MAX);
        snapshot.player_name = PREVIEW_PLAYER_NAME.to_string();
        snapshot.current_fps = 60;
        snapshot
    }
}

/// 難易度表の表記。コースには付けない。
fn sample_table_texts(course: bool) -> (String, String, String) {
    if course {
        Default::default()
    } else {
        ("SAMPLE TABLE".to_string(), "★12".to_string(), "★12".to_string())
    }
}

#[cfg(test)]
mod tests;
