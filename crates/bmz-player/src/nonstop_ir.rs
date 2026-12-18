//! ノンストップミックスの BMS-IR 共有の、画面を持たない部分。
//!
//! - [`IrWorker`]: 通信を背景のスレッドで行い、結果を `poll` で返す（画面を止めない）。
//! - [`production_factory`]: 今の BMS-IR のログインでクライアントを作る。
//! - [`import_remote_set`]: IR のセットを、保存済みのセットとして取り込む（同じ版は1回）。
//! - [`score_submission`] / [`spawn_score_submit`]: 通しプレイの結果を送る。送る条件を満たさない
//!   プレイは送らず、送れなくてもローカルの記録には影響しない。
//!
//! 通信の中身は [`crate::ir::nonstop_mix`]、変換は `bmz_nonstop::ir_recipe`。

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use bmz_core::clear::ClearType;
use bmz_nonstop::{MixPlan, MixRecord, store};

use crate::ir::nonstop_mix::{
    ListPage, ListQuery, NonstopIrAuth, NonstopIrClient, NonstopIrError, Published, RankingEntry,
    RemoteSet, ScoreResult, ScoreSubmission, TrackScore,
};
use crate::paths::ProfilePaths;

/// 1回の問い合わせで使うクライアントを作る。呼ぶたびにログインを読み直す。
pub type ClientFactory = Arc<dyn Fn() -> Result<NonstopIrClient, NonstopIrError> + Send + Sync>;

/// 今の BMS-IR のログイン（あれば）でクライアントを作る。ログインが無くても、
/// 一覧・取得・ランキングは使える。
pub fn production_factory(profile_root: PathBuf) -> ClientFactory {
    Arc::new(move || {
        let base = crate::ir::bms_ir::BMS_IR_DEFAULT_BASE_URL;
        let mut client = NonstopIrClient::new(base)?.with_profile_root(profile_root.clone());
        let credentials = crate::ir::credentials::load_credentials(
            &profile_root,
            crate::ir::bms_ir::BMS_IR_PROVIDER,
            base,
        );
        match credentials {
            Ok(Some(saved)) => {
                if let Ok(auth) = NonstopIrAuth::new(&saved.account_id, &saved.access_token) {
                    client = client.with_auth(auth);
                }
            }
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "nonstop ir: failed to read the BMS-IR login"),
        }
        Ok(client)
    })
}

#[derive(Debug, Clone)]
pub enum IrOp {
    List(ListQuery),
    Get { id: String },
    Publish { recipe: Box<bmz_nonstop::IrRecipe>, duration_ms: i64, id: Option<String> },
    Unpublish { id: String },
    Ranking { id: String, revision: Option<u32> },
}

#[derive(Debug, Clone)]
pub enum IrReply {
    List(ListPage),
    Get(Box<RemoteSet>),
    Published(Published),
    Unpublished,
    Ranking(Vec<RankingEntry>),
}

#[derive(Debug, Clone)]
pub struct IrEvent {
    /// `IrWorker::submit` が返した番号。
    pub token: u64,
    pub result: Result<IrReply, NonstopIrError>,
}

pub async fn run_op(client: &NonstopIrClient, op: IrOp) -> Result<IrReply, NonstopIrError> {
    Ok(match op {
        IrOp::List(query) => IrReply::List(client.list(&query).await?),
        IrOp::Get { id } => IrReply::Get(Box::new(client.get(&id).await?)),
        IrOp::Publish { recipe, duration_ms, id } => {
            IrReply::Published(client.publish(&recipe, duration_ms, id.as_deref()).await?)
        }
        IrOp::Unpublish { id } => {
            client.unpublish(&id).await?;
            IrReply::Unpublished
        }
        IrOp::Ranking { id, revision } => IrReply::Ranking(client.ranking(&id, revision).await?),
    })
}

fn runtime() -> Option<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| tracing::error!(%error, "nonstop ir: failed to start the runtime"))
        .ok()
}

/// 背景で通信するワーカー。仕事は届いた順に1つずつ行う。
pub struct IrWorker {
    jobs: Sender<(u64, IrOp)>,
    events: Receiver<IrEvent>,
    next_token: u64,
}

