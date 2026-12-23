use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use bmz_chart::model::PlayableChart;
use bmz_core::clear::ClearType;
use bmz_core::ids::NoteId;
use bmz_core::input::InputDeviceKind;
use bmz_core::lane::{KeyMode, LANE_COUNT};
use bmz_core::replay::ReplayEvent;
use bmz_core::time::TimeUs;
use bmz_gameplay::gauge::{GaugeCarryValue, GaugeState};
use bmz_gameplay::judge::model::JudgeAlgorithm;
#[cfg(test)]
use bmz_gameplay::judge::model::JudgeWindows;
use bmz_gameplay::result::PlayResult;
use bmz_gameplay::session::{
    AssistLevel, AssistRuntime, GameSession, PlayState, ResultJudgementDetail,
};

use crate::config::profile_config::{IrConfig, KeyModeConversionConfig, ReplayConfig};
use crate::ir::payload::{IrSubmissionContext, build_score_submission};
use crate::ln_policy::ChartLnProfile;
use crate::paths::ProfilePaths;
use crate::screens::play_session::AppliedArrange;
use crate::screens::result_model::{ResultGraphCollector, ResultLaneDetails, ResultSummary};
use crate::storage::network_db::{IrJobKind, NetworkDatabase, NewIrScoreJob};
use crate::storage::play_result::{
    StorePlayResultMode, StorePlayResultRequest, StoredPlayResult, course_stage_clear_type,
};
use crate::storage::score_db::{ScoreDatabase, ScoreKey};

#[derive(Debug, Clone)]
pub struct ComparisonResult {
    pub rule: bmz_gameplay::rule::RuleMode,
    /// 判定プラグインの追加ルールのとき、そのプラグイン。`rule` は主ルール（表示の区分に使うだけ）。
    pub plugin: Option<ComparisonPlugin>,
    /// 記録用の結果（判定プラグインの追加ルールを `judges/<id>/` に保存するのに使う）。
    pub result: PlayResult,
    pub summary: ResultSummary,
    pub lanes: ResultLaneDetails,
    pub interrupted: bool,
}

/// 追加ルールの判定プラグイン。
#[derive(Debug, Clone)]
pub struct ComparisonPlugin {
    pub id: String,
    /// 選んだゲージの種類の名前（プラグインが種類を宣言しているときだけ）。
    pub gauge_kind_name: Option<String>,
    /// 記録の印。プラグインを読み込めなかったときは無い。
    pub meta: Option<crate::storage::judge_plugin_records::PluginRecordMeta>,
    /// 読み込み・実行に失敗した理由。あれば、成績は途中で固定されていて、記録に残さない。
    pub failure: Option<String>,
}

impl ComparisonResult {
    /// 画面に出すルール名（プラグインはその id と、ゲージの種類があればその名前）。
    pub fn display_label(&self) -> String {
        match &self.plugin {
            None => self.rule.display_name().to_owned(),
            Some(plugin) => match &plugin.gauge_kind_name {
                Some(kind) => format!("{} ({kind})", plugin.id),
                None => plugin.id.clone(),
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct FinishedPlaySession {
    pub comparisons: Vec<ComparisonResult>,
    pub display_index: usize,
    /// Initial DEFAULT count, for replacing this stage's course-wide estimate.
    pub conditional_reference_total: Option<u32>,
    pub bokutachi_dan_stage: Option<crate::ir::bokutachi::dan::StageEvidence>,
    pub kaleid: bmz_chart::kaleid::KaleidProvenance,
    pub result: PlayResult,
    pub stored: StoredPlayResult,
    pub summary: ResultSummary,
    pub lane_details: Option<Arc<ResultLaneDetails>>,
    pub gauge_carry: Vec<GaugeCarryValue>,
    pub course_combo: u32,
    pub course_max_combo: u32,
    pub replay_playback: bool,
    pub arrange: crate::select_options::ArrangeOption,
    pub applied_arrange: AppliedArrange,
    /// IR ランキング照会に使うスコア分離キー。
    pub ln_policy: crate::ln_policy::LnScorePolicy,
    pub double_option: crate::select_options::DoubleOptionScoreBucket,
    pub rule_mode: bmz_gameplay::rule::RuleMode,
    pub assist: AssistRuntime,
    /// このプレイで Floating HS を使った（IR の表示用の印。DB には保存しない）。
    pub floating_hispeed_used: bool,
    /// score_best、履歴、またはclear-only集計のいずれかを永続化した。
    pub score_data_changed: bool,
    /// ノンストップミックスのとき、セット全体の記録と曲ごとの内訳。通常のプレイでは `None`。
    pub nonstop: Option<Arc<NonstopFinished>>,
    pub(crate) saved_best_score: Option<Arc<crate::storage::score_db::BestScoreSummary>>,
    /// 主判定がプラグインで、IR に送る裏の判定を選んでいたときの、その採点と送信の結果（Issue #205）。
    pub ir_backing: Option<IrBackingResult>,
    /// 主判定が判定プラグインのプレイの、プラグインの記録先（`judges/<id>/`）への保存結果。
    /// `stored` は内蔵ルールの `score.db` 向けに空にするので、リザルトからのスロット保存・動画出力は
    /// こちらを使う。内蔵ルールのプレイでは `None`。
    pub plugin_record: Option<PluginPlayRecord>,
}

/// 判定プラグインのプレイを、プラグインの記録先に保存した結果。
/// `stored` のパスは、プラグインの記録先（`judges/<plugin_id>/`）が基準。
#[derive(Debug, Clone)]
pub struct PluginPlayRecord {
    pub meta: crate::storage::judge_plugin_records::PluginRecordMeta,
    pub stored: StoredPlayResult,
}

/// IR に送る裏の判定（内蔵ルール）の結果。主判定のプラグインの成績は IR に送らず、
/// こちらの成績を内蔵ルールの `score.db` に残して IR に送る。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrBackingResult {
    /// 送る裏の判定（beatoraja / LR2oraja）。
    pub rule: bmz_gameplay::rule::RuleMode,
    /// 曲の最後まで採点できた（主判定の落ち・手動中断・途中終了で打ち切られていない）。
    /// 偽のときは記録も IR 送信もしない。
    pub scored: bool,
    /// 作った IR ジョブの数。
    pub queued_jobs: u32,
    /// 送れなかった理由（IR ジョブの作成に失敗したときなど）。
    pub last_error: Option<String>,
}

/// ノンストップミックスの結果。専用の記録（`nonstopmix/records`）に保存した内容。
#[derive(Debug, Clone)]
pub struct NonstopFinished {
    pub record: bmz_nonstop::MixRecord,
    /// このプレイより前の自己ベスト（同じセット・同じ内容）。
    pub previous_best: Option<bmz_nonstop::MixRecord>,
    /// 曲の名前（セットの並び順）。
    pub track_titles: Vec<String>,
    /// 記録を保存できたか。オートの通し再生や保存の失敗では `false`。
    pub saved: bool,
    /// BMS-IR のセットを遊んだときの、スコア送信の状況。BMS-IR のセットでなければ `None`。
    pub ir: Option<Arc<crate::nonstop_ir::ScoreCell>>,
}

/// 記録を保存するか。オートの通し再生・リプレイ・編集画面の試聴・試奏（切り出したセット）は保存しない。
fn should_save_record(plan: &bmz_nonstop::MixPlan, autoplay: bool, replay: bool) -> bool {
    !autoplay && !replay && !bmz_nonstop::trial::is_trial(plan)
}

/// BMS-IR のセットの通しプレイなら、スコアを背景で送る。送らない条件のプレイは理由だけ残す。
/// 通信の失敗はローカルの記録に影響しない。BMS-IR のセットでなければ何もしない。
fn nonstop_ir_send(
    plan: &bmz_nonstop::MixPlan,
    record: &bmz_nonstop::MixRecord,
    facts: crate::nonstop_ir::PlayFacts,
    factory: crate::nonstop_ir::ClientFactory,
) -> Option<Arc<crate::nonstop_ir::ScoreCell>> {
    use crate::nonstop_ir::{NotSent, ScoreCell, ScoreSendStatus, score_submission};
    plan.ir.as_ref()?;
    Some(match score_submission(plan, record, facts) {
        Ok(submission) => crate::nonstop_ir::spawn_score_submit(factory, submission, || {}),
        Err(NotSent::NotLinked) => return None,
        Err(reason) => ScoreCell::new(ScoreSendStatus::NotSent(reason)),
    })
}

/// 遊んだのがノンストップミックスなら、専用の記録を作って保存する。
/// 通常の `score.db`・IR には何も書かない。オートの通し再生は保存しない。
fn nonstop_finish(
    snapshot: &FinishSessionSnapshot,
    profile_paths: &ProfilePaths,
    played_at: i64,
    arrange: &str,
) -> Option<Arc<NonstopFinished>> {
    let play = crate::screens::play_session::nonstop_play_for_chart(&snapshot.chart.identity)?;
    let record = crate::screens::play_session::nonstop_record(
        &play.plan,
        &play.compiled,
        &snapshot.result,
        &snapshot.chart,
        &snapshot.result_judgements,
        played_at,
        arrange,
    );
    let dir = profile_paths.nonstop_mix_records_dir();
    let previous_best = bmz_nonstop::record::read_records(&dir, &record.identity)
        .map_err(|error| tracing::warn!(%error, "failed to read nonstop mix records"))
        .ok()
        .and_then(|loaded| bmz_nonstop::record::best(&loaded.records).cloned());
    let saved = should_save_record(&play.plan, snapshot.result.autoplay, snapshot.replay_playback)
        && match bmz_nonstop::record::append_record(&dir, &record) {
            Ok(_) => true,
            Err(error) => {
                tracing::error!(%error, "failed to save the nonstop mix record");
                false
            }
        };
    let track_titles = play.plan.tracks.iter().map(bmz_nonstop::MixTrack::display_title).collect();
    let ir = nonstop_ir_send(
        &play.plan,
        &record,
        crate::nonstop_ir::PlayFacts {
            completed: snapshot.completed,
            autoplay: snapshot.result.autoplay,
            replay: snapshot.replay_playback,
            // 通常の IR 送信と同じ基準（アシスト・IR に送れない判定）
            assist_allows_score: snapshot.assist.score_update_enabled(),
            judge_ir_eligible: snapshot.judge_id.ir_eligible(),
        },
        crate::nonstop_ir::production_factory(profile_paths.root_dir.clone()),
    );
    Some(Arc::new(NonstopFinished { record, previous_best, track_titles, saved, ir }))
}

impl FinishedPlaySession {
    /// このプレイのリプレイをスロットへ保存する（リザルトの手動保存・動画出力）。判定プラグインのプレイは、
    /// 内蔵ルールの `score.db` ではなく、プラグインの記録先（`judges/<id>/`）のスロットへ保存する。
    /// 保存できなかった（リプレイが無い・オート）ときは `Ok(None)`。
    pub(crate) fn save_replay_slot(
        &mut self,
        score_db: &mut ScoreDatabase,
        profile_paths: &ProfilePaths,
        slot: u8,
    ) -> Result<Option<String>> {
        let (ln_policy, double_option) = (self.ln_policy, self.double_option);
        if let Some(record) = self.plugin_record.as_mut() {
            let mut store = crate::storage::judge_plugin_records::open_plugin_record_store(
                profile_paths,
                &record.meta,
                record.stored.played_at,
            )?;
            return crate::storage::play_result::save_replay_to_slot(
                &mut store.db,
                &store.paths,
                &self.result,
                &mut record.stored,
                ln_policy,
                double_option,
                // プラグインの記録先の区分は一定（保存時と同じ）。
                bmz_gameplay::rule::RuleMode::Beatoraja,
                slot,
            );
        }
        crate::storage::play_result::save_replay_to_slot(
            score_db,
            profile_paths,
            &self.result,
            &mut self.stored,
            ln_policy,
            double_option,
            self.rule_mode,
            slot,
        )
    }

    pub(crate) fn summaries_mut(&mut self) -> impl Iterator<Item = &mut ResultSummary> {
        std::iter::once(&mut self.summary)
            .chain(self.comparisons.iter_mut().map(|c| &mut c.summary))
    }

    fn set_result_target(
        &mut self,
        target: crate::select_options::TargetOption,
        effective: Option<&crate::select_options::ResolvedTarget>,
    ) {
        for summary in self.summaries_mut() {
            summary.target = target;
            summary.apply_effective_target(effective);
        }
    }

    pub fn comparison(&self) -> Option<&ComparisonResult> {
        self.display_index.checked_sub(1).and_then(|i| self.comparisons.get(i))
    }
    pub fn displayed_summary(&self) -> &ResultSummary {
        self.comparison().map_or(&self.summary, |c| &c.summary)
    }
    pub fn displayed_skin_attempt(&self) -> bmz_render::snapshot::SkinAttemptState {
        let mut attempt = self.summary.skin_attempt;
        if let Some(comparison) = self.comparison() {
            attempt.best_score_options = comparison.summary.skin_attempt.best_score_options;
            attempt.display_rule_index =
                Some(crate::skin_extension::rule_mode_index(comparison.rule));
        }
        attempt
    }
    pub fn displayed_lanes(&self) -> Option<&ResultLaneDetails> {
        self.comparison().map(|c| &c.lanes).or(self.lane_details.as_deref())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishResultMode {
    Normal,
    CourseStage,
}

/// Result persistence accepts either a local test/prepared session or the
/// immutable result captured by the dedicated gameplay owner.
pub trait FinishSessionSource {
    fn capture_graph(&self, collector: &ResultGraphCollector) -> ResultGraphCollector {
        collector.clone()
    }
    fn capture_result(
        &self,
        profile: ChartLnProfile,
        arrange: &AppliedArrange,
        settled_at: Option<TimeUs>,
    ) -> Result<FinishSessionSnapshot>;
    fn ensure_result_ready(&self, settled_at: Option<TimeUs>) -> Result<()>;
    fn result_graph(
        &self,
        collector: &ResultGraphCollector,
    ) -> bmz_render::snapshot::ResultGraphSnapshot;
}

impl FinishSessionSource for GameSession {
    /// The worker path records the end point in the gameplay owner. A directly
    /// owned session records the same end point from the state it captures.
    fn capture_graph(&self, collector: &ResultGraphCollector) -> ResultGraphCollector {
        collector.captured_for_session(self)
    }
    fn capture_result(
        &self,
        profile: ChartLnProfile,
        arrange: &AppliedArrange,
        settled_at: Option<TimeUs>,
    ) -> Result<FinishSessionSnapshot> {
        Ok(FinishSessionSnapshot::from_session(self, profile, arrange, settled_at))
    }
    fn ensure_result_ready(&self, settled_at: Option<TimeUs>) -> Result<()> {
        ensure_storable_session(
            self,
            settled_at.map_or(FinishSessionReadiness::Terminal, FinishSessionReadiness::SettledAt),
        )
    }
    fn result_graph(
        &self,
        collector: &ResultGraphCollector,
    ) -> bmz_render::snapshot::ResultGraphSnapshot {
        collector.snapshot_for_session(self)
    }
}

impl FinishSessionSource for crate::gameplay_runtime::GameplayClient {
    fn capture_graph(&self, collector: &ResultGraphCollector) -> ResultGraphCollector {
        if let Some(result) = &self.result {
            return result.graph.clone();
        }
        self.prepared_session()
            .map_or_else(|| collector.clone(), |session| collector.captured_for_session(session))
    }
    fn capture_result(
        &self,
        profile: ChartLnProfile,
        arrange: &AppliedArrange,
        settled_at: Option<TimeUs>,
    ) -> Result<FinishSessionSnapshot> {
        if let Some(result) = &self.result {
            return Ok(result.snapshot.clone());
        }
        self.prepared_session()
            .ok_or_else(|| anyhow::anyhow!("gameplay result is pending"))?
            .capture_result(profile, arrange, settled_at)
    }
    fn ensure_result_ready(&self, settled_at: Option<TimeUs>) -> Result<()> {
        if self.result.is_some() {
            return Ok(());
        }
        self.prepared_session()
            .ok_or_else(|| anyhow::anyhow!("gameplay result is pending"))?
            .ensure_result_ready(settled_at)
    }
    fn result_graph(
        &self,
        collector: &ResultGraphCollector,
    ) -> bmz_render::snapshot::ResultGraphSnapshot {
        if let Some(result) = &self.result {
            return result.graph.snapshot_for_result_parts(
                &result.snapshot.chart,
                &result.snapshot.result_judgements,
                result.snapshot.failed_gauge.as_ref(),
            );
        }
        self.prepared_session()
            .map_or_else(|| collector.snapshot(), |session| collector.snapshot_for_session(session))
    }
}

impl FinishResultMode {
    fn store_mode(self) -> StorePlayResultMode {
        match self {
            Self::Normal => StorePlayResultMode::Normal,
            Self::CourseStage => StorePlayResultMode::CourseStage,
        }
    }

    fn summary_clear_type(self, clear_type: ClearType) -> ClearType {
        match self {
            Self::Normal => clear_type,
            Self::CourseStage => course_stage_clear_type(clear_type),
        }
    }

    fn enqueue_score_ir(self) -> bool {
        match self {
            Self::Normal | Self::CourseStage => true,
        }
    }
}

pub fn play_result_from_session(session: &GameSession) -> PlayResult {
    let mut result = PlayResult::from_states_with_total_notes(
        &session.chart,
        &session.score,
        &session.gauge,
        session.scored_total_notes,
        session.state,
        session.autoplay.as_ref().is_some_and(|autoplay| autoplay.is_full()),
    );
    if !matches!(result.clear_type, ClearType::NoPlay | ClearType::Failed) {
        result.clear_type = match session.assist.level {
            AssistLevel::None => result.clear_type,
            AssistLevel::LightAssist => ClearType::LightAssistEasy,
            AssistLevel::Assist => ClearType::AssistEasy,
        };
    }
    result
}

pub fn store_session_result(
    score_db: &mut ScoreDatabase,
    network_db: &mut NetworkDatabase,
    profile_paths: &ProfilePaths,
    replay_config: &ReplayConfig,
    ir_config: &IrConfig,
    session: &GameSession,
    played_at: i64,
    applied_arrange: &AppliedArrange,
    score_key: ScoreKey,
    practice_mode: bool,
) -> Result<StoredPlayResult> {
    Ok(finish_session_result(
        score_db,
        network_db,
        FinishSessionResultRequest {
            ir_privacy: None,
            profile_paths,
            replay_config,
            ir_config,
            session,
            played_at,
            applied_arrange,
            source_ln_profile: ChartLnProfile::from_chart(&session.chart),
            chart_length_ms: None,
            play_duration_ms: None,
            target_ex_score: None,
            score_key,
            practice_mode,
            finish_mode: FinishResultMode::Normal,
        },
    )?
    .stored)
}

pub struct FinishSessionResultRequest<'a> {
    pub(crate) ir_privacy: Option<&'a crate::ir::folder_privacy::PlayIrPrivacy>,
    pub profile_paths: &'a ProfilePaths,
    pub replay_config: &'a ReplayConfig,
    pub ir_config: &'a IrConfig,
    pub session: &'a dyn FinishSessionSource,
    pub played_at: i64,
    pub applied_arrange: &'a AppliedArrange,
    pub source_ln_profile: ChartLnProfile,
    pub chart_length_ms: Option<u64>,
    pub play_duration_ms: Option<u64>,
    pub target_ex_score: Option<u32>,
    pub score_key: ScoreKey,
    pub practice_mode: bool,
    pub finish_mode: FinishResultMode,
}

#[derive(Debug, Clone)]
pub struct FinishSessionSnapshot {
    comparisons: Vec<ComparisonResult>,
    completed: bool,
    chart: Arc<PlayableChart>,
    playtime_seconds: u32,
    skin_attempt: bmz_render::snapshot::SkinAttemptState,
    result: PlayResult,
    result_lane_key_mode: KeyMode,
    auto_scratch_lanes: [bool; LANE_COUNT],
    primary_key_mode: KeyMode,
    replay_events: Vec<ReplayEvent>,
    judge_algorithm: JudgeAlgorithm,
    judge_window_rates: Option<bmz_gameplay::judge::window::JudgeWindowRates>,
    branch_decisions: Option<Vec<bmz_core::replay::BranchDecision>>,
    reference_total: Option<u32>,
    kaleid: bmz_chart::kaleid::KaleidPlayEvidence,
    replay_playback: bool,
    replay_lane_mask: bool,
    bokutachi_scoring_scope: Option<crate::ir::bokutachi::ScoringScope>,
    rule_mode: bmz_gameplay::rule::RuleMode,
    /// どの判定で遊んだか。判定プラグインのプレイは `score.db` にも IR にも入れない。
    judge_id: bmz_gameplay::judge_id::JudgeId,
    /// 判定プラグインのプレイの印（記録先の `meta` とリプレイに残す）。内蔵ルールでは `None`。
    judge_plugin: Option<crate::storage::judge_plugin_records::PluginRecordMeta>,
    note_judge_window: bmz_gameplay::judge::model::JudgeWindow,
    gauge_carry: Vec<GaugeCarryValue>,
    course_combo: u32,
    course_max_combo: u32,
    result_judgements: HashMap<NoteId, ResultJudgementDetail>,
    failed_gauge: Option<GaugeState>,
    /// プレイヤーの操作で曲の途中に止めたか。IR の `complete_song` 判定に使う。
    manually_stopped: bool,
    /// The session was Playing with Floating HS at least once (IR display mark).
    floating_hispeed_used: bool,
    assist: AssistRuntime,
    battle_opponent: Option<bmz_render::snapshot::OpponentRenderSnapshot>,
    /// ゲージが 0 になった時点の小節位置（skin number 379）。
    fail_measure: Option<u32>,
    /// 主判定がプラグインのとき、IR に送る裏の判定（Issue #205）。
    ir_backing: Option<IrBackingSnapshot>,
}

/// IR に送る裏の判定の採点結果。`snapshot` は、最後まで採点できたときだけある。
#[derive(Debug, Clone)]
struct IrBackingSnapshot {
    rule: bmz_gameplay::rule::RuleMode,
    snapshot: Option<Box<FinishSessionSnapshot>>,
}

impl FinishSessionSnapshot {
    pub(crate) fn helper_result(&self) -> &PlayResult {
        &self.result
    }

    pub(crate) fn from_session(
        session: &GameSession,
        source_ln_profile: ChartLnProfile,
        applied_arrange: &AppliedArrange,
        settled_at: Option<TimeUs>,
    ) -> Self {
        Self::from_session_with_graphs(session, source_ln_profile, applied_arrange, settled_at, &[])
    }

    pub(crate) fn from_session_with_graphs(
        session: &GameSession,
        source_ln_profile: ChartLnProfile,
        applied_arrange: &AppliedArrange,
        settled_at: Option<TimeUs>,
        graphs: &[ResultGraphCollector],
    ) -> Self {
        let source_key_mode = match applied_arrange.key_mode_conversion {
            KeyModeConversionConfig::SpToDp => session
                .chart
                .metadata
                .key_mode
                .battle_source()
                .unwrap_or(session.chart.metadata.key_mode),
            KeyModeConversionConfig::SevenToNine
            | KeyModeConversionConfig::SevenToSix
            | KeyModeConversionConfig::SevenToEight => KeyMode::K7,
            KeyModeConversionConfig::Off
                if matches!(
                    applied_arrange.double_option,
                    crate::select_options::DoubleOption::Battle
                        | crate::select_options::DoubleOption::BattleAutoScratch
                ) =>
            {
                session
                    .chart
                    .metadata
                    .key_mode
                    .battle_source()
                    .unwrap_or(session.chart.metadata.key_mode)
            }
            KeyModeConversionConfig::Off => session.primary_key_mode,
        };
        let session_mode_index = usize::from(session.session_mode_index);
        let chart = if applied_arrange.key_mode_conversion == KeyModeConversionConfig::SevenToNine
            && matches!(
                applied_arrange.seven_to_nine_rule_mode,
                crate::config::profile_config::SevenToNineRuleMode::Keys7
            ) {
            let mut source_rule_chart = (*session.chart).clone();
            source_rule_chart.metadata.key_mode = KeyMode::K7;
            Arc::new(source_rule_chart)
        } else {
            Arc::clone(&session.chart)
        };
        // End the presentation at the recorded audio time, even if scoring lagged behind it.
        let recorded_stop = session.finished_early || session.manually_stopped;
        let settled_time = session.result_settled_at();
        let ended_at = settled_time
            .filter(|_| recorded_stop)
            .unwrap_or_else(|| session.audio_clock.now().max(TimeUs(0)));
        let playtime_end = if recorded_stop || session.state == PlayState::Failed {
            settled_time.unwrap_or(ended_at).min(chart.end_time)
        } else {
            chart.end_time
        };
        let chart_us_per_second =
            1_000_000 * i64::from(session.audio_clock.playback_rate_percent()) / 100;
        let playtime_seconds = playtime_end.0.max(0) / chart_us_per_second;
        let ir_backing = session
            .judge
            .plugin()
            .and_then(|_| session.comparisons.iter().find(|comparison| comparison.ir_backing))
            .map(|comparison| IrBackingSnapshot {
                rule: comparison.session.rule_mode,
                snapshot: (!comparison.interrupted && comparison.plugin_failure.is_none()).then(
                    || {
                        let mut backing = Self::from_session_with_graphs(
                            &comparison.session,
                            source_ln_profile,
                            applied_arrange,
                            settled_at,
                            &[],
                        );
                        // 入力の記録は主判定のセッションだけが持つ。裏の判定も同じ入力で採点した。
                        backing.replay_events.clone_from(&session.replay_recorder.events);
                        backing.assist = session.assist;
                        Box::new(backing)
                    },
                ),
            });
        Self {
            ir_backing,
            completed: !session.manually_stopped
                && (session.state == PlayState::Finished
                    || (session.state == PlayState::Playing
                        && settled_at.is_some_and(|at| {
                            bmz_gameplay::session::result_is_settled(session, at)
                        }))),
            comparisons: session
                .comparisons
                .iter()
                .enumerate()
                .map(|(i, comparison)| {
                    let other = &comparison.session;
                    let result = play_result_from_session(other);
                    let mut summary = ResultSummary::from_play_result(
                        &result,
                        &StoredPlayResult::default(),
                        &other.chart,
                    );
                    summary.note_judge_window = Some(other.judge.window_set.note);
                    summary.key_mode = other.primary_key_mode;
                    summary.total_gauge = bmz_gameplay::gauge::gauge_total_for_play(
                        &other.chart.metadata,
                        session.conditional.reference_total.unwrap_or(result.total_notes),
                        other.rule_mode,
                    ) as f32;
                    summary.arrange = applied_arrange.arrange.as_str().to_owned();
                    summary.arrange_2p = applied_arrange.arrange_2p.as_str().to_owned();
                    summary.lane_shuffle_pattern =
                        applied_arrange.pattern.clone().unwrap_or_default();
                    let fallback;
                    let graph = if let Some(graph) = graphs.get(i) {
                        graph
                    } else {
                        fallback = ResultGraphCollector::for_runtime(&other.chart);
                        &fallback
                    };
                    summary.graph = Arc::new(graph.snapshot_for_session(other));
                    summary.judge_plugin = comparison.plugin_id.clone();
                    ComparisonResult {
                        rule: other.rule_mode,
                        result: result.clone(),
                        plugin: comparison.plugin_id.clone().map(|id| ComparisonPlugin {
                            id,
                            gauge_kind_name: other.judge.plugin().and_then(|rule| {
                                rule.selected_gauge_kind().map(|k| k.name.clone())
                            }),
                            meta: other.judge.plugin().map(|rule| {
                                crate::storage::judge_plugin_records::PluginRecordMeta::from_rule(
                                    rule.as_ref(),
                                )
                            }),
                            failure: comparison.plugin_failure.clone(),
                        }),
                        summary,
                        lanes: ResultLaneDetails::new(
                            &other.chart,
                            &result,
                            applied_arrange,
                            other.chart.metadata.key_mode,
                            &other.auto_scratch_lanes,
                        ),
                        interrupted: comparison.interrupted,
                    }
                })
                .collect(),
            chart,
            playtime_seconds: playtime_seconds.min(i64::from(u32::MAX)) as u32,
            skin_attempt: bmz_render::snapshot::SkinAttemptState {
                ghost_display: 0,
                display_rule_index: None,
                best_score_options: None,
                source_key_mode: Some(source_key_mode),
                effective_key_mode: Some(session.primary_key_mode),
                seven_to_six: applied_arrange.seven_to_six(),
                seven_to_eight: applied_arrange.seven_to_eight(),
                seven_to_nine_pattern: if applied_arrange.key_mode_conversion
                    == KeyModeConversionConfig::SevenToNine
                {
                    applied_arrange.seven_to_nine_pattern.value()
                } else {
                    0
                },
                seven_to_nine_type: applied_arrange.seven_to_nine_type.value(),
                source_ln_profile_bits: Some(crate::skin_extension::source_ln_profile_bits(
                    source_ln_profile,
                )),
                session_mode_index: Some(session_mode_index),
                double_option_index: Some(crate::skin_extension::double_option_index(
                    applied_arrange.double_option,
                )),
                hsfix_index: usize::try_from(session.hsfix_index).ok(),
                gauge_auto_shift_index: Some(crate::skin_extension::gauge_auto_shift_index(
                    session.gauge.auto_shift_mode,
                )),
                bottom_shiftable_gauge_index: Some(
                    crate::skin_extension::bottom_shiftable_gauge_index(
                        session.gauge.bottom_shiftable_gauge,
                    ),
                ),
                judge_algorithm_index: Some(crate::skin_extension::judge_algorithm_index(
                    session.judge.algorithm,
                )),
                ln_mode_index: Some(crate::skin_extension::long_note_mode_index(
                    session.chart.metadata.long_note_mode,
                )),
                has_bga: Some(session.chart.metadata.has_bga),
                has_random_sequence: Some(session.chart.metadata.has_bms_random),
            },
            bokutachi_scoring_scope: {
                use crate::ir::bokutachi::ScoringScope;
                let mask = session.display_only_lane_mask;
                let notes_match =
                    bmz_gameplay::score::scored_note_count_excluding_lanes(&session.chart, &mask)
                        == session.scored_total_notes;
                if !notes_match {
                    None
                } else if mask.iter().all(|v| !v)
                    && session.chart.metadata.key_mode == session.primary_key_mode
                {
                    Some(ScoringScope::Native)
                } else if session.primary_key_mode == KeyMode::K7
                    && applied_arrange.source_key_mode == Some(KeyMode::K7)
                    && session.chart.metadata.key_mode == KeyMode::K14
                    && mask == crate::screens::play_session::second_player_lane_mask(KeyMode::K14)
                    && session.replay_lane_mask.is_none_or(|replay_mask| replay_mask == mask)
                {
                    Some(ScoringScope::DisplayBattle7k)
                } else {
                    None
                }
            },
            result: play_result_from_session(session),
            // Battle presentation only scores the SP side of a DP-shaped chart.
            // 7K-to-9K can keep 7K rules on nine physical lanes.
            result_lane_key_mode: if session.display_only_lane_mask.iter().any(|&masked| masked) {
                session.primary_key_mode
            } else {
                session.chart.metadata.key_mode
            },
            auto_scratch_lanes: session.auto_scratch_lanes,
            primary_key_mode: session.primary_key_mode,
            replay_events: session.replay_recorder.events.clone(),
            judge_algorithm: session.judge.algorithm,
            judge_window_rates: Some(session.judge.window_rates),
            branch_decisions: session
                .chart
                .metadata
                .conditional
                .as_ref()
                .map(|_| session.conditional.decisions.clone()),
            reference_total: session.conditional.reference_total,
            kaleid: bmz_chart::kaleid::KaleidPlayEvidence {
                provenance: session.chart.metadata.kaleid.clone(),
                reference_total: session
                    .conditional
                    .reference_total
                    .unwrap_or(session.scored_total_notes),
                actual_total: session.scored_total_notes,
                preplay_lamp: session.conditional.best_lamp,
                branches: session.conditional.decisions.clone(),
                evaluations: session.conditional.evaluations.clone(),
                ended_at,
                scored_through: session.replay_stop_scored_through(),
                manually_stopped: session.manually_stopped,
                finished_early: session.finished_early,
                options: std::collections::BTreeMap::from([
                    ("judge_windows".into(), serde_json::json!(session.base_judge_windows)),
                    ("rule_mode".into(), serde_json::json!(session.rule_mode.as_str())),
                    (
                        "autoplay".into(),
                        serde_json::json!(
                            session.autoplay.as_ref().is_some_and(|auto| auto.is_full())
                        ),
                    ),
                    ("input_offset_us".into(), serde_json::json!(session.offsets.input_offset_us)),
                    ("assist_mask".into(), serde_json::json!(session.assist.effective_mask)),
                    ("session_mode".into(), serde_json::json!(session.session_mode_index)),
                ]),
            },
            replay_playback: session.replay_player.is_some() && session.replay_lane_mask.is_none(),
            replay_lane_mask: session.replay_lane_mask.is_some(),
            rule_mode: session.rule_mode,
            judge_id: session
                .judge
                .plugin()
                .map_or(bmz_gameplay::judge_id::JudgeId::Builtin(session.rule_mode), |rule| {
                    bmz_gameplay::judge_id::JudgeRule::judge_id(rule.as_ref())
                }),
            judge_plugin: session.judge.plugin().map(|rule| {
                crate::storage::judge_plugin_records::PluginRecordMeta::from_rule(rule.as_ref())
            }),
            note_judge_window: session.judge.window_set.note,
            gauge_carry: session.gauge.carry_values(),
            course_combo: session.display_combo(),
            course_max_combo: session.display_max_combo(),
            result_judgements: session.result_judgements.clone(),
            failed_gauge: (session.state == PlayState::Failed).then(|| session.gauge.clone()),
            manually_stopped: session.manually_stopped,
            floating_hispeed_used: session.floating_hispeed_used,
            assist: session.assist,
            battle_opponent: crate::screens::play_snapshot::final_opponent_render_snapshot(session),
            fail_measure: session.gauge_zero_measure(),
        }
    }
}

/// 保存の要求。主ルールと、判定プラグインの追加ルールで同じ組み立てを使う（違うのは
/// ゲージの種類・区分・リプレイを残すかどうかだけ）。
#[allow(clippy::too_many_arguments)]
fn store_request(
    snapshot: &FinishSessionSnapshot,
    applied_arrange: &AppliedArrange,
    score_key: ScoreKey,
    played_at: i64,
    finish_mode: FinishResultMode,
    gauge_option: String,
    rule_mode: bmz_gameplay::rule::RuleMode,
    save_replay: bool,
    ir_privacy: &crate::ir::folder_privacy::PlayIrPrivacy,
) -> StorePlayResultRequest {
    let arrange = applied_arrange.arrange;
    let arrange_seed = applied_arrange.seed;
    let random_seed = applied_arrange.packed_beatoraja_seed(snapshot.primary_key_mode);
    let arrange_pattern = applied_arrange.pattern.clone();
    StorePlayResultRequest {
        ir_privacy: ir_privacy.clone(),
        played_at,
        playtime_seconds: snapshot.playtime_seconds,
        ln_policy: score_key.ln_policy,
        double_option: score_key.double_option,
        applied_double_option: applied_arrange.double_option,
        random_seed,
        gauge_option,
        rule_mode: rule_mode.as_str().to_string(),
        assist_mask: crate::assist::recorded_mask(snapshot.assist),
        replay_events: snapshot.replay_events.clone(),
        judge_algorithm: snapshot.judge_algorithm,
        judge_window_rates: snapshot.judge_window_rates,
        branch_decisions: snapshot.branch_decisions.clone(),
        kaleid: Some(snapshot.kaleid.clone()),
        arrange,
        arrange_2p: applied_arrange.arrange_2p,
        arrange_seed,
        arrange_seed_2p: applied_arrange.seed_2p,
        lr2_seed: applied_arrange.lr2_seed,
        bms_random_choices: applied_arrange.bms_random_choices.clone(),
        bms_switch_choices: applied_arrange.bms_switch_choices.clone(),
        seed_scheme: if applied_arrange.legacy_seed {
            crate::storage::replay::SEED_SCHEME_LEGACY_SHARED_V3.to_string()
        } else {
            crate::storage::replay::SEED_SCHEME_BEATORAJA_24BIT_V1.to_string()
        },
        s_random_scheme: applied_arrange.s_random_scheme,
        s_random_scheme_2p: applied_arrange.s_random_scheme_2p,
        h_random_threshold_ms: applied_arrange.h_random_threshold_ms,
        freq_semitones: applied_arrange.freq_semitones,
        freq_audio_mode: applied_arrange.freq_audio_mode,
        arrange_pattern,
        update_score: snapshot.assist.score_update_enabled(),
        save_replay,
        mode: finish_mode.store_mode(),
    }
}

struct PluginComparisonRecord<'a> {
    snapshot: &'a FinishSessionSnapshot,
    applied_arrange: &'a AppliedArrange,
    profile_paths: &'a ProfilePaths,
    replay_config: &'a ReplayConfig,
    score_key: ScoreKey,
    played_at: i64,
    finish_mode: FinishResultMode,
    /// false のときは、記録を読むだけで書かない（途中終了・失敗・記録しない条件）。
    store: bool,
}

/// 判定プラグインの追加ルールの成績を、そのプラグインの記録先（`judges/<id>/`、種類ごと）に保存し、
/// リザルトの比較表示（MYBEST・差分）へ反映する。主ルールの `score.db` とIRには何も書かない。
/// リプレイは残さない。
fn record_plugin_comparison(
    comparison: &mut ComparisonResult,
    request: PluginComparisonRecord<'_>,
) -> Result<()> {
    use crate::storage::judge_plugin_records as records;
    let Some(meta) = comparison.plugin.as_ref().and_then(|plugin| plugin.meta.clone()) else {
        return Ok(());
    };
    let key = request.score_key.with_rule_mode(bmz_gameplay::rule::RuleMode::Beatoraja);
    let db;
    let previous;
    if request.store {
        let mut store =
            records::open_plugin_record_store(request.profile_paths, &meta, request.played_at)?;
        previous = store.db.best_scores_for_charts(&[key]).ok().and_then(|mut b| b.pop());
        crate::storage::play_result::store_play_result_with_judge_plugin(
            &mut store.db,
            &store.paths,
            request.replay_config,
            &comparison.result,
            store_request(
                request.snapshot,
                request.applied_arrange,
                key,
                request.played_at,
                request.finish_mode,
                meta.gauge_option(),
                bmz_gameplay::rule::RuleMode::Beatoraja,
                false,
                &Default::default(),
            ),
            Some(crate::storage::replay::ReplayJudgePlugin {
                plugin_id: meta.plugin_id.clone(),
                rule_revision: meta.rule_revision,
                wasm_sha256: meta.wasm_sha256.clone(),
                gauge_kind: meta.gauge_kind,
            }),
        )?;
        db = store.db;
    } else {
        let path = records::plugin_score_db_for_view(
            request.profile_paths,
            &meta.plugin_id,
            meta.gauge_kind,
        )?;
        db = ScoreDatabase::open(&path)?;
        previous = db.best_scores_for_charts(&[key]).ok().and_then(|mut b| b.pop());
    }
    let other = &mut comparison.summary;
    if let Some(best) = &previous {
        other.previous_best_ex_score = Some(best.ex_score);
        other.previous_best_clear_type = clear_type_from_name(&best.clear_type);
        other.previous_best_max_combo = Some(best.max_combo);
        other.previous_best_bp = Some(best.bp);
        other.skin_attempt.best_score_options = best.play_options;
    }
    if let Ok(mut bests) = db.best_scores_for_charts(&[key])
        && let Some(best) = bests.pop()
    {
        other.best_ex_score = Some(best.ex_score);
        other.best_clear_type = clear_type_from_name(&best.clear_type);
        other.best_max_combo = Some(best.max_combo);
        other.best_bp = Some(best.bp);
    }
    Ok(())
}

struct FinishSessionSnapshotResultRequest<'a> {
    ir_privacy: Option<&'a crate::ir::folder_privacy::PlayIrPrivacy>,
    profile_paths: &'a ProfilePaths,
    replay_config: &'a ReplayConfig,
    ir_config: &'a IrConfig,
    snapshot: &'a FinishSessionSnapshot,
    played_at: i64,
    applied_arrange: &'a AppliedArrange,
    source_ln_profile: ChartLnProfile,
    chart_length_ms: Option<u64>,
    play_duration_ms: Option<u64>,
    target_ex_score: Option<u32>,
    score_key: ScoreKey,
    practice_mode: bool,
    finish_mode: FinishResultMode,
}

pub fn finish_session_result(
    score_db: &mut ScoreDatabase,
    network_db: &mut NetworkDatabase,
    request: FinishSessionResultRequest<'_>,
) -> Result<FinishedPlaySession> {
    finish_session_result_when(score_db, network_db, request, FinishSessionReadiness::Terminal)
}

fn finish_session_result_when(
    score_db: &mut ScoreDatabase,
    network_db: &mut NetworkDatabase,
    request: FinishSessionResultRequest<'_>,
    readiness: FinishSessionReadiness,
) -> Result<FinishedPlaySession> {
    let FinishSessionResultRequest {
        ir_privacy,
        profile_paths,
        replay_config,
        ir_config,
        session,
        played_at,
        applied_arrange,
        source_ln_profile,
        chart_length_ms,
        play_duration_ms,
        target_ex_score,
        score_key,
        practice_mode,
        finish_mode,
    } = request;
    let settled_at = match readiness {
        FinishSessionReadiness::Terminal => None,
        FinishSessionReadiness::SettledAt(at) => Some(at),
    };
    session.ensure_result_ready(settled_at)?;
    let snapshot = session.capture_result(source_ln_profile, applied_arrange, settled_at)?;
    finish_session_snapshot_result(
        score_db,
        network_db,
        FinishSessionSnapshotResultRequest {
            ir_privacy,
            profile_paths,
            replay_config,
            ir_config,
            snapshot: &snapshot,
            played_at,
            applied_arrange,
            source_ln_profile,
            chart_length_ms,
            play_duration_ms,
            target_ex_score,
            score_key,
            practice_mode,
            finish_mode,
        },
    )
}

/// Result 画面に出す値のうち、保存した記録や自己ベストを読まずに決まる部分。
/// 保存の経路と動画出力で共有する。
fn result_summary_for_play(
    snapshot: &FinishSessionSnapshot,
    applied_arrange: &AppliedArrange,
    stored: &StoredPlayResult,
    finish_mode: FinishResultMode,
) -> ResultSummary {
    let result = &snapshot.result;
    let mut summary = ResultSummary::from_play_result(result, stored, &snapshot.chart);
    summary.total_gauge = bmz_gameplay::gauge::gauge_total_for_play(
        &snapshot.chart.metadata,
        snapshot.reference_total.unwrap_or(result.total_notes),
        snapshot.rule_mode,
    ) as f32;
    summary.judge_plugin = snapshot.judge_plugin.as_ref().map(|meta| meta.plugin_id.clone());
    summary.skin_attempt = snapshot.skin_attempt;
    summary.fail_measure = snapshot.fail_measure;
    summary.key_mode = snapshot.primary_key_mode;
    summary.note_judge_window = Some(snapshot.note_judge_window);
    summary.clear_type = finish_mode.summary_clear_type(result.clear_type);
    summary.arrange = applied_arrange.arrange.as_str().to_string();
    summary.arrange_2p = applied_arrange.arrange_2p.as_str().to_string();
    summary.lane_shuffle_pattern = applied_arrange.pattern.clone().unwrap_or_default();
    summary.battle_opponent = snapshot.battle_opponent.clone();
    summary.saved_replay_slots = stored.slot_paths.each_ref().map(Option::is_some);
    summary
}

/// 記録を読まず書かずに、終わったプレイの Result の値を作る（動画出力用）。
pub(crate) fn unsaved_result(
    session: &GameSession,
    source_ln_profile: ChartLnProfile,
    applied_arrange: &AppliedArrange,
) -> (ResultSummary, ResultLaneDetails) {
    let snapshot =
        FinishSessionSnapshot::from_session(session, source_ln_profile, applied_arrange, None);
    let summary = result_summary_for_play(
        &snapshot,
        applied_arrange,
        &StoredPlayResult::default(),
        FinishResultMode::Normal,
    );
    let lanes = ResultLaneDetails::new(
        &snapshot.chart,
        &snapshot.result,
        applied_arrange,
        snapshot.result_lane_key_mode,
        &snapshot.auto_scratch_lanes,
    );
    (summary, lanes)
}

fn finish_session_snapshot_result(
    score_db: &mut ScoreDatabase,
    network_db: &mut NetworkDatabase,
    request: FinishSessionSnapshotResultRequest<'_>,
) -> Result<FinishedPlaySession> {
    let FinishSessionSnapshotResultRequest {
        ir_privacy,
        profile_paths,
        replay_config,
        ir_config,
        snapshot,
        played_at,
        applied_arrange,
        source_ln_profile,
        chart_length_ms,
        play_duration_ms,
        target_ex_score,
        score_key,
        practice_mode,
        finish_mode,
    } = request;
    // 主判定がプラグインのとき、IR に送る裏の判定は、プラグインの記録先ではなく元の `score.db` に書く。
    let original_score_db: &mut ScoreDatabase = score_db;
    let mut ir_privacy = ir_privacy.cloned().unwrap_or_default();
    let sha256 = crate::storage::common::hash_to_hex(&snapshot.result.chart_sha256);
    ir_privacy.disabled |=
        crate::ir::folder_privacy::check_play(&profile_paths.root_dir, &ir_privacy, &sha256)
            .is_err();
    let result = snapshot.result.clone();
    let replay_playback = snapshot.replay_playback;
    let base_persistence_disabled =
        applied_arrange.score_persistence_disabled() || crate::cli::latency_validation_enabled();
    // オートプレイ / リプレイ再生 / プラクティス時はスコア・リプレイをDBに保存しない
    // （リザルト画面の表示のみ行う）。
    let full_autoplay = result.autoplay;
    let stores_play =
        !full_autoplay && !replay_playback && !practice_mode && !base_persistence_disabled;
    // 判定プラグインのプレイは、内蔵ルールの `score.db` に何も書かず、プラグインごとの
    // 記録先（`judges/<plugin_id>/score.db` とそのリプレイ）に書く。
    let mut plugin_store = match (&snapshot.judge_plugin, stores_play) {
        (Some(meta), true) => Some(crate::storage::judge_plugin_records::open_plugin_record_store(
            profile_paths,
            meta,
            played_at,
        )?),
        _ => None,
    };
    let plugin_play_stored = plugin_store.is_some();
    let conversion_persistence_disabled =
        base_persistence_disabled || (snapshot.judge_plugin.is_some() && !plugin_play_stored);
    // 以降の読み書きは、プラグインのプレイでは記録先を差し替える。記録の区分は、プロファイルの
    // 内蔵ルールの設定に左右されない一定の値にする（`rule_revision` が区分）。
    // 判定プラグインの追加ルールは、プラグインモードの差し替え前の（元の）保存先から記録先を決める。
    let (original_profile_paths, original_score_key) = (profile_paths, score_key);
    let (score_db, profile_paths, score_key): (&mut ScoreDatabase, &ProfilePaths, ScoreKey) =
        match &mut plugin_store {
            Some(store) => (
                &mut store.db,
                &store.paths,
                score_key.with_rule_mode(bmz_gameplay::rule::RuleMode::Beatoraja),
            ),
            None => (&mut *original_score_db, profile_paths, score_key),
        };
    let previous_best = (!conversion_persistence_disabled)
        .then(|| score_db.best_scores_for_charts(&[score_key]).ok())
        .flatten()
        .and_then(|mut bests| bests.pop());
    // 判定プラグインの追加ルールの比較は、内蔵ルールの `score.db` の自己ベストを見ない。
    let comparison_keys: Vec<_> = snapshot
        .comparisons
        .iter()
        .map(|c| c.plugin.is_none().then(|| score_key.with_rule_mode(c.rule)))
        .collect();
    let comparison_bests = if conversion_persistence_disabled || comparison_keys.is_empty() {
        HashMap::new()
    } else {
        let comparison_keys: Vec<_> = comparison_keys.iter().flatten().copied().collect();
        score_db.best_score_map_for_charts(&comparison_keys).unwrap_or_else(|error| {
            tracing::warn!(%error, "failed to load comparison rule bests");
            HashMap::new()
        })
    };
    // 内蔵ルールの記録だけが、選曲画面の成績の更新・IR 結果の取得につながる。
    let score_data_changed = !full_autoplay
        && !replay_playback
        && !practice_mode
        && !conversion_persistence_disabled
        && !plugin_play_stored;
    let stored = if full_autoplay
        || replay_playback
        || practice_mode
        || conversion_persistence_disabled
    {
        StoredPlayResult {
            score_history_id: 0,
            played_at,
            replay_path: String::new(),
            replay_sha256: None,
            replay_sizes: Default::default(),
            replay_save_failed: false,
            pending_replay: None,
            slot_paths: [None, None, None, None],
            device_type: InputDeviceKind::Keyboard,
        }
    } else {
        crate::storage::play_result::store_play_result_with_judge_plugin(
            score_db,
            profile_paths,
            replay_config,
            &result,
            store_request(
                snapshot,
                applied_arrange,
                score_key,
                played_at,
                finish_mode,
                // プラグインのプレイは、選んだゲージの種類（宣言があるときだけ）を残す。
                snapshot.judge_plugin.as_ref().map(|meta| meta.gauge_option()).unwrap_or_default(),
                // プラグインの記録先では、区分の列は一定の値（`score_key` と同じ）。
                if plugin_play_stored {
                    bmz_gameplay::rule::RuleMode::Beatoraja
                } else {
                    snapshot.rule_mode
                },
                true,
                &ir_privacy,
            ),
            snapshot.judge_plugin.as_ref().map(|meta| crate::storage::replay::ReplayJudgePlugin {
                plugin_id: meta.plugin_id.clone(),
                rule_revision: meta.rule_revision,
                wasm_sha256: meta.wasm_sha256.clone(),
                gauge_kind: meta.gauge_kind,
            }),
        )?
    };
    // プラグインの記録は別の DB にある。履歴の番号やリプレイの場所は、内蔵ルールの `score.db`
    // では意味が無く、IR・選曲画面の成績に取り違えられないよう、返す値からは外す。
    let mut stored = stored;
    let plugin_record = match (&snapshot.judge_plugin, plugin_play_stored) {
        (Some(meta), true) => Some(PluginPlayRecord { meta: meta.clone(), stored: stored.clone() }),
        _ => None,
    };
    if plugin_play_stored {
        tracing::info!(
            plugin = snapshot.judge_plugin.as_ref().map(|m| m.plugin_id.as_str()),
            score_history_id = stored.score_history_id,
            "stored judge plugin play result"
        );
        stored.score_history_id = 0;
        stored.replay_path = String::new();
        stored.slot_paths = [None, None, None, None];
    }
    let mut summary = result_summary_for_play(snapshot, applied_arrange, &stored, finish_mode);
    summary.folder_ir_disabled = ir_privacy.disabled;
    summary.last_played_at =
        score_data_changed.then_some(stored.played_at).filter(|date| *date > 0);
    // Result refers to the same pre-save record as its MYBEST score display.
    summary.skin_attempt.best_score_options =
        previous_best.as_ref().and_then(|best| best.play_options);
    summary.target_ex_score = target_ex_score;
    if let Some(best) = &previous_best {
        summary.previous_best_ex_score = Some(best.ex_score);
        summary.previous_best_clear_type = clear_type_from_name(&best.clear_type);
        summary.previous_best_max_combo = Some(best.max_combo);
        summary.previous_best_bp = Some(best.bp);
    }
    // 過去ベストスコア・ベストコンボを ResultSummary にフィルする。
    // 今回のスコアが直前に upsert_score_best されているので、`best_*` は
    // 「現在の最高記録」を返す。差分表示は `current - best` として 0 になり得る。
    let mut saved_best_score = None;
    if !conversion_persistence_disabled
        && let Ok(bests) = score_db.best_scores_for_charts(&[score_key])
        && let Some(best) = bests.into_iter().next()
    {
        summary.best_ex_score = Some(best.ex_score);
        summary.best_clear_type = clear_type_from_name(&best.clear_type);
        summary.best_max_combo = Some(best.max_combo);
        summary.best_bp = Some(best.bp);
        if score_data_changed {
            saved_best_score = Some(Arc::new(best));
        }
    }
    if !conversion_persistence_disabled
        && let Ok(slots) = score_db.replay_slots_for_chart(score_key)
    {
        summary.replay_slots = slots.each_ref().map(Option::is_some);
        for (index, saved) in summary.saved_replay_slots.iter().enumerate() {
            if *saved {
                summary.replay_slots[index] = true;
            }
        }
    }
    if !ir_privacy.disabled
        && finish_mode.enqueue_score_ir()
        && snapshot.assist.score_update_enabled()
        && !conversion_persistence_disabled
        && snapshot.judge_id.ir_eligible()
    {
        enqueue_ir_jobs(
            score_db,
            network_db,
            ir_config,
            EnqueueIrJobsRequest {
                snapshot,
                stored: &stored,
                played_at,
                score_key,
                applied_arrange,
                source_ln_profile,
                finish_mode,
                chart_length_ms,
                play_duration_ms,
                summary: &mut summary,
                previous_best: previous_best.as_ref(),
            },
        );
    } else if finish_mode.enqueue_score_ir()
        && snapshot.assist.score_update_enabled()
        && !conversion_persistence_disabled
        && let Some(reason) = snapshot.judge_id.ir_ineligible_reason()
    {
        // IR に送れない判定（DX・プラグイン）は、送らない理由を各 provider に出す。
        for provider in ir_config.providers.iter().filter(|p| p.enabled && !p.base_url.is_empty()) {
            record_ir_ineligible(&mut summary, provider, reason.to_string());
        }
    }

    let lane_details = ResultLaneDetails::new(
        &snapshot.chart,
        &result,
        applied_arrange,
        snapshot.result_lane_key_mode,
        &snapshot.auto_scratch_lanes,
    );
    let mut comparisons = snapshot.comparisons.clone();
    for (comparison, key) in comparisons.iter_mut().zip(comparison_keys) {
        let other = &mut comparison.summary;
        other.skin_attempt.display_rule_index =
            Some(crate::skin_extension::rule_mode_index(comparison.rule));
        other.target_ex_score = summary.target_ex_score;
        other.target_bp = summary.target_bp;
        other.target_max_combo = summary.target_max_combo;
        other.target_clear_type = summary.target_clear_type;
        if comparison.plugin.is_some() {
            // 判定プラグインの追加ルールは、リプレイを残さない（主ルールのリプレイを見せない）。
            other.replay_slots = [false; 4];
            other.saved_replay_slots = [false; 4];
        } else {
            other.replay_slots = summary.replay_slots;
            other.saved_replay_slots = summary.saved_replay_slots;
        }
        if comparison.plugin.is_some() {
            // 追加ルールのプラグインは、そのプラグインの記録（`judges/<id>/`）に保存し、自己ベストもそこから読む。
            let storable = stores_play
                && snapshot.assist.score_update_enabled()
                && !comparison.interrupted
                && comparison.plugin.as_ref().is_some_and(|plugin| plugin.failure.is_none());
            if let Err(error) = record_plugin_comparison(
                comparison,
                PluginComparisonRecord {
                    snapshot,
                    applied_arrange,
                    profile_paths: original_profile_paths,
                    replay_config,
                    score_key: original_score_key,
                    played_at,
                    finish_mode,
                    store: storable,
                },
            ) {
                tracing::warn!(%error, "failed to record the additional rule judge plugin result");
            }
            continue;
        }
        if let Some(best) = key.and_then(|key| comparison_bests.get(&key)) {
            other.best_clear_type = clear_type_from_name(&best.clear_type);
            other.previous_best_clear_type = other.best_clear_type;
            other.skin_attempt.best_score_options = best.play_options;
            if best.numeric_score_available {
                other.best_ex_score = Some(best.ex_score);
                other.best_max_combo = Some(best.max_combo);
                other.best_bp = Some(best.bp);
                other.previous_best_ex_score = other.best_ex_score;
                other.previous_best_max_combo = other.best_max_combo;
                other.previous_best_bp = other.best_bp;
            }
        }
    }
    // 主判定がプラグインのとき、IR に送る裏の判定（内蔵ルール）の成績を、通常のプレイと同じ手順で
    // 内蔵ルールの `score.db` に保存して IR に送る。プラグインの成績は今までどおりプラグインの記録先に
    // だけ残し、IR には送らない。保存した成績と送った成績は同じ結果なので、食い違わない。
    let mut score_data_changed = score_data_changed;
    let ir_backing = match &snapshot.ir_backing {
        None => None,
        Some(IrBackingSnapshot { rule, snapshot: None }) => {
            Some(IrBackingResult { rule: *rule, scored: false, queued_jobs: 0, last_error: None })
        }
        Some(IrBackingSnapshot { rule, snapshot: Some(backing) }) => {
            let backed = finish_session_snapshot_result(
                original_score_db,
                network_db,
                FinishSessionSnapshotResultRequest {
                    ir_privacy: Some(&ir_privacy),
                    profile_paths: original_profile_paths,
                    replay_config,
                    ir_config,
                    snapshot: backing,
                    played_at,
                    applied_arrange,
                    source_ln_profile,
                    chart_length_ms,
                    play_duration_ms,
                    target_ex_score,
                    score_key: original_score_key.with_rule_mode(*rule),
                    practice_mode,
                    finish_mode,
                },
            );
            match backed {
                Ok(backed) => {
                    // 選曲画面の成績は、保存した裏の判定の成績で更新する。
                    score_data_changed = backed.score_data_changed;
                    saved_best_score = backed.saved_best_score.clone();
                    summary.last_played_at = backed.summary.last_played_at;
                    summary.saved_replay_slots = backed.summary.saved_replay_slots;
                    summary.replay_slots = backed.summary.replay_slots;
                    summary.ir_queued_jobs = backed.summary.ir_queued_jobs;
                    summary.ir_last_error = backed.summary.ir_last_error.clone();
                    summary.ir_ineligible = backed.summary.ir_ineligible.clone();
                    Some(IrBackingResult {
                        rule: *rule,
                        scored: true,
                        queued_jobs: backed.summary.ir_queued_jobs,
                        last_error: backed.summary.ir_last_error,
                    })
                }
                Err(error) => {
                    tracing::warn!(%error, "failed to record the IR judge result");
                    Some(IrBackingResult {
                        rule: *rule,
                        scored: true,
                        queued_jobs: 0,
                        last_error: Some(error.to_string()),
                    })
                }
            }
        }
    };
    // 選曲画面の成績の更新は、保存した裏の判定の区分で探す。
    let saved_rule_mode = match &ir_backing {
        Some(IrBackingResult { rule, scored: true, .. }) => *rule,
        _ => score_key.rule_mode,
    };
    Ok(FinishedPlaySession {
        ir_backing,
        plugin_record,
        comparisons,
        display_index: 0,
        conditional_reference_total: snapshot.reference_total,
        kaleid: snapshot.kaleid.provenance.clone(),
        bokutachi_dan_stage: (finish_mode == FinishResultMode::CourseStage).then(|| {
            crate::ir::bokutachi::dan::StageEvidence {
                chart_md5: crate::storage::common::hash_to_hex(&snapshot.chart.identity.file_md5),
                chart_sha256: crate::storage::common::hash_to_hex(&result.chart_sha256),
                score_history_id: stored.score_history_id,
                played_at: stored.played_at,
                source_key_mode: applied_arrange.source_key_mode,
                primary_key_mode: snapshot.primary_key_mode,
                conversion: applied_arrange.key_mode_conversion,
                native_scoring: snapshot.bokutachi_scoring_scope
                    == Some(crate::ir::bokutachi::ScoringScope::Native),
                ln_policy: score_key.ln_policy,
                rule_mode: snapshot.rule_mode,
                gauge: result.gauge_type,
                clear: result.clear_type,
                gauge_value: result.gauge_value,
                gauge_carry: snapshot.gauge_carry.iter().map(|g| (g.gauge_type, g.value)).collect(),
                completed: snapshot.completed,
                normal_score: score_data_changed
                    && snapshot.assist.score_update_enabled()
                    && stored.score_history_id > 0,
                has_bms_random: snapshot.chart.metadata.has_bms_random,
                kaleid: snapshot.chart.metadata.kaleid.clone(),
                scored_notes: result.total_notes,
                arrange: applied_arrange.arrange,
                arrange_2p: applied_arrange.arrange_2p,
                double_option: applied_arrange.double_option,
            }
        }),
        result,
        stored,
        summary,
        lane_details: Some(Arc::new(lane_details)),
        gauge_carry: snapshot.gauge_carry.clone(),
        course_combo: snapshot.course_combo,
        course_max_combo: snapshot.course_max_combo,
        replay_playback,
        arrange: applied_arrange.arrange,
        applied_arrange: applied_arrange.clone(),
        ln_policy: score_key.ln_policy,
        double_option: score_key.double_option,
        rule_mode: saved_rule_mode,
        assist: snapshot.assist,
        floating_hispeed_used: snapshot.floating_hispeed_used,
        score_data_changed,
        nonstop: nonstop_finish(
            snapshot,
            profile_paths,
            played_at,
            applied_arrange.arrange.as_str(),
        ),
        saved_best_score,
    })
}

fn clear_type_from_name(name: &str) -> Option<ClearType> {
    match name {
        "NoPlay" => Some(ClearType::NoPlay),
        "Failed" => Some(ClearType::Failed),
        "AssistEasy" => Some(ClearType::AssistEasy),
        "LightAssistEasy" => Some(ClearType::LightAssistEasy),
        "Easy" => Some(ClearType::Easy),
        "Normal" => Some(ClearType::Normal),
        "Hard" => Some(ClearType::Hard),
        "ExHard" => Some(ClearType::ExHard),
        "FullCombo" => Some(ClearType::FullCombo),
        "Perfect" => Some(ClearType::Perfect),
        "Max" => Some(ClearType::Max),
        _ => None,
    }
}

struct EnqueueIrJobsRequest<'a> {
    snapshot: &'a FinishSessionSnapshot,
    stored: &'a StoredPlayResult,
    played_at: i64,
    score_key: ScoreKey,
    applied_arrange: &'a AppliedArrange,
    source_ln_profile: ChartLnProfile,
    finish_mode: FinishResultMode,
    chart_length_ms: Option<u64>,
    play_duration_ms: Option<u64>,
    summary: &'a mut ResultSummary,
    previous_best: Option<&'a crate::storage::score_db::BestScoreSummary>,
}

fn enqueue_ir_jobs(
    score_db: &ScoreDatabase,
    network_db: &mut NetworkDatabase,
    ir_config: &IrConfig,
    request: EnqueueIrJobsRequest<'_>,
) {
    let EnqueueIrJobsRequest {
        snapshot,
        stored,
        played_at,
        score_key,
        applied_arrange,
        source_ln_profile,
        finish_mode,
        chart_length_ms,
        play_duration_ms,
        summary,
        previous_best,
    } = request;
    if stored.score_history_id <= 0 {
        return;
    }
    // 第 1 の門：IR に送れない判定（プラグイン・DX MODE）ではジョブを作らない。
    let Some(ir_rule_mode) = snapshot.judge_id.ir_rule_mode() else {
        return;
    };
    let result = &snapshot.result;
    let enabled: Vec<_> = ir_config
        .providers
        .iter()
        .filter(|provider| {
            let bokutachi = crate::ir::bokutachi::is_config(provider);
            let complete_song = if bokutachi && finish_mode == FinishResultMode::CourseStage {
                snapshot.completed
            } else {
                !snapshot.manually_stopped
            };
            provider.enabled
                && ((bokutachi
                    && snapshot.primary_key_mode == KeyMode::K9
                    && provider.send_policy
                        == crate::config::profile_config::IrSendPolicyConfig::UpdateScore)
                    || should_send_ir_score(
                        provider.send_policy,
                        result,
                        summary.clear_type,
                        complete_song,
                        previous_best,
                    ))
        })
        .collect();
    if enabled.is_empty() {
        return;
    }
    let idempotency_key = match crate::ir::payload::new_score_idempotency_key() {
        Ok(key) => key,
        Err(error) => {
            summary.ir_last_error = Some(error.to_string());
            tracing::error!(%error, "failed to create IR submission");
            return;
        }
    };
    // Use the serialized byte count and hash from the save. Keep the full
    // local replay and avoid reading it again on the result frame.
    let replay_hash = match crate::ir::bmz_official::check_replay_size(
        stored.replay_sizes.file.max(stored.replay_sizes.toml) as u64,
    ) {
        Ok(()) => stored.replay_sha256.clone(),
        Err(error) => {
            tracing::warn!(%error, score_id = stored.score_history_id, "sending score without replay");
            None
        }
    };
    let mut payload = build_score_submission(
        &snapshot.chart,
        result,
        IrSubmissionContext {
            played_at,
            play_duration_ms,
            chart_length_ms,
            ln_policy: score_key.ln_policy,
            source_ln_profile,
            gauge_option: result.gauge_type.as_str().to_string(),
            device_type: stored.device_type,
            idempotency_key,
            arrange: applied_arrange.arrange,
            arrange_2p: if snapshot.replay_lane_mask {
                crate::select_options::ArrangeOption::Normal
            } else {
                applied_arrange.arrange_2p
            },
            double_option: score_key.double_option,
            applied_double_option: applied_arrange.double_option,
            arrange_seed: applied_arrange.packed_beatoraja_seed(snapshot.primary_key_mode),
            random_seed: applied_arrange.packed_beatoraja_seed(snapshot.primary_key_mode),
            seed_scheme: if applied_arrange.legacy_seed {
                crate::storage::replay::SEED_SCHEME_LEGACY_SHARED_V3.to_string()
            } else {
                crate::storage::replay::SEED_SCHEME_BEATORAJA_24BIT_V1.to_string()
            },
            bms_random_choices: applied_arrange.bms_random_choices.clone(),
            bms_switch_choices: applied_arrange.bms_switch_choices.clone(),
            rule_mode: ir_rule_mode,
            course_stage: finish_mode == FinishResultMode::CourseStage,
            floating_hispeed_used: snapshot.floating_hispeed_used,
            replay_hash,
        },
    );
    // play_options is signed and persisted; `evidence` is reserved for the signature envelope.
    payload.play_options.insert("kaleid".into(), serde_json::json!(snapshot.kaleid));
    let Ok(payload_json) = serde_json::to_string(&payload) else {
        summary.ir_last_error = Some("failed to serialize IR payload".to_string());
        return;
    };
    for provider in enabled {
        if let Some(reason) =
            crate::ir::kaleid::block_reason(provider, &snapshot.chart.metadata.kaleid)
        {
            record_ir_ineligible(summary, provider, reason.to_string());
            tracing::info!(provider = %provider.provider, reason, "IR submission unavailable; local result retained");
            continue;
        }
        let eligibility = if crate::ir::bms_ir::is_bms_ir_config(provider) {
            crate::ir::bms_ir::ensure_score_payload_supported(&payload)
        } else if crate::ir::rian_ir::is_rian_ir_config(provider) {
            crate::ir::rian_ir::ensure_score_payload_supported(&payload)
        } else {
            Ok(())
        };
        if let Err(error) = eligibility {
            record_ir_ineligible(summary, provider, error.to_string());
            tracing::info!(provider = %provider.provider, %error, "IR submission unavailable; local result retained");
            continue;
        }
        let bokutachi_payload = if crate::ir::bokutachi::is_config(provider) {
            let prepared = (|| -> anyhow::Result<String> {
                use crate::ir::bokutachi::{CourseStageContext, Game, PlayContext};
                let ctx = PlayContext {
                    version: 2,
                    origin: crate::ir::credentials::credential_origin(&provider.base_url)?,
                    new_normal_single: finish_mode == FinishResultMode::Normal,
                    course_stage: (finish_mode == FinishResultMode::CourseStage).then_some(
                        CourseStageContext {
                            source_clear: snapshot.result.clear_type,
                            completed: snapshot.completed,
                        },
                    ),
                    normal_score_and_effective_assist_passed: snapshot
                        .assist
                        .score_update_enabled(),
                    source_key_mode: applied_arrange
                        .source_key_mode
                        .context("Bokutachi: original chart mode is unavailable")?,
                    primary_key_mode: snapshot.primary_key_mode,
                    conversion: applied_arrange.key_mode_conversion,
                    scoring_scope: snapshot
                        .bokutachi_scoring_scope
                        .context("Bokutachi: cannot verify the player's scoring lanes")?,
                    game: Game::for_play(
                        snapshot.primary_key_mode,
                        snapshot.rule_mode.as_str(),
                        stored.device_type.as_str(),
                    )?,
                };
                let mut dedicated = payload.clone();
                dedicated.play_options.insert("bokutachi".into(), serde_json::to_value(ctx)?);
                crate::ir::bokutachi::context(&dedicated)?;
                serde_json::to_string(&dedicated).map_err(Into::into)
            })();
            match prepared {
                Ok(json) => {
                    if snapshot.primary_key_mode == KeyMode::K9
                        && provider.send_policy
                            == crate::config::profile_config::IrSendPolicyConfig::UpdateScore
                    {
                        match score_db.improves_device_best_with_lamp(
                            score_key,
                            stored.device_type,
                            stored.score_history_id,
                            result,
                            summary.clear_type,
                        ) {
                            Ok(true) => {}
                            Ok(false) => continue,
                            Err(error) => {
                                summary.ir_last_error = Some(format!(
                                    "Bokutachi: could not compare previous scores: {error}"
                                ));
                                continue;
                            }
                        }
                    }
                    Some(json)
                }
                Err(error) => {
                    record_ir_ineligible(summary, provider, error.to_string());
                    continue;
                }
            }
        } else {
            None
        };
        if crate::ir::rian_ir::is_rian_ir_config(provider)
            && !crate::ir::rian_ir::score_duration_plausible(
                &payload.result.clear,
                chart_length_ms,
                play_duration_ms,
                snapshot.chart.metadata.has_bms_random
                    || snapshot.chart.metadata.kaleid.source.conditional,
            )
        {
            let error = format!(
                "rianIR duration check rejected locally: length_ms={}, play_duration_ms={}",
                chart_length_ms.unwrap_or_default(),
                play_duration_ms.unwrap_or_default()
            );
            tracing::warn!(%error, "skipped implausible rianIR score job");
            record_ir_ineligible(summary, provider, error);
            continue;
        }
        let Some(provider_key) = crate::ir::provider_key::configured_provider_key(provider) else {
            summary.ir_last_error = Some(format!(
                "IR provider '{}' is missing provider_key; log in again",
                provider.provider
            ));
            continue;
        };
        match network_db.enqueue_ir_score_job(&NewIrScoreJob {
            provider: provider_key.to_string(),
            account_id: provider.account_id.clone(),
            kind: IrJobKind::Score,
            local_score_id: stored.score_history_id,
            chart_sha256: result.chart_sha256,
            ln_policy: score_key.ln_policy,
            payload_json: bokutachi_payload.unwrap_or_else(|| payload_json.clone()),
            now: played_at,
        }) {
            Ok(_) => summary.ir_queued_jobs += 1,
            Err(error) => {
                summary.ir_last_error = Some(error.to_string());
                tracing::warn!(provider = provider.provider, provider_key, %error, "failed to enqueue IR score job");
            }
        }
    }
}

/// providerの受入条件で送信しなかったことを記録する。
///
/// Result IRの表示行はprovider_keyで照合する。provider_keyが無いproviderは行が無いため、
/// 従来どおり上部の注記へ回す。
fn record_ir_ineligible(
    summary: &mut ResultSummary,
    provider: &crate::config::profile_config::IrProviderConfig,
    reason: String,
) {
    match crate::ir::provider_key::configured_provider_key(provider) {
        Some(provider_key) => {
            summary.ir_ineligible.push(crate::screens::result_ir::ResultIrIneligibleProvider {
                provider_key: provider_key.to_string(),
                reason,
            })
        }
        None => summary.ir_last_error = Some(reason),
    }
}

/// 送信ポリシーによる IR ジョブ作成可否。
///
/// - `Always`: 常に送る
/// - `CompleteSong`: `complete_song` が真で、最終ゲージが 0 より大きい場合だけ送る。
///   呼び出し側は通常、手動中断していないことを渡す。Bokutachiのコース中の単曲では、
///   全ノーツを処理したこと (`snapshot.completed`) を渡す。
///   ASSIST EASY / EASY / NORMAL はゲージ下限が 2% で 0 にならないため、
///   ゲージだけでは Esc などによる中断を区別できない
/// - `UpdateScore`: EX / clear / max combo / BP / CB のいずれかが
///   ローカルベストから改善した場合 (または初プレイ) だけ送る。
///   clear は記録するランプ `recorded_lamp` (コース中の単曲では丸めたランプ) で比べ、
///   BP / CB は途中FAILEDの未処理ノーツを含む `result` の記録値で比べる
///
/// サーバー側でも best 更新判定は別途行われるため、これはクライアント側の
/// 送信量制御にすぎない。
fn should_send_ir_score(
    policy: crate::config::profile_config::IrSendPolicyConfig,
    result: &PlayResult,
    recorded_lamp: ClearType,
    complete_song: bool,
    previous_best: Option<&crate::storage::score_db::BestScoreSummary>,
) -> bool {
    use crate::config::profile_config::IrSendPolicyConfig;
    match policy {
        IrSendPolicyConfig::Always => true,
        IrSendPolicyConfig::CompleteSong => complete_song && result.gauge_value > 0.0,
        IrSendPolicyConfig::UpdateScore => {
            let Some(best) = previous_best else {
                return true;
            };
            let best_clear_rank =
                clear_type_from_name(&best.clear_type).map(|clear| clear as i32).unwrap_or(0);
            result.score.ex_score() > best.ex_score
                || (recorded_lamp as i32) > best_clear_rank
                || result.score.max_combo > best.max_combo
                || result.record_bp() < best.bp
                || result.record_cb() < best.cb
        }
    }
}

pub fn finish_session_result_once(
    cached: &mut Option<FinishedPlaySession>,
    score_db: &mut ScoreDatabase,
    network_db: &mut NetworkDatabase,
    request: FinishSessionResultOnceRequest<'_>,
) -> Result<FinishedPlaySession> {
    finish_session_result_once_when(
        cached,
        score_db,
        network_db,
        request,
        FinishSessionReadiness::Terminal,
    )
}

/// 判定結果が確定済みなら、Play の終了演出を待たずに結果を一度だけ保存する。
pub fn finish_settled_session_result_once(
    cached: &mut Option<FinishedPlaySession>,
    score_db: &mut ScoreDatabase,
    network_db: &mut NetworkDatabase,
    request: FinishSessionResultOnceRequest<'_>,
    settled_at: TimeUs,
) -> Result<FinishedPlaySession> {
    finish_session_result_once_when(
        cached,
        score_db,
        network_db,
        request,
        FinishSessionReadiness::SettledAt(settled_at),
    )
}

fn finish_session_result_once_when(
    cached: &mut Option<FinishedPlaySession>,
    score_db: &mut ScoreDatabase,
    network_db: &mut NetworkDatabase,
    request: FinishSessionResultOnceRequest<'_>,
    readiness: FinishSessionReadiness,
) -> Result<FinishedPlaySession> {
    if let Some(finished) = cached.clone() {
        return Ok(finished);
    }

    let mut finished = finish_session_result_when(
        score_db,
        network_db,
        FinishSessionResultRequest {
            ir_privacy: request.ir_privacy,
            profile_paths: request.profile_paths,
            replay_config: request.replay_config,
            ir_config: request.ir_config,
            session: request.session,
            played_at: request.played_at,
            applied_arrange: request.applied_arrange,
            source_ln_profile: request.source_ln_profile,
            chart_length_ms: request.chart_length_ms,
            play_duration_ms: request.play_duration_ms,
            target_ex_score: request.effective_target.map(|target| target.ex_score),
            score_key: request.score_key,
            practice_mode: request.practice_mode,
            finish_mode: request.finish_mode,
        },
        readiness,
    )?;
    finished.set_result_target(request.target, request.effective_target);
    *cached = Some(finished.clone());
    Ok(finished)
}

pub struct FinishSessionResultOnceRequest<'a> {
    pub(crate) ir_privacy: Option<&'a crate::ir::folder_privacy::PlayIrPrivacy>,
    pub profile_paths: &'a ProfilePaths,
    pub replay_config: &'a ReplayConfig,
    pub ir_config: &'a IrConfig,
    pub session: &'a dyn FinishSessionSource,
    pub played_at: i64,
    pub applied_arrange: &'a AppliedArrange,
    pub source_ln_profile: ChartLnProfile,
    pub chart_length_ms: Option<u64>,
    pub play_duration_ms: Option<u64>,
    pub effective_target: Option<&'a crate::select_options::ResolvedTarget>,
    pub target: crate::select_options::TargetOption,
    pub score_key: ScoreKey,
    pub practice_mode: bool,
    pub finish_mode: FinishResultMode,
}