impl IrWorker {
    pub fn spawn(factory: ClientFactory, wake: impl Fn() + Send + 'static) -> Self {
        let (jobs, job_rx) = mpsc::channel::<(u64, IrOp)>();
        let (event_tx, events) = mpsc::channel::<IrEvent>();
        std::thread::Builder::new()
            .name("nonstop-ir".into())
            .spawn(move || {
                let Some(runtime) = runtime() else { return };
                while let Ok((token, op)) = job_rx.recv() {
                    let result = match factory() {
                        Ok(client) => runtime.block_on(run_op(&client, op)),
                        Err(error) => Err(error),
                    };
                    if event_tx.send(IrEvent { token, result }).is_err() {
                        return;
                    }
                    wake();
                }
            })
            .map_err(|error| tracing::error!(%error, "nonstop ir: failed to start the worker"))
            .ok();
        Self { jobs, events, next_token: 1 }
    }

    /// 仕事を頼み、結果を見分ける番号を返す。
    pub fn submit(&mut self, op: IrOp) -> u64 {
        let token = self.next_token;
        self.next_token += 1;
        if self.jobs.send((token, op)).is_err() {
            tracing::warn!("nonstop ir: the worker is gone");
        }
        token
    }

    pub fn poll(&self) -> Vec<IrEvent> {
        self.events.try_iter().collect()
    }
}

/// 通信の失敗を利用者へ伝える文言の翻訳キー。
pub fn error_key(error: &NonstopIrError) -> &'static str {
    use NonstopIrError as E;
    match error {
        E::LoginRequired => "nonstop-ir-error-login",
        E::AuthenticationFailed => "nonstop-ir-error-auth",
        E::ClientNotAllowed => "nonstop-ir-error-update-required",
        E::NotOwner => "nonstop-ir-error-not-owner",
        E::NotFound => "nonstop-ir-error-not-found",
        E::RevisionMismatch => "nonstop-ir-error-revision",
        E::TooManySets => "nonstop-ir-error-too-many-sets",
        E::TooManyRevisions => "nonstop-ir-error-too-many-revisions",
        E::TooLarge => "nonstop-ir-error-too-large",
        E::RateLimited { .. } => "nonstop-ir-error-rate-limited",
        E::DbBusy => "nonstop-ir-error-busy",
        E::InvalidRecipe | E::InvalidScore | E::InvalidRequest | E::Unsupported => {
            "nonstop-ir-error-invalid"
        }
        E::ServerUnsupported => "nonstop-ir-error-server-unsupported",
        E::FolderDisabled => "nonstop-ir-error-folder",
        E::Transport(_) => "nonstop-ir-error-network",
        E::Server(_) | E::BadResponse(_) | E::Local(_) => "nonstop-ir-error-other",
    }
}

/// 公開できない理由の翻訳キー。
pub fn share_error_key(error: &bmz_nonstop::IrShareError) -> &'static str {
    use bmz_nonstop::IrShareError as E;
    match error {
        E::UnsupportedKeyMode(_) | E::UnsupportedMode(_) => "nonstop-ir-share-key-mode",
        E::Empty => "nonstop-ir-share-empty",
        E::TooManyTracks { .. } => "nonstop-ir-share-too-many",
        E::NoSha256 { .. } => "nonstop-ir-share-no-sha",
        E::TotalScaleOutOfRange(_) => "nonstop-ir-share-total-scale",
        E::GainOutOfRange { .. } => "nonstop-ir-share-gain",
        E::GapTooLong { .. } => "nonstop-ir-share-gap",
        E::TooManyRandoms { .. } | E::NotFinite | E::TooLarge { .. } | E::Invalid(_) => {
            "nonstop-ir-share-other"
        }
    }
}

// ---- 取り込み ----

#[derive(Debug, Clone, PartialEq)]
pub enum ImportOutcome {
    /// 新しく保存した。`missing` はライブラリに無い曲の数。
    Imported { set_id: String, missing: usize },
    /// 同じ版を取り込み済み。何もしない。
    AlreadyImported { set_id: String },
}

/// 取り込み済みか。同じ IR のセット ID・版を持つ保存済みのセットの保存名を返す。
pub fn find_imported(sets_dir: &std::path::Path, ir_id: &str, revision: u32) -> Option<String> {
    store::list_plans(sets_dir).ok()?.into_iter().find_map(|stored| {
        let plan = stored.plan.ok()?;
        let link = plan.ir.as_ref()?;
        (link.id == ir_id && link.revision == revision).then_some(plan.id)
    })
}