struct FinishSessionResultJob {
    ir_privacy: Option<crate::ir::folder_privacy::PlayIrPrivacy>,
    profile_paths: ProfilePaths,
    replay_config: ReplayConfig,
    ir_config: IrConfig,
    snapshot: FinishSessionSnapshot,
    played_at: i64,
    applied_arrange: AppliedArrange,
    source_ln_profile: ChartLnProfile,
    chart_length_ms: Option<u64>,
    play_duration_ms: Option<u64>,
    effective_target: Option<crate::select_options::ResolvedTarget>,
    target: crate::select_options::TargetOption,
    score_key: ScoreKey,
    practice_mode: bool,
    finish_mode: FinishResultMode,
    result_graph: ResultGraphCollector,
}

pub struct PendingFinishedPlaySession {
    receiver: Receiver<Result<FinishedPlaySession>>,
    worker: Option<JoinHandle<()>>,
    started_at: Instant,
}

impl PendingFinishedPlaySession {
    pub fn try_recv(&self) -> Result<Option<FinishedPlaySession>> {
        match self.receiver.try_recv() {
            Ok(result) => result.map(Some),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => bail!("play result save worker disconnected"),
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.started_at.elapsed()
    }

    /// アプリ終了時に保存ワーカーの副作用を完了させる。
    pub fn wait_for_completion(mut self) -> Result<()> {
        if let Some(worker) = self.worker.take() {
            worker.join().map_err(|_| anyhow::anyhow!("play result save worker panicked"))?;
        }
        match self.receiver.try_recv() {
            Ok(result) => result.map(|_| ()),
            Err(TryRecvError::Empty) => bail!("play result save worker completed without a result"),
            Err(TryRecvError::Disconnected) => bail!("play result save worker disconnected"),
        }
    }
}

// Only the Windows-only renderer recovery tests (`app/tests/renderer_recovery.rs`) use this.
#[cfg(all(test, target_os = "windows"))]
impl PendingFinishedPlaySession {
    /// A save worker that runs `job`, for tests of what keeps or waits for it.
    pub(crate) fn spawn_for_test(
        job: impl FnOnce() -> Result<FinishedPlaySession> + Send + 'static,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let worker = thread::spawn(move || {
            let _ = sender.send(job());
        });
        Self { receiver, worker: Some(worker), started_at: Instant::now() }
    }
}

/// 判定確定済みのセッションを不変スナップショット化し、結果保存を別スレッドで開始する。
pub fn spawn_settled_session_result(
    request: FinishSessionResultOnceRequest<'_>,
    settled_at: TimeUs,
    result_graph: ResultGraphCollector,
) -> Result<PendingFinishedPlaySession> {
    request.session.ensure_result_ready(Some(settled_at))?;
    let job = FinishSessionResultJob {
        ir_privacy: request.ir_privacy.cloned(),
        profile_paths: request.profile_paths.clone(),
        replay_config: request.replay_config.clone(),
        ir_config: request.ir_config.clone(),
        snapshot: request.session.capture_result(
            request.source_ln_profile,
            request.applied_arrange,
            Some(settled_at),
        )?,
        played_at: request.played_at,
        applied_arrange: request.applied_arrange.clone(),
        source_ln_profile: request.source_ln_profile,
        chart_length_ms: request.chart_length_ms,
        play_duration_ms: request.play_duration_ms,
        effective_target: request.effective_target.cloned(),
        target: request.target,
        score_key: request.score_key,
        practice_mode: request.practice_mode,
        finish_mode: request.finish_mode,
        result_graph: request.session.capture_graph(&result_graph),
    };
    let (sender, receiver) = mpsc::channel();
    let worker =
        thread::Builder::new().name("bmz-play-result-save".to_string()).spawn(move || {
            let result = finish_session_result_job(job);
            let _ = sender.send(result);
        })?;
    Ok(PendingFinishedPlaySession { receiver, worker: Some(worker), started_at: Instant::now() })
}