/// IR のセットを、保存済みのセットとして取り込む。同じ版を取り込み済みなら何もしない。
/// 持っていない曲もセットに残す（確認の一覧に出る）。
pub fn import_remote_set(
    paths: &ProfilePaths,
    library_db: &crate::storage::library_db::LibraryDatabase,
    remote: &RemoteSet,
    now_ms: i64,
) -> Result<ImportOutcome, String> {
    let sets_dir = paths.nonstop_mix_sets_dir();
    if let Some(set_id) = find_imported(&sets_dir, &remote.id, remote.revision) {
        return Ok(ImportOutcome::AlreadyImported { set_id });
    }
    let shas: Vec<String> = remote.recipe.tracks.iter().map(|t| t.sha256.clone()).collect();
    let found = crate::nonstop_editor::library::lookup(library_db, &shas);
    let existing: Vec<String> = store::list_plans(&sets_dir)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|s| s.id)
        .collect();
    let preferred: String = format!("ir-{}-r{}", sanitize_id(&remote.id), remote.revision);
    let set_id = bmz_nonstop::manage::unique_set_id(&existing, &preferred, "ir-set");
    let plan = remote
        .recipe
        .to_plan(&set_id, Some((remote.id.as_str(), remote.revision)), remote.own, now_ms, |sha| {
            found.get(sha).map(bmz_nonstop::ChartCandidate::to_track)
        })
        .map_err(|e| e.to_string())?;
    let missing = plan.tracks.iter().filter(|t| !found.contains_key(&t.sha256)).count();
    store::write_plan(&sets_dir, &plan).map_err(|e| e.to_string())?;
    Ok(ImportOutcome::Imported { set_id, missing })
}

fn sanitize_id(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(40).collect()
}

// ---- スコア送信 ----

/// スコアを送らない理由。送らなくてもプレイ・記録には影響しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSent {
    /// BMS-IR のセットではない（公開も取り込みもしていない）。
    NotLinked,
    /// 公開・取り込みの後に内容を編集した。
    ContentChanged,
    /// 最後まで遊んでいない（途中で止めた・ゲージが尽きた）。
    Incomplete,
    Autoplay,
    Replay,
    /// 編集画面の試聴・試奏。
    Trial,
    /// クリア扱いが変わるアシスト（判定幅のカスタム・AUTO SCRATCH・LN や地雷の追加など）を使った。
    /// 通常の IR 送信と同じ基準（`AssistRuntime::score_update_enabled`）。
    Assist,
    /// IR に送れない判定（DX MODE・判定プラグイン）。通常の IR 送信と同じ基準
    /// （`JudgeId::ir_eligible`）。
    JudgeNotEligible,
    /// 結果の内訳が合わない（送らない）。
    Inconsistent,
}

fn gauge_id(name: &str) -> u8 {
    match name {
        "AssistEasy" => 0,
        "Easy" => 1,
        "Normal" => 2,
        "Hard" => 3,
        "ExHard" => 4,
        "Hazard" => 5,
        "Class" => 6,
        "ExClass" => 7,
        "ExHardClass" => 8,
        _ => 2,
    }
}

/// プレイの事実（送るかどうかの判断に使う）。
#[derive(Debug, Clone, Copy)]
pub struct PlayFacts {
    /// 最後まで遊んだ。
    pub completed: bool,
    pub autoplay: bool,
    pub replay: bool,
    /// アシストを使っていない（`AssistRuntime::score_update_enabled`）。通常の IR 送信と同じ基準。
    pub assist_allows_score: bool,
    /// 判定が IR に送れるもの（`JudgeId::ir_eligible`）。通常の IR 送信と同じ基準。
    pub judge_ir_eligible: bool,
}