fn finish_session_result_job(job: FinishSessionResultJob) -> Result<FinishedPlaySession> {
    let mut score_db = ScoreDatabase::open(&job.profile_paths.score_db)?;
    let mut network_db = NetworkDatabase::open(&job.profile_paths.network_db)?;
    let mut finished = finish_session_snapshot_result(
        &mut score_db,
        &mut network_db,
        FinishSessionSnapshotResultRequest {
            ir_privacy: job.ir_privacy.as_ref(),
            profile_paths: &job.profile_paths,
            replay_config: &job.replay_config,
            ir_config: &job.ir_config,
            snapshot: &job.snapshot,
            played_at: job.played_at,
            applied_arrange: &job.applied_arrange,
            source_ln_profile: job.source_ln_profile,
            chart_length_ms: job.chart_length_ms,
            play_duration_ms: job.play_duration_ms,
            target_ex_score: job.effective_target.as_ref().map(|target| target.ex_score),
            score_key: job.score_key,
            practice_mode: job.practice_mode,
            finish_mode: job.finish_mode,
        },
    )?;
    finished.summary.graph = Arc::new(job.result_graph.snapshot_for_result_parts(
        &job.snapshot.chart,
        &job.snapshot.result_judgements,
        job.snapshot.failed_gauge.as_ref(),
    ));
    finished.set_result_target(job.target, job.effective_target.as_ref());
    Ok(finished)
}

#[derive(Debug, Clone, Copy)]
enum FinishSessionReadiness {
    Terminal,
    SettledAt(TimeUs),
}

fn ensure_storable_session(session: &GameSession, readiness: FinishSessionReadiness) -> Result<()> {
    if matches!(session.state, PlayState::Finished | PlayState::Failed) {
        return Ok(());
    }
    match readiness {
        FinishSessionReadiness::SettledAt(now)
            if session.state == PlayState::Playing
                && bmz_gameplay::session::result_is_settled(session, now) =>
        {
            Ok(())
        }
        FinishSessionReadiness::SettledAt(_) => bail!("play session result is not settled yet"),
        FinishSessionReadiness::Terminal => bail!("play session is not finished yet"),
    }
}

#[cfg(test)]
#[path = "play_finish/tests.rs"]
mod tests;
#[cfg(all(test, target_os = "windows"))]
pub(crate) use tests::session as fixture_finished_session;