/// 通しプレイの結果から、送るスコアを作る。送れないときは理由を返す。
pub fn score_submission(
    plan: &MixPlan,
    record: &MixRecord,
    facts: PlayFacts,
) -> Result<ScoreSubmission, NotSent> {
    let PlayFacts { completed, autoplay, replay, assist_allows_score, judge_ir_eligible } = facts;
    let link = plan.ir.as_ref().ok_or(NotSent::NotLinked)?;
    if bmz_nonstop::trial::is_trial(plan) {
        return Err(NotSent::Trial);
    }
    if autoplay {
        return Err(NotSent::Autoplay);
    }
    if replay {
        return Err(NotSent::Replay);
    }
    if !assist_allows_score {
        return Err(NotSent::Assist);
    }
    if !judge_ir_eligible {
        return Err(NotSent::JudgeNotEligible);
    }
    if !completed {
        return Err(NotSent::Incomplete);
    }
    if !plan.ir_link_matches_content() {
        return Err(NotSent::ContentChanged);
    }
    let notes = record.max_ex_score / 2;
    let track_notes: u32 = record.tracks.iter().map(|t| t.notes).sum();
    let track_ex: u32 = record.tracks.iter().map(|t| t.ex_score()).sum();
    if notes == 0
        || record.tracks.len() != plan.tracks.len()
        || track_notes != notes
        || track_ex != record.ex_score
        || record.ex_score > record.max_ex_score
    {
        return Err(NotSent::Inconsistent);
    }
    let clear = ClearType::from_label(&record.clear).map_or(record.clear_rank.min(10), |c| c as u8);
    let tracks = plan
        .tracks
        .iter()
        .zip(&record.tracks)
        .map(|(track, tally)| TrackScore {
            sha256: track.sha256.clone(),
            notes: tally.notes,
            judges: [tally.pgreat, tally.great, tally.good, tally.bad, tally.poor, 0],
            unreached: 0,
        })
        .collect();
    Ok(ScoreSubmission {
        id: link.id.clone(),
        revision: link.revision,
        identity: link.identity.clone(),
        notes,
        ex_score: record.ex_score,
        clear,
        gauge: gauge_id(&record.gauge),
        bad_poor: record.total.bad + record.total.poor,
        max_combo: record.max_combo,
        tracks,
    })
}

/// スコア送信の状況。リザルトが読む。
#[derive(Debug, Clone, PartialEq)]
pub enum ScoreSendStatus {
    /// 送らない（理由は [`NotSent`]）。
    NotSent(NotSent),
    Pending,
    Sent {
        result: ScoreResult,
        ranking: Vec<RankingEntry>,
    },
    Failed(NonstopIrError),
}

/// 送信の結果を受ける入れ物。送るスレッドが書き、リザルトの画面が読む。
#[derive(Debug)]
pub struct ScoreCell(Mutex<ScoreSendStatus>);

impl ScoreCell {
    pub fn new(status: ScoreSendStatus) -> Arc<Self> {
        Arc::new(Self(Mutex::new(status)))
    }

    pub fn get(&self) -> ScoreSendStatus {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, status: ScoreSendStatus) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = status;
    }
}

/// スコアを背景のスレッドで送り、順位とランキングを受ける。失敗しても `Failed` になるだけで、
/// プレイ・ローカルの記録には影響しない。`client_not_allowed` などは再試行しない。
pub fn spawn_score_submit(
    factory: ClientFactory,
    submission: ScoreSubmission,
    wake: impl Fn() + Send + 'static,
) -> Arc<ScoreCell> {
    let cell = ScoreCell::new(ScoreSendStatus::Pending);
    let shared = Arc::clone(&cell);
    let spawned = std::thread::Builder::new().name("nonstop-ir-score".into()).spawn(move || {
        let status = match runtime() {
            None => ScoreSendStatus::Failed(NonstopIrError::Local("no runtime".into())),
            Some(runtime) => runtime.block_on(async {
                let client = match factory() {
                    Ok(client) => client,
                    Err(error) => return ScoreSendStatus::Failed(error),
                };
                match client.submit_score(&submission).await {
                    Ok(result) => {
                        // ランキングが取れなくても、送れたことは変わらない。
                        let ranking = client
                            .ranking(&submission.id, Some(submission.revision))
                            .await
                            .unwrap_or_default();
                        ScoreSendStatus::Sent { result, ranking }
                    }
                    Err(error) => ScoreSendStatus::Failed(error),
                }
            }),
        };
        shared.set(status);
        wake();
    });
    if let Err(error) = spawned {
        tracing::error!(%error, "nonstop ir: failed to start the score sender");
        cell.set(ScoreSendStatus::Failed(NonstopIrError::Local("thread".into())));
    }
    cell
}

#[cfg(test)]
mod tests;
