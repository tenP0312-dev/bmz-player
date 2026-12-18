//! 編集画面の状態。egui を持たず、画面の操作とアプリの応答をここで受ける。
//!
//! 画面（`ui::nonstop_editor`）は毎フレーム、この状態を読んで描き、操作を `edit` などのメソッドで
//! 返す。ファイル・ライブラリ・ワーカーに関わる仕事は [`Request`] として溜め、アプリ側
//! （`app::nonstop_editor`）が実行して結果を `on_*` で返す。
//! 解析・検索は世代つきで、古い結果は捨てる。

use std::collections::HashMap;
use std::sync::Arc;

use bmz_core::lane::KeyMode;
use bmz_nonstop::ShiftDirection;
use bmz_nonstop::draft::{AutosaveClock, needs_recovery};
use bmz_nonstop::review::Focus;
use bmz_nonstop::{
    ChartCandidate, ChartOverview, EditError, MissingSong, MixEditor, MixPlan, Recipe, RecipeError,
    Review,
};

use super::analysis::{AnalysisResult, TrackAnalysis};
use super::auto::{self, AutoMessage, AutoResult, AutoState};
use super::generate::{AutoScope, AutoSettings, JobKind, JobResult, Output};
use super::ir::{BrowseRow, IrNotice, IrRequest, IrUi};

/// 操作が止まってから解析を頼むまでの待ち（秒）。
pub const ANALYSIS_DEBOUNCE_S: f64 = 0.3;
/// 下書きを書くまでの静かな時間と、その上限（ms）。
pub const AUTOSAVE_QUIET_MS: u64 = 2_000;
pub const AUTOSAVE_MAX_WAIT_MS: u64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    List,
    Edit,
    /// BMS-IR のセットを探して取り込む。
    Browse,
}

/// 右の詳細に出す項目。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    Settings,
    Track(usize),
    Join(usize),
    /// 確認が必要な点の一覧。
    Review,
    /// おまかせ生成のページ。
    Auto,
}

/// 保存済みセット・下書きの一覧の1行。
#[derive(Debug, Clone, PartialEq)]
pub struct SetRow {
    pub id: String,
    pub name: String,
    pub songs: usize,
    pub updated_at: i64,
    /// 読めない・壊れているときの理由（開発者向けの英語）。
    pub unreadable: Option<String>,
    /// 保存したセットがある（`false` なら下書きだけ）。
    pub saved: bool,
    /// 保存した内容と違う下書きがある。
    pub has_draft: bool,
}

/// アプリへの要求。
#[derive(Debug, Clone)]
pub enum Request {
    RefreshList,
    Open {
        id: String,
    },
    Save {
        plan: MixPlan,
    },
    Delete {
        id: String,
    },
    Duplicate {
        id: String,
        name: String,
    },
    WriteDraft {
        plan: MixPlan,
    },
    DeleteDraft {
        id: String,
    },
    Search {
        query: String,
        generation: u64,
    },
    FindAlternates {
        sha256: String,
    },
    Analyze {
        generation: u64,
        plan: MixPlan,
    },
    ResolveRecipe {
        recipe: Recipe,
    },
    /// おまかせ生成のワーカーへの仕事（数える・生成・全曲を別の差分に）。
    AutoJob {
        generation: u64,
        kind: JobKind,
        base: MixPlan,
        settings: AutoSettings,
        seed: u64,
        recent: Vec<String>,
    },
    /// 動いている生成を止める。
    CancelAuto,
    /// BMS-IR への問い合わせ・取り込み。
    Ir(IrRequest),
    /// 切り出したセットを、通しプレイと同じ経路で始める（記録は保存しない）。
    StartTrial {
        plan: MixPlan,
        autoplay: bool,
    },
}

/// 「おまかせで作る」（モード選択から、条件を聞かずに作って保存する）の進み具合。
/// 編集画面を開いたまま、条件は今の設定（初めてなら既定）のまま、案を作る → 適用 → 保存と進める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuickCreate {
    /// 案を頼む前。ワーカーが空くのを待つ。
    Generate { seed: u64 },
    /// 案を待っている。
    Waiting,
    /// 保存を頼んだ。
    Saving,
}

/// 試聴・試奏の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrialKind {
    /// つなぎの前後だけ。`autoplay` が真なら試聴（オート）、偽なら試奏（叩く）。
    Join { join: usize, autoplay: bool },
    /// 曲 `n` から最後まで叩く。
    FromSong(usize),
}

/// 画面に出す短い結果。文言は画面側が作る。
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Saved,
    Deleted,
    Duplicated,
    RecipeCopied,
    RecipeImported {
        missing: usize,
    },
    DraftRestored,
    /// 操作が断られた。
    Rejected(EditError),
    RecipeRejected(RecipeError),
    /// ファイル・ライブラリの失敗（開発者向けの英語）。
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirm {
    /// 未保存の変更を持ったまま閉じる。
    Close,
    Delete(String),
}

/// 保存した内容と違う下書きが見つかったときの選択。
#[derive(Debug, Clone)]
pub struct DraftOffer {
    pub draft: MixPlan,
    pub saved: MixPlan,
}

/// 解析の結果のうち、画面が使うもの（曲の `sha256` で引く）。
#[derive(Debug, Clone)]
struct Applied {
    hash: String,
    tracks: HashMap<String, TrackAnalysis>,
    review: Review,
}

#[derive(Debug, Default)]
struct Analysis {
    generation: u64,
    /// いま見えているセットの内容の識別と、それが最後に変わった時刻。
    seen_hash: Option<String>,
    seen_at: f64,
    /// 最後に解析を頼んだ内容と、その世代。
    requested_hash: Option<String>,
    inflight: Option<(u64, String)>,
    applied: Option<Applied>,
}

#[derive(Debug, Default)]
struct SearchState {
    generation: u64,
    results: Vec<ChartCandidate>,
    pending: bool,
}

pub struct NonstopEditorSession {
    page: Page,
    rows: Vec<SetRow>,
    list_requested: bool,
    editor: Option<MixEditor>,
    /// 編集中のセットが保存済みか（保存したファイルがあるか）。
    saved_on_disk: bool,
    selection: Selection,
    snap: bool,
    status: Option<Status>,
    confirm: Option<Confirm>,
    draft_offer: Option<DraftOffer>,
    draft_written: bool,
    close_after_save: bool,
    import_report: Vec<MissingSong>,
    /// 貼り付けたレシピの文章を入れる窓（開いている間は `Some`）。
    recipe_dialog: Option<String>,
    search_query: String,
    search: SearchState,
    alternates_for: Option<String>,
    alternates: Vec<ChartCandidate>,
    analysis: Analysis,
    auto: AutoState,
    ir: IrUi,
    autosave: AutosaveClock,
    outbox: Vec<Request>,
    quick: Option<QuickCreate>,
    /// 「おまかせで作る」の時刻（保存・適用に使う）。
    quick_now_ms: i64,
    /// 「おまかせで作る」で保存できたセットの保存名。アプリが受け取るまで持つ。
    quick_saved: Option<String>,
}

impl Default for NonstopEditorSession {
    fn default() -> Self {
        Self::new()
    }
}

impl NonstopEditorSession {
    pub fn new() -> Self {
        Self {
            page: Page::List,
            rows: Vec::new(),
            list_requested: false,
            editor: None,
            saved_on_disk: false,
            selection: Selection::Settings,
            snap: true,
            status: None,
            confirm: None,
            draft_offer: None,
            draft_written: false,
            close_after_save: false,
            import_report: Vec::new(),
            recipe_dialog: None,
            search_query: String::new(),
            search: SearchState::default(),
            alternates_for: None,
            alternates: Vec::new(),
            analysis: Analysis::default(),
            auto: AutoState::default(),
            ir: IrUi::default(),
            autosave: AutosaveClock::new(AUTOSAVE_QUIET_MS, AUTOSAVE_MAX_WAIT_MS),
            outbox: Vec::new(),
            quick: None,
            quick_now_ms: 0,
            quick_saved: None,
        }
    }

    // ---- 読み出し ----

    pub fn page(&self) -> Page {
        self.page
    }

    pub fn rows(&self) -> &[SetRow] {
        &self.rows
    }

    pub fn editor(&self) -> Option<&MixEditor> {
        self.editor.as_ref()
    }

    pub fn plan(&self) -> Option<&MixPlan> {
        self.editor.as_ref().map(MixEditor::plan)
    }

    pub fn selection(&self) -> Selection {
        self.selection
    }

    pub fn snap(&self) -> bool {
        self.snap
    }

    pub fn set_snap(&mut self, snap: bool) {
        self.snap = snap;
    }

    pub fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }

    pub fn clear_status(&mut self) {
        self.status = None;
    }

    pub fn set_status(&mut self, status: Status) {
        self.status = Some(status);
    }

    pub fn confirm(&self) -> Option<&Confirm> {
        self.confirm.as_ref()
    }

    pub fn cancel_confirm(&mut self) {
        self.confirm = None;
    }

    pub fn request_delete(&mut self, id: &str) {
        self.confirm = Some(Confirm::Delete(id.to_string()));
    }

    pub fn draft_offer(&self) -> Option<&DraftOffer> {
        self.draft_offer.as_ref()
    }

    pub fn import_report(&self) -> &[MissingSong] {
        &self.import_report
    }

    pub fn dismiss_import_report(&mut self) {
        self.import_report.clear();
    }

    pub fn search_query_mut(&mut self) -> &mut String {
        &mut self.search_query
    }

    pub fn search_results(&self) -> &[ChartCandidate] {
        &self.search.results
    }

    pub fn search_pending(&self) -> bool {
        self.search.pending
    }

    pub fn alternates(&self) -> &[ChartCandidate] {
        &self.alternates
    }

    pub fn is_dirty(&self) -> bool {
        self.editor.as_ref().is_some_and(MixEditor::is_dirty)
    }

    pub fn can_undo(&self) -> bool {
        self.editor.as_ref().is_some_and(MixEditor::can_undo)
    }

    pub fn can_redo(&self) -> bool {
        self.editor.as_ref().is_some_and(MixEditor::can_redo)
    }

    pub fn saved_on_disk(&self) -> bool {
        self.saved_on_disk
    }

    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.outbox)
    }

    /// 一覧をまだ頼んでいなければ頼む（ページを開いたとき）。
    pub fn ensure_list(&mut self) {
        if !self.list_requested {
            self.list_requested = true;
            self.outbox.push(Request::RefreshList);
        }
    }

    pub fn refresh_list(&mut self) {
        self.list_requested = true;
        self.outbox.push(Request::RefreshList);
    }

    pub fn set_rows(&mut self, rows: Vec<SetRow>) {
        self.rows = rows;
    }

    fn existing_ids(&self) -> Vec<String> {
        self.rows.iter().map(|row| row.id.clone()).collect()
    }

    // ---- BMS-IR ----

    pub fn ir(&self) -> &IrUi {
        &self.ir
    }

    pub fn ir_mut(&mut self) -> &mut IrUi {
        &mut self.ir
    }

    /// 「IR で探す」を開く。初めてなら新着の一覧を頼む。
    pub fn open_browse(&mut self) {
        self.page = Page::Browse;
        self.status = None;
        if self.ir.needs_first_load() {
            let request = self.ir.begin_browse(0);
            self.outbox.push(Request::Ir(request));
        }
    }

    pub fn close_browse(&mut self) {
        self.page = Page::List;
        self.ir.clear_notice();
    }

    /// 検索・並べ替え・ページ送り。`page` は 0 始まり。
    pub fn ir_browse(&mut self, page: u32) {
        let request = self.ir.begin_browse(page);
        self.outbox.push(Request::Ir(request));
    }

    pub fn ir_import(&mut self, id: &str) {
        if let Some(request) = self.ir.begin_import(id) {
            self.outbox.push(Request::Ir(request));
        }
    }

    /// 開いているセットを BMS-IR へ公開する（自分のセットなら新しい版）。
    /// 保存していない変更があるときは、先に保存するよう促して送らない。
    pub fn ir_publish(&mut self) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        if editor.is_dirty() || !self.saved_on_disk {
            self.ir.set_notice(IrNotice::SaveFirst);
            return;
        }
        let plan = editor.plan().clone();
        let duration = plan.layout(&self.chart_ends()).total_ms();
        match self.ir.begin_publish(&plan, duration) {
            Ok(request) => self.outbox.push(Request::Ir(request)),
            Err(notice) => self.ir.set_notice(notice),
        }
    }

    pub fn ir_unpublish(&mut self) {
        let Some(link) = self.plan().and_then(|p| p.ir.clone()).filter(|l| l.own) else {
            return;
        };
        if let Some(request) = self.ir.begin_unpublish(&link.id) {
            self.outbox.push(Request::Ir(request));
        }
    }

    pub fn on_ir_listed(&mut self, generation: u64, total: u64, rows: Vec<BrowseRow>) {
        self.ir.on_listed(generation, total, rows);
    }

    pub fn on_ir_failed(&mut self, error: crate::ir::nonstop_mix::NonstopIrError) {
        self.ir.on_failed(error);
    }

    pub fn on_ir_imported(
        &mut self,
        outcome: &crate::nonstop_ir::ImportOutcome,
        ir_id: &str,
        revision: u32,
    ) {
        self.ir.on_imported(outcome);
        self.ir.mark_imported(ir_id, revision);
        self.refresh_list();
    }

    /// 公開できた。結び付きをセットへ入れて保存する（保存した内容と同じなので「未保存」にはならない）。
    pub fn on_ir_published(
        &mut self,
        published: &crate::ir::nonstop_mix::Published,
        identity: String,
        now_ms: i64,
    ) {
        let link = self.ir.on_published(published, identity);
        if let Some(editor) = self.editor.as_mut() {
            editor.set_ir_link(Some(link));
            editor.stamp(now_ms);
            self.outbox.push(Request::Save { plan: editor.plan().clone() });
        }
    }

    /// 公開をやめた。セットは BMS-IR との結び付きを外して残す。
    pub fn on_ir_unpublished(&mut self, now_ms: i64) {
        self.ir.on_unpublished();
        if let Some(editor) = self.editor.as_mut() {
            editor.set_ir_link(None);
            editor.stamp(now_ms);
            self.outbox.push(Request::Save { plan: editor.plan().clone() });
        }
    }

    // ---- 解析の結果 ----

    /// 解析の結果が、いまのセットの内容と合っているか。
    fn applied_is_current(&self) -> bool {
        match (&self.analysis.applied, self.current_hash()) {
            (Some(applied), Some(hash)) => applied.hash == hash,
            _ => false,
        }
    }

    /// 確認の一覧（古いものを含む）。まだ解析していなければ `None`。
    pub fn review(&self) -> Option<&Review> {
        self.analysis.applied.as_ref().map(|a| &a.review)
    }

    /// 通しプレイ・試奏を始めてよいか。いまの内容を確かめ終えていて、エラーが無いこと。
    pub fn can_start(&self) -> bool {
        self.applied_is_current() && self.review().is_some_and(Review::can_start)
    }

    /// 解析を待っている（結果が古い、または無い）。
    pub fn analyzing(&self) -> bool {
        self.editor.is_some() && !self.applied_is_current()
    }

    pub fn track_analysis(&self, track: usize) -> Option<&TrackAnalysis> {
        let sha = &self.plan()?.tracks.get(track)?.sha256;
        self.analysis.applied.as_ref()?.tracks.get(&sha.to_ascii_lowercase())
    }

    pub fn overview(&self, track: usize) -> Option<&Arc<ChartOverview>> {
        self.track_analysis(track)?.overview()
    }

    /// つなぎ `join` で交代位置に選べない範囲（次の曲の頭から数えた ms）。
    /// 前後の曲の概観が揃っていないときは空。
    pub fn handoff_blocked(&self, join: usize) -> Vec<(i64, i64)> {
        let Some(plan) = self.plan() else {
            return Vec::new();
        };
        let (Some(prev), Some(next)) = (self.overview(join), self.overview(join + 1)) else {
            return Vec::new();
        };
        let layout = plan.layout(&self.chart_ends());
        bmz_nonstop::overview::handoff_blocked(plan, &layout, join, prev, next)
    }

    /// 曲ごとの譜面の最後の時刻（合成と同じ、最後の音の1ms後）。
    pub fn chart_ends(&self) -> Vec<i64> {
        let count = self.plan().map_or(0, |p| p.tracks.len());
        (0..count).map(|i| self.overview(i).map_or(0, |o| o.length_ms + 1)).collect()
    }

    fn current_hash(&self) -> Option<String> {
        let plan = self.plan()?;
        // 譜面の中身に関わる項目だけ。名前や説明の変更では解析し直さない
        Some(format!("{}|{}", plan.identity_hash(), plan.no_bga))
    }

    pub fn on_analysis(&mut self, result: AnalysisResult) {
        let Some((generation, hash)) = self.analysis.inflight.clone() else {
            return;
        };
        if result.generation != generation {
            return;
        }
        let Some(plan) = self.plan() else {
            return;
        };
        let mut tracks = HashMap::new();
        for (track, analysis) in plan_tracks_zip(plan, &result.tracks) {
            tracks.insert(track.to_ascii_lowercase(), analysis.clone());
        }
        self.analysis.inflight = None;
        self.analysis.applied = Some(Applied { hash, tracks, review: result.review });
    }

    // ---- 毎フレーム ----

    /// 毎フレーム呼ぶ。解析と下書きの要求を、必要なときに出す。
    pub fn tick(&mut self, now_s: f64) {
        let Some(hash) = self.current_hash() else {
            return;
        };
        if self.analysis.seen_hash.as_deref() != Some(&hash) {
            self.analysis.seen_hash = Some(hash.clone());
            self.analysis.seen_at = now_s;
        }
        let up_to_date = self.analysis.requested_hash.as_deref() == Some(&hash);
        if !up_to_date && now_s - self.analysis.seen_at >= ANALYSIS_DEBOUNCE_S {
            self.analysis.generation += 1;
            let generation = self.analysis.generation;
            self.analysis.requested_hash = Some(hash.clone());
            self.analysis.inflight = Some((generation, hash));
            if let Some(plan) = self.plan().cloned() {
                self.outbox.push(Request::Analyze { generation, plan });
            }
        }
        self.tick_auto(now_s);
        self.tick_quick(now_s);
        let now_ms = (now_s.max(0.0) * 1000.0) as u64;
        if self.autosave.due(now_ms) {
            self.autosave.written();
            if let Some(editor) = &self.editor {
                if editor.is_dirty() {
                    self.draft_written = true;
                    self.outbox.push(Request::WriteDraft { plan: editor.plan().clone() });
                } else if self.draft_written {
                    self.draft_written = false;
                    self.outbox.push(Request::DeleteDraft { id: editor.plan().id.clone() });
                }
            }
        }
    }

    /// 画面を一定間隔で更新し続ける必要があるか（解析・下書き・検索の待ち）。
    pub fn needs_repaint(&self) -> bool {
        self.quick.is_some()
            || self.ir.is_busy()
            || self.analyzing()
            || self.autosave.is_pending()
            || self.search.pending
            || self.auto.busy()
            || self.auto.counting()
    }

    // ---- おまかせで作る（モード選択から） ----

    /// 空のセットを作り、条件は今の設定のまま「全部おまかせ」で案を作って保存する流れを始める。
    /// 画面は編集画面のおまかせ生成のページで、進み具合・失敗の理由はそこに出る。
    /// 失敗したとき（曲が足りないなど）は、そのまま編集画面に留まる。
    pub fn begin_quick_create(&mut self, name: &str, now_ms: i64, seed: u64) {
        self.new_set(name, now_ms);
        self.auto.settings.scope = AutoScope::Everything;
        self.auto.message = None;
        self.auto.result = None;
        self.selection = Selection::Auto;
        self.quick = Some(QuickCreate::Generate { seed });
        self.quick_now_ms = now_ms;
        self.quick_saved = None;
    }

    /// 「おまかせで作る」の途中か。
    pub fn quick_active(&self) -> bool {
        self.quick.is_some()
    }

    /// 「おまかせで作る」で保存できたセットの保存名を、一度だけ返す。
    pub fn take_quick_saved(&mut self) -> Option<String> {
        self.quick_saved.take()
    }

    fn tick_quick(&mut self, now_s: f64) {
        match self.quick {
            Some(QuickCreate::Generate { seed }) => {
                if self.auto.busy() {
                    return;
                }
                self.quick =
                    if self.auto_generate(seed) { Some(QuickCreate::Waiting) } else { None };
            }
            Some(QuickCreate::Waiting) => {
                if self.auto.result.is_some() {
                    let now_ms = self.quick_now_ms;
                    if self.auto_apply(now_s, now_ms) {
                        self.save(now_ms);
                        self.quick = Some(QuickCreate::Saving);
                    } else {
                        self.quick = None;
                    }
                } else if !self.auto.generating() {
                    // 失敗した・止められた。理由は `auto.message` にある。
                    self.quick = None;
                }
            }
            Some(QuickCreate::Saving) | None => {}
        }
    }

    // ---- 開く・閉じる ----

    /// モード選択から編集画面を開く前に、前の編集の状態を片づける。
    /// 未保存の変更は下書きに残し（一覧から続きを開ける）、IR の一覧のページは閉じる。
    pub fn prepare_for_scene(&mut self) {
        self.leave_keeping_draft();
        self.page = Page::List;
        self.status = None;
    }

    /// 編集をやめて一覧へ戻る。未保存の変更は、確認なしで下書きに書いて残す
    /// （保存したセットは書き換えない。次に開くと「下書きから続ける」を出す）。
    pub fn leave_keeping_draft(&mut self) {
        self.auto_cancel();
        self.quick = None;
        self.quick_saved = None;
        if let Some(editor) = &self.editor
            && editor.is_dirty()
        {
            self.outbox.push(Request::WriteDraft { plan: editor.plan().clone() });
        }
        self.editor = None;
        self.draft_offer = None;
        self.draft_written = false;
        self.close_after_save = false;
        self.confirm = None;
        self.page = Page::List;
        self.analysis = Analysis::default();
        self.auto.result = None;
        self.refresh_list();
    }

    /// 新しいセットを作って開く。
    pub fn new_set(&mut self, name: &str, now_ms: i64) {
        let id = bmz_nonstop::manage::unique_set_id(&self.existing_ids(), "mix", "mix");
        let mut plan = MixPlan::new(id, KeyMode::K7);
        plan.name = name.to_string();
        plan.created_at = now_ms;
        plan.updated_at = now_ms;
        self.begin(MixEditor::new(plan), false);
    }

    fn begin(&mut self, editor: MixEditor, saved_on_disk: bool) {
        self.editor = Some(editor);
        self.saved_on_disk = saved_on_disk;
        self.page = Page::Edit;
        self.selection = Selection::Settings;
        self.status = None;
        self.confirm = None;
        self.draft_written = false;
        self.close_after_save = false;
        self.import_report.clear();
        self.recipe_dialog = None;
        self.analysis = Analysis::default();
        self.autosave = AutosaveClock::new(AUTOSAVE_QUIET_MS, AUTOSAVE_MAX_WAIT_MS);
        self.search = SearchState::default();
        self.search_query.clear();
        self.alternates_for = None;
        self.alternates.clear();
    }

    pub fn open(&mut self, id: &str) {
        self.outbox.push(Request::Open { id: id.to_string() });
    }

    /// 開く要求の応答。保存済みのセットと下書きのどちらか、または両方。
    pub fn on_opened(&mut self, saved: Option<MixPlan>, draft: Option<MixPlan>) {
        match (saved, draft) {
            (Some(saved), Some(draft)) if needs_recovery(Some(&saved), &draft) => {
                self.begin(MixEditor::new(saved.clone()), true);
                self.draft_offer = Some(DraftOffer { draft, saved });
            }
            (Some(saved), draft) => {
                if let Some(stale) = draft {
                    // 保存した内容と同じ下書きは要らない
                    self.outbox.push(Request::DeleteDraft { id: stale.id });
                }
                self.begin(MixEditor::new(saved), true);
            }
            (None, Some(draft)) => {
                // 一度も保存していない下書き。保存済みの内容は空として比べる
                let empty = MixPlan::new(draft.id.clone(), draft.key_mode);
                self.begin(MixEditor::from_draft(draft, empty), false);
                self.draft_written = true;
            }
            (None, None) => {}
        }
    }

    pub fn accept_draft(&mut self) {
        let Some(offer) = self.draft_offer.take() else {
            return;
        };
        self.editor = Some(MixEditor::from_draft(offer.draft, offer.saved));
        self.draft_written = true;
        self.status = Some(Status::DraftRestored);
    }

    pub fn discard_draft(&mut self) {
        if let Some(offer) = self.draft_offer.take() {
            self.outbox.push(Request::DeleteDraft { id: offer.draft.id });
        }
    }

    /// 編集を閉じる。未保存の変更があれば確認を出す。
    pub fn request_close(&mut self) {
        if self.is_dirty() {
            self.confirm = Some(Confirm::Close);
        } else {
            self.close_now();
        }
    }

    /// 変更を捨てて閉じる。
    pub fn discard_and_close(&mut self) {
        self.close_now();
    }

    /// 保存して閉じる。
    pub fn save_and_close(&mut self, now_ms: i64) {
        self.close_after_save = true;
        self.confirm = None;
        self.save(now_ms);
    }

    fn close_now(&mut self) {
        if let Some(editor) = &self.editor
            && (self.draft_written || self.draft_offer.is_some())
        {
            self.outbox.push(Request::DeleteDraft { id: editor.plan().id.clone() });
        }
        self.editor = None;
        self.draft_offer = None;
        self.draft_written = false;
        self.close_after_save = false;
        self.confirm = None;
        self.page = Page::List;
        self.analysis = Analysis::default();
        self.refresh_list();
    }

    // ---- 保存・削除・複製 ----

    pub fn save(&mut self, now_ms: i64) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        editor.stamp(now_ms);
        self.outbox.push(Request::Save { plan: editor.plan().clone() });
    }

    pub fn on_saved(&mut self) {
        if let Some(editor) = self.editor.as_mut() {
            editor.mark_saved();
            self.saved_on_disk = true;
            self.draft_written = false;
            self.autosave.written();
            self.outbox.push(Request::DeleteDraft { id: editor.plan().id.clone() });
        }
        self.status = Some(Status::Saved);
        if self.quick == Some(QuickCreate::Saving) {
            self.quick = None;
            self.quick_saved = self.plan().map(|plan| plan.id.clone());
        }
        if self.close_after_save {
            self.close_now();
        } else {
            self.refresh_list();
        }
    }

    pub fn on_failed(&mut self, message: String) {
        self.close_after_save = false;
        self.quick = None;
        self.status = Some(Status::Failed(message));
    }

    pub fn confirm_delete(&mut self) {
        if let Some(Confirm::Delete(id)) = self.confirm.take() {
            self.outbox.push(Request::Delete { id });
        }
    }

    pub fn on_deleted(&mut self) {
        self.status = Some(Status::Deleted);
        self.refresh_list();
    }

    pub fn duplicate(&mut self, id: &str, name: &str) {
        self.outbox.push(Request::Duplicate { id: id.to_string(), name: name.to_string() });
    }

    pub fn on_duplicated(&mut self) {
        self.status = Some(Status::Duplicated);
        self.refresh_list();
    }

    // ---- 編集 ----

    /// 編集操作を1つ実行する。反映されたら `true`。断られたときは理由を状態に残す。
    pub fn edit(
        &mut self,
        now_s: f64,
        operation: impl FnOnce(&mut MixEditor) -> Result<bool, EditError>,
    ) -> bool {
        let Some(editor) = self.editor.as_mut() else {
            return false;
        };
        match operation(editor) {
            Ok(true) => {
                self.status = None;
                self.after_change(now_s);
                true
            }
            Ok(false) => false,
            Err(error) => {
                self.status = Some(Status::Rejected(error));
                false
            }
        }
    }

    fn after_change(&mut self, now_s: f64) {
        self.autosave.note_edit((now_s.max(0.0) * 1000.0) as u64);
        self.repair_selection();
    }

    /// ドラッグの終わり。次の操作を直前の操作とまとめない。
    pub fn break_merge(&mut self) {
        if let Some(editor) = self.editor.as_mut() {
            editor.break_merge();
        }
    }

    pub fn undo(&mut self, now_s: f64) {
        if self.editor.as_mut().is_some_and(MixEditor::undo) {
            self.after_change(now_s);
        }
    }

    pub fn redo(&mut self, now_s: f64) {
        if self.editor.as_mut().is_some_and(MixEditor::redo) {
            self.after_change(now_s);
        }
    }

    fn repair_selection(&mut self) {
        let (tracks, joins) =
            self.plan().map_or((0, 0), |p| (p.tracks.len(), p.tracks.len().saturating_sub(1)));
        self.selection = match self.selection {
            Selection::Track(i) if i >= tracks => {
                tracks.checked_sub(1).map_or(Selection::Settings, Selection::Track)
            }
            Selection::Join(j) if j >= joins => {
                joins.checked_sub(1).map_or(Selection::Settings, Selection::Join)
            }
            other => other,
        };
    }

    pub fn select(&mut self, selection: Selection) {
        self.selection = selection;
        self.repair_selection();
    }

    pub fn select_focus(&mut self, focus: Focus) {
        self.select(match focus {
            Focus::Set => Selection::Settings,
            Focus::Track(i) => Selection::Track(i),
            Focus::Join(j) => Selection::Join(j),
        });
    }

    /// 曲を最後へ足して選ぶ。
    pub fn add_track(&mut self, now_s: f64, candidate: &ChartCandidate) -> bool {
        let added =
            self.edit(now_s, |e| e.add_track(candidate.to_track(), candidate.key_mode, None));
        if added && let Some(count) = self.plan().map(|p| p.tracks.len()) {
            self.selection = Selection::Track(count - 1);
        }
        added
    }

    /// 曲 `track` を上（`-1`）か下（`1`）へ動かす。選択も付いていく。
    pub fn move_track(&mut self, now_s: f64, track: usize, delta: isize) -> bool {
        let Some(to) = track.checked_add_signed(delta) else {
            return false;
        };
        let moved = self.edit(now_s, |e| e.move_track(track, to));
        if moved {
            self.selection = Selection::Track(to);
        }
        moved
    }

    pub fn remove_track(&mut self, now_s: f64, track: usize) -> bool {
        self.edit(now_s, |e| e.remove_track(track))
    }

    pub fn replace_chart(&mut self, now_s: f64, track: usize, candidate: &ChartCandidate) -> bool {
        let replaced =
            self.edit(now_s, |e| e.replace_chart(track, candidate.to_track(), candidate.key_mode));
        if replaced {
            self.alternates_for = None;
        }
        replaced
    }

    // ---- 検索・差分 ----

    pub fn search(&mut self) {
        let query = self.search_query.trim().to_string();
        self.search.generation += 1;
        if query.is_empty() {
            self.search.results.clear();
            self.search.pending = false;
            return;
        }
        self.search.pending = true;
        self.outbox.push(Request::Search { query, generation: self.search.generation });
    }

    pub fn on_search_results(&mut self, generation: u64, results: Vec<ChartCandidate>) {
        if generation == self.search.generation {
            self.search.results = results;
            self.search.pending = false;
        }
    }

    /// 選んでいる曲の差分の候補を、まだ頼んでいなければ頼む。
    pub fn want_alternates(&mut self) {
        let Selection::Track(track) = self.selection else {
            return;
        };
        let Some(sha) = self.plan().and_then(|p| p.tracks.get(track)).map(|t| t.sha256.clone())
        else {
            return;
        };
        if self.alternates_for.as_deref() != Some(&sha) {
            self.alternates_for = Some(sha.clone());
            self.alternates.clear();
            self.outbox.push(Request::FindAlternates { sha256: sha });
        }
    }

    pub fn on_alternates(&mut self, sha256: &str, list: Vec<ChartCandidate>) {
        if self.alternates_for.as_deref() == Some(sha256) {
            self.alternates = list;
        }
    }

    // ---- 試聴・試奏 ----

    // ---- おまかせ生成 ----

    pub fn auto(&self) -> &AutoState {
        &self.auto
    }

    pub fn auto_settings_mut(&mut self) -> &mut AutoSettings {
        &mut self.auto.settings
    }

    pub fn clear_auto_message(&mut self) {
        self.auto.message = None;
    }

    /// 条件に合う曲数を、設定が落ち着いたら数え直す（おまかせ生成のページを見ているときだけ）。
    fn tick_auto(&mut self, now_s: f64) {
        if self.selection != Selection::Auto {
            return;
        }
        let Some(plan) = self.plan().cloned() else {
            return;
        };
        let key_mode =
            if plan.tracks.is_empty() { self.auto.settings.key_mode } else { plan.key_mode };
        let key = auto::count_key(&self.auto.settings, key_mode);
        if self.auto.seen_hash.as_deref() != Some(&key) {
            self.auto.seen_hash = Some(key.clone());
            self.auto.seen_at = now_s;
        }
        let requested = self.auto.count_for.as_deref() == Some(&key)
            || self.auto.count_inflight.as_ref().is_some_and(|(_, k)| *k == key);
        if !requested && now_s - self.auto.seen_at >= auto::COUNT_DEBOUNCE_S {
            self.auto.generation += 1;
            let generation = self.auto.generation;
            self.auto.count_inflight = Some((generation, key));
            let settings = self.auto.settings.clone();
            self.outbox.push(Request::AutoJob {
                generation,
                kind: JobKind::Count,
                base: plan,
                settings,
                seed: 0,
                recent: Vec::new(),
            });
        }
    }

    /// 案を作る。`seed` が同じなら同じ案になる（画面は毎回違う値を渡す）。
    pub fn auto_generate(&mut self, seed: u64) -> bool {
        let Some(plan) = self.plan().cloned() else {
            return false;
        };
        if self.auto.busy() {
            return false;
        }
        self.auto.message = None;
        let scope = self.auto.settings.scope;
        if scope != AutoScope::Everything && plan.tracks.is_empty() {
            self.auto.message = Some(AutoMessage::NeedSongs);
            return false;
        }
        if scope == AutoScope::Range
            && (self.auto.settings.range_from >= plan.tracks.len()
                || self.auto.settings.range_to >= plan.tracks.len())
        {
            self.auto.message = Some(AutoMessage::BadRange);
            return false;
        }
        self.auto.generation += 1;
        let generation = self.auto.generation;
        self.auto.result = None;
        self.auto.generating = Some((generation, auto::base_hash(&plan)));
        self.outbox.push(Request::AutoJob {
            generation,
            kind: JobKind::Generate,
            base: plan,
            settings: self.auto.settings.clone(),
            seed,
            recent: self.auto.recent_shas(),
        });
        true
    }

    /// 生成を止める。結果は捨てる。
    pub fn auto_cancel(&mut self) {
        if self.auto.generating.take().is_some() || self.auto.shifting.take().is_some() {
            self.outbox.push(Request::CancelAuto);
        }
    }

    /// できた案を捨てる。
    pub fn auto_discard(&mut self) {
        self.auto.result = None;
    }

    /// できた案を適用する。セットが案を作ったときから変わっていれば適用しない。
    /// 全部おまかせで今のセットに曲があったときは、別のセットとして開く（元のセットは残る）。
    pub fn auto_apply(&mut self, now_s: f64, now_ms: i64) -> bool {
        let Some(result) = self.auto.result.take() else {
            return false;
        };
        let current = self.plan().map(auto::base_hash);
        if current.as_deref() != Some(&result.base_hash) {
            self.auto.message = Some(AutoMessage::Stale);
            return false;
        }
        let generated = result.generated;
        self.auto.remember(generated.plan.tracks.iter().map(|t| t.sha256.clone()).collect());
        if generated.makes_new_set {
            let id_name = String::new();
            self.start_generated_set(generated.plan, id_name, now_ms);
            self.auto.message = Some(AutoMessage::AppliedAsNewSet);
            return true;
        }
        let applied = self.edit(now_s, |editor| editor.apply_generated(&generated.plan));
        if applied {
            self.auto.message = Some(AutoMessage::Applied);
        }
        applied
    }

    /// 全曲を一段易しい / 難しい差分に替えた、新しいセットを作る要求。
    pub fn auto_shift(&mut self, direction: ShiftDirection) -> bool {
        let Some(plan) = self.plan().cloned() else {
            return false;
        };
        if self.auto.busy() || plan.tracks.is_empty() {
            return false;
        }
        self.auto.message = None;
        self.auto.generation += 1;
        let generation = self.auto.generation;
        self.auto.shifting = Some((generation, auto::base_hash(&plan), direction));
        self.outbox.push(Request::AutoJob {
            generation,
            kind: JobKind::Shift(direction),
            base: plan,
            settings: self.auto.settings.clone(),
            seed: 0,
            recent: Vec::new(),
        });
        true
    }

    /// ワーカーの結果。古い世代・古いセットのものは使わない。
    pub fn on_auto_result(&mut self, result: JobResult, now_ms: i64) {
        match (result.kind, result.output) {
            (JobKind::Count, Output::Counted(summary)) => {
                let Some((generation, key)) = self.auto.count_inflight.clone() else {
                    return;
                };
                if generation == result.generation {
                    self.auto.count_inflight = None;
                    self.auto.count = Some(summary);
                    self.auto.count_for = Some(key);
                }
            }
            (JobKind::Count, Output::Failed(_)) => {
                if self.auto.count_inflight.as_ref().is_some_and(|(g, _)| *g == result.generation) {
                    self.auto.count_inflight = None;
                }
            }
            (JobKind::Generate, output) => {
                let Some((generation, base_hash)) = self.auto.generating.clone() else {
                    return;
                };
                if generation != result.generation {
                    return;
                }
                self.auto.generating = None;
                match output {
                    Output::Generated(boxed) => match *boxed {
                        Ok(generated) => {
                            self.auto.result = Some(AutoResult { base_hash, generated });
                        }
                        Err(bmz_nonstop::GenerateError::Cancelled) => {}
                        Err(error) => self.auto.message = Some(AutoMessage::Failed(error)),
                    },
                    Output::Failed(message) => {
                        self.auto.message = Some(AutoMessage::LibraryFailed(message));
                    }
                    _ => {}
                }
            }
            (JobKind::Shift(direction), output) => {
                let Some((generation, base_hash, _)) = self.auto.shifting.clone() else {
                    return;
                };
                if generation != result.generation {
                    return;
                }
                self.auto.shifting = None;
                match output {
                    Output::Shifted(shifted) => {
                        let current = self.plan().map(auto::base_hash);
                        if current.as_deref() != Some(&base_hash) {
                            self.auto.message = Some(AutoMessage::Stale);
                            return;
                        }
                        let shifted = *shifted;
                        let (changed, unchanged) = (shifted.changed, shifted.unchanged);
                        if changed == 0 {
                            self.auto.message =
                                Some(AutoMessage::Shifted { direction, changed, unchanged });
                            return;
                        }
                        let base = self.plan().map(|p| p.name.clone()).unwrap_or_default();
                        let suffix = match direction {
                            ShiftDirection::Easier => "(-1)",
                            ShiftDirection::Harder => "(+1)",
                        };
                        let name = format!("{base} {suffix}").trim().to_string();
                        self.start_generated_set(shifted.plan, name, now_ms);
                        self.auto.message =
                            Some(AutoMessage::Shifted { direction, changed, unchanged });
                    }
                    Output::Failed(message) => {
                        self.auto.message = Some(AutoMessage::LibraryFailed(message));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// 案・差分違いのセットを、新しい（未保存の）セットとして開く。開いていたセットに未保存の変更が
    /// あれば、先に下書きを書いて、一覧から続きを開けるようにする。
    fn start_generated_set(&mut self, mut plan: MixPlan, name: String, now_ms: i64) {
        if let Some(editor) = self.editor.as_ref()
            && editor.is_dirty()
        {
            self.outbox.push(Request::WriteDraft { plan: editor.plan().clone() });
        }
        let id = bmz_nonstop::manage::unique_set_id(&self.existing_ids(), "auto", "mix");
        plan.id = id.clone();
        plan.name = if name.is_empty() { id.clone() } else { name };
        plan.created_at = now_ms;
        plan.updated_at = now_ms;
        let empty = MixPlan::new(id, plan.key_mode);
        self.begin(MixEditor::from_draft(plan, empty), false);
        self.autosave.note_edit(0);
        self.auto.result = None;
    }

    /// 試聴・試奏を始める要求を出す。いまの内容を確かめ終えていて、エラーが無いときだけ
    /// （通しプレイと同じ条件）。始められたら `true`。
    pub fn start_trial(&mut self, kind: TrialKind) -> bool {
        if !self.can_start() {
            return false;
        }
        let Some(plan) = self.plan() else {
            return false;
        };
        let (trial, autoplay) = match kind {
            TrialKind::Join { join, autoplay } => {
                let (Some(prev), Some(next)) = (self.overview(join), self.overview(join + 1))
                else {
                    return false;
                };
                (bmz_nonstop::trial::join_trial(plan, join, prev, next), autoplay)
            }
            TrialKind::FromSong(track) => (bmz_nonstop::trial::from_song_trial(plan, track), false),
        };
        match trial {
            Ok(plan) => {
                self.outbox.push(Request::StartTrial { plan, autoplay });
                true
            }
            Err(error) => {
                self.status = Some(Status::Failed(error.to_string()));
                false
            }
        }
    }

    // ---- レシピ ----

    pub fn open_recipe_dialog(&mut self) {
        self.recipe_dialog = Some(String::new());
    }

    pub fn recipe_dialog_mut(&mut self) -> Option<&mut String> {
        self.recipe_dialog.as_mut()
    }

    pub fn close_recipe_dialog(&mut self) {
        self.recipe_dialog = None;
    }

    /// クリップボードへ入れる文章。
    pub fn recipe_text(&self) -> Option<String> {
        self.plan().map(|plan| Recipe::from_plan(plan).to_text())
    }

    pub fn recipe_copied(&mut self) {
        self.status = Some(Status::RecipeCopied);
    }

    /// 貼り付けた文章を読んで、持っている曲を調べる要求を出す。
    pub fn import_recipe(&mut self, text: &str) -> Result<(), RecipeError> {
        match bmz_nonstop::parse_recipe(text) {
            Ok(recipe) => {
                self.outbox.push(Request::ResolveRecipe { recipe });
                Ok(())
            }
            Err(error) => {
                self.status = Some(Status::RecipeRejected(error.clone()));
                Err(error)
            }
        }
    }

    pub fn on_recipe_resolved(
        &mut self,
        recipe: &Recipe,
        found: &HashMap<String, ChartCandidate>,
        now_ms: i64,
    ) {
        let id = bmz_nonstop::manage::unique_set_id(&self.existing_ids(), "recipe", "mix");
        let plan = recipe.to_plan(&id, now_ms, |sha| found.get(sha).map(ChartCandidate::to_track));
        let missing = recipe.missing(|sha| found.contains_key(sha));
        let count = missing.len();
        let empty = MixPlan::new(id, plan.key_mode);
        self.begin(MixEditor::from_draft(plan, empty), false);
        self.import_report = missing;
        self.status = Some(Status::RecipeImported { missing: count });
    }
}

fn plan_tracks_zip<'a>(
    plan: &'a MixPlan,
    tracks: &'a [TrackAnalysis],
) -> impl Iterator<Item = (&'a str, &'a TrackAnalysis)> {
    plan.tracks.iter().map(|t| t.sha256.as_str()).zip(tracks.iter())
}

#[cfg(test)]
mod tests {
    use bmz_nonstop::plan::MixTrack;
    use bmz_nonstop::{IssueKind, TransitionType};

    use super::*;

    fn sha(n: u8) -> String {
        format!("{n:02x}").repeat(32)
    }

    fn candidate(n: u8, key_mode: KeyMode) -> ChartCandidate {
        ChartCandidate {
            sha256: sha(n),
            md5: String::new(),
            folder: format!("f{n}"),
            key_mode,
            title: format!("Song {n}"),
            subtitle: String::new(),
            artist: "A".into(),
            genre: String::new(),
            difficulty_name: String::new(),
            level: 5,
            bpm: 150.0,
            path: None,
        }
    }

    fn open_new(session: &mut NonstopEditorSession) {
        session.new_set("New mix", 1000);
    }

    fn with_tracks(count: u8) -> NonstopEditorSession {
        let mut s = NonstopEditorSession::new();
        open_new(&mut s);
        for n in 1..=count {
            assert!(s.add_track(0.0, &candidate(n, KeyMode::K7)));
        }
        s
    }

    /// 解析以外の要求（下書きなど）は除いて取り出す。
    fn requests(s: &mut NonstopEditorSession) -> Vec<Request> {
        s.take_requests()
    }

    fn analyses(s: &mut NonstopEditorSession) -> Vec<Request> {
        requests(s).into_iter().filter(|r| matches!(r, Request::Analyze { .. })).collect()
    }

    fn result_for(s: &NonstopEditorSession, generation: u64, missing: bool) -> AnalysisResult {
        let plan = s.plan().unwrap();
        AnalysisResult {
            generation,
            tracks: plan
                .tracks
                .iter()
                .map(|_| {
                    if missing { TrackAnalysis::Missing } else { TrackAnalysis::Failed("x".into()) }
                })
                .collect(),
            review: bmz_nonstop::review(plan, &[]),
        }
    }

    #[test]
    fn a_new_set_opens_the_editor_with_a_free_id() {
        let mut s = NonstopEditorSession::new();
        s.set_rows(vec![SetRow {
            id: "mix".into(),
            name: "old".into(),
            songs: 1,
            updated_at: 1,
            unreadable: None,
            saved: true,
            has_draft: false,
        }]);
        s.new_set("New mix", 5);
        assert_eq!(s.page(), Page::Edit);
        assert_eq!(s.plan().unwrap().id, "mix-2");
        assert_eq!(s.plan().unwrap().name, "New mix");
        assert!(!s.is_dirty() && !s.saved_on_disk());
    }

    #[test]
    fn adding_songs_selects_the_new_song_and_the_first_sets_the_key_mode() {
        let mut s = NonstopEditorSession::new();
        open_new(&mut s);
        assert!(s.add_track(0.0, &candidate(1, KeyMode::K5)));
        assert_eq!(s.plan().unwrap().key_mode, KeyMode::K5);
        assert_eq!(s.selection(), Selection::Track(0));
        assert!(!s.add_track(0.0, &candidate(2, KeyMode::K7)));
        assert!(matches!(s.status(), Some(Status::Rejected(EditError::KeyModeMismatch { .. }))));
        assert!(s.add_track(0.0, &candidate(3, KeyMode::K5)));
        assert_eq!(s.selection(), Selection::Track(1));
        assert!(s.is_dirty());
    }

    #[test]
    fn moving_and_removing_keep_the_selection_inside_the_set() {
        let mut s = with_tracks(3);
        s.select(Selection::Track(0));
        assert!(s.move_track(0.0, 0, 1));
        assert_eq!(s.selection(), Selection::Track(1));
        assert!(!s.move_track(0.0, 0, -1), "cannot move above the first song");
        s.select(Selection::Track(2));
        assert!(s.remove_track(0.0, 2));
        assert_eq!(s.selection(), Selection::Track(1));
        s.select(Selection::Join(0));
        s.remove_track(0.0, 1);
        // 曲が1つになると、つなぎ0は無くなる
        assert_eq!(s.selection(), Selection::Settings);
        s.select(Selection::Track(0));
        s.remove_track(0.0, 0);
        assert_eq!(s.selection(), Selection::Settings);
    }

    #[test]
    fn undo_and_redo_restore_the_set_and_keep_the_selection_valid() {
        let mut s = with_tracks(2);
        s.select(Selection::Track(1));
        s.undo(1.0);
        assert_eq!(s.plan().unwrap().tracks.len(), 1);
        assert_eq!(s.selection(), Selection::Track(0));
        assert!(s.can_redo());
        s.redo(2.0);
        assert_eq!(s.plan().unwrap().tracks.len(), 2);
        assert!(!s.can_redo());
    }

    #[test]
    fn analysis_is_requested_after_a_quiet_moment_and_stale_answers_are_dropped() {
        let mut s = with_tracks(2);
        s.take_requests();
        s.tick(10.0);
        assert!(analyses(&mut s).is_empty(), "the debounce has not passed");
        s.tick(10.0 + ANALYSIS_DEBOUNCE_S);
        let first = analyses(&mut s);
        let [Request::Analyze { generation: g1, .. }] = first.as_slice() else {
            panic!("{first:?}");
        };
        assert!(s.analyzing() && !s.can_start());

        // 待っている間に編集すると、新しい世代の要求を出す
        s.edit(11.0, |e| e.set_judge(bmz_nonstop::JudgeRule::Hard));
        s.tick(11.0);
        s.tick(11.0 + ANALYSIS_DEBOUNCE_S);
        let second = analyses(&mut s);
        let [Request::Analyze { generation: g2, .. }] = second.as_slice() else {
            panic!("{second:?}");
        };
        assert!(g2 > g1);
        s.on_analysis(result_for(&s, *g1, true));
        assert!(s.review().is_none(), "the old generation was ignored");
        s.on_analysis(result_for(&s, *g2, true));
        assert!(s.review().is_some());
        assert!(!s.analyzing());
        assert!(matches!(s.track_analysis(0), Some(TrackAnalysis::Missing)));
    }

    #[test]
    fn a_name_change_does_not_ask_for_a_new_analysis() {
        let mut s = with_tracks(1);
        s.tick(0.0);
        s.tick(1.0);
        let Some(Request::Analyze { generation, .. }) =
            requests(&mut s).into_iter().find(|r| matches!(r, Request::Analyze { .. }))
        else {
            panic!("no analysis request");
        };
        s.on_analysis(result_for(&s, generation, true));
        s.edit(2.0, |e| e.set_name("renamed"));
        s.tick(5.0);
        assert!(!requests(&mut s).iter().any(|r| matches!(r, Request::Analyze { .. })));
        assert!(!s.analyzing());
    }

    #[test]
    fn starting_needs_a_fresh_error_free_review() {
        let mut s = with_tracks(1);
        s.tick(0.0);
        s.tick(1.0);
        let generation = match requests(&mut s).into_iter().find_map(|r| match r {
            Request::Analyze { generation, .. } => Some(generation),
            _ => None,
        }) {
            Some(g) => g,
            None => panic!("no analysis request"),
        };
        let mut result = result_for(&s, generation, true);
        result.review = Review { issues: Vec::new(), complete: true };
        s.on_analysis(result);
        assert!(s.can_start());
        s.edit(2.0, |e| e.set_gain_db(0, -3.0));
        assert!(!s.can_start(), "an edit makes the review stale");
    }

    #[test]
    fn a_dirty_set_writes_a_draft_and_saving_removes_it() {
        let mut s = with_tracks(1);
        s.take_requests();
        s.tick(0.0);
        s.take_requests();
        s.tick(1.0);
        assert!(!requests(&mut s).iter().any(|r| matches!(r, Request::WriteDraft { .. })));
        s.tick(0.0 + AUTOSAVE_QUIET_MS as f64 / 1000.0 + 0.1);
        let out = requests(&mut s);
        assert!(
            out.iter().any(|r| matches!(r, Request::WriteDraft { plan } if plan.tracks.len() == 1))
        );

        s.save(5000);
        let out = requests(&mut s);
        let Some(Request::Save { plan }) = out.first() else { panic!("{out:?}") };
        assert_eq!(plan.updated_at, 5000);
        s.on_saved();
        assert!(!s.is_dirty() && s.saved_on_disk());
        let out = requests(&mut s);
        assert!(out.iter().any(|r| matches!(r, Request::DeleteDraft { .. })));
        assert!(matches!(s.status(), Some(Status::Saved)));
    }

    #[test]
    fn closing_asks_first_when_there_are_unsaved_changes() {
        let mut s = with_tracks(1);
        s.request_close();
        assert_eq!(s.confirm(), Some(&Confirm::Close));
        assert_eq!(s.page(), Page::Edit);
        s.cancel_confirm();
        s.discard_and_close();
        assert_eq!(s.page(), Page::List);
        assert!(s.editor().is_none());
        assert!(requests(&mut s).iter().any(|r| matches!(r, Request::RefreshList)));

        let mut clean = NonstopEditorSession::new();
        open_new(&mut clean);
        clean.request_close();
        assert_eq!(clean.page(), Page::List, "nothing to lose");
    }

    #[test]
    fn save_and_close_closes_only_after_the_save_succeeded() {
        let mut s = with_tracks(1);
        s.take_requests();
        s.save_and_close(10);
        assert!(requests(&mut s).iter().any(|r| matches!(r, Request::Save { .. })));
        assert_eq!(s.page(), Page::Edit);
        s.on_failed("disk full".into());
        assert_eq!(s.page(), Page::Edit, "a failed save keeps the editor open");
        assert!(matches!(s.status(), Some(Status::Failed(_))));

        s.save_and_close(11);
        s.take_requests();
        s.on_saved();
        assert_eq!(s.page(), Page::List);
    }

    fn saved_plan(id: &str) -> MixPlan {
        let mut plan = MixPlan::new(id, KeyMode::K7);
        plan.tracks.push(MixTrack::new(sha(1)));
        plan.normalize_transitions();
        plan
    }

    #[test]
    fn a_newer_draft_is_offered_and_an_identical_one_is_dropped() {
        let saved = saved_plan("a");
        let mut draft = saved.clone();
        draft.tracks.push(MixTrack::new(sha(2)));
        draft.normalize_transitions();

        let mut s = NonstopEditorSession::new();
        s.on_opened(Some(saved.clone()), Some(draft.clone()));
        assert_eq!(s.page(), Page::Edit);
        assert_eq!(s.plan().unwrap().tracks.len(), 1);
        assert!(s.draft_offer().is_some());
        s.accept_draft();
        assert_eq!(s.plan().unwrap().tracks.len(), 2);
        assert!(s.is_dirty(), "a restored draft is unsaved");
        assert!(matches!(s.status(), Some(Status::DraftRestored)));

        let mut s = NonstopEditorSession::new();
        s.on_opened(Some(saved.clone()), Some(draft));
        s.discard_draft();
        assert!(s.draft_offer().is_none());
        assert!(
            requests(&mut s).iter().any(|r| matches!(r, Request::DeleteDraft { id } if id == "a"))
        );
        assert_eq!(s.plan().unwrap().tracks.len(), 1);

        let mut s = NonstopEditorSession::new();
        s.on_opened(Some(saved.clone()), Some(saved));
        assert!(s.draft_offer().is_none());
        assert!(requests(&mut s).iter().any(|r| matches!(r, Request::DeleteDraft { .. })));
    }

    #[test]
    fn a_draft_without_a_saved_set_opens_unsaved() {
        let draft = saved_plan("never-saved");
        let mut s = NonstopEditorSession::new();
        s.on_opened(None, Some(draft));
        assert_eq!(s.page(), Page::Edit);
        assert!(s.is_dirty() && !s.saved_on_disk());
        s.on_opened(None, None);
        assert_eq!(s.page(), Page::Edit, "nothing to open leaves things as they are");
    }

    #[test]
    fn search_results_apply_only_to_the_latest_query() {
        let mut s = NonstopEditorSession::new();
        *s.search_query_mut() = "moon".into();
        s.search();
        *s.search_query_mut() = "sun".into();
        s.search();
        let out = requests(&mut s);
        let gens: Vec<u64> = out
            .iter()
            .filter_map(|r| match r {
                Request::Search { generation, .. } => Some(*generation),
                _ => None,
            })
            .collect();
        assert_eq!(gens.len(), 2);
        s.on_search_results(gens[0], vec![candidate(1, KeyMode::K7)]);
        assert!(s.search_results().is_empty() && s.search_pending());
        s.on_search_results(gens[1], vec![candidate(2, KeyMode::K7)]);
        assert_eq!(s.search_results().len(), 1);
        assert!(!s.search_pending());
        s.search_query_mut().clear();
        s.search();
        assert!(s.search_results().is_empty());
    }

    #[test]
    fn alternates_are_requested_once_per_selected_song_and_replace_the_chart() {
        let mut s = with_tracks(2);
        s.take_requests();
        s.select(Selection::Track(0));
        s.want_alternates();
        s.want_alternates();
        let out = requests(&mut s);
        assert_eq!(out.len(), 1);
        assert!(matches!(&out[0], Request::FindAlternates { sha256 } if *sha256 == sha(1)));
        s.on_alternates(&sha(2), vec![candidate(9, KeyMode::K7)]);
        assert!(s.alternates().is_empty(), "an answer for another song is ignored");
        s.on_alternates(&sha(1), vec![candidate(9, KeyMode::K7)]);
        assert_eq!(s.alternates().len(), 1);

        s.edit(0.0, |e| e.set_range(0, 4000, Some(30_000)));
        assert!(s.replace_chart(0.0, 0, &candidate(9, KeyMode::K7)));
        let t = &s.plan().unwrap().tracks[0];
        assert_eq!((t.sha256.as_str(), t.in_ms), (sha(9).as_str(), 4000));
        s.want_alternates();
        assert!(requests(&mut s).iter().any(|r| matches!(r, Request::FindAlternates { .. })));
    }

    #[test]
    fn a_recipe_becomes_an_unsaved_set_and_lists_the_songs_that_are_missing() {
        let source = with_tracks(3);
        let text = source.recipe_text().unwrap();
        assert!(!text.contains("Song 1") || text.contains("title"));

        let mut s = NonstopEditorSession::new();
        s.set_rows(vec![]);
        assert!(s.import_recipe("not a recipe").is_err());
        assert!(matches!(s.status(), Some(Status::RecipeRejected(_))));
        s.import_recipe(&text).unwrap();
        let out = requests(&mut s);
        let Some(Request::ResolveRecipe { recipe }) = out.first() else { panic!("{out:?}") };

        let mut found = HashMap::new();
        found.insert(sha(2), candidate(2, KeyMode::K7));
        s.on_recipe_resolved(recipe, &found, 77);
        assert_eq!(s.page(), Page::Edit);
        assert_eq!(s.plan().unwrap().tracks.len(), 3);
        assert_eq!(s.plan().unwrap().origin, "recipe");
        assert!(s.is_dirty() && !s.saved_on_disk());
        assert_eq!(s.import_report().len(), 2);
        assert!(matches!(s.status(), Some(Status::RecipeImported { missing: 2 })));
        s.dismiss_import_report();
        assert!(s.import_report().is_empty());
    }

    #[test]
    fn deleting_asks_first_and_then_asks_the_app() {
        let mut s = NonstopEditorSession::new();
        s.request_delete("a");
        assert_eq!(s.confirm(), Some(&Confirm::Delete("a".into())));
        s.confirm_delete();
        assert!(matches!(requests(&mut s).as_slice(), [Request::Delete { id }] if id == "a"));
        s.on_deleted();
        assert!(matches!(s.status(), Some(Status::Deleted)));
        assert!(requests(&mut s).iter().any(|r| matches!(r, Request::RefreshList)));
    }

    #[test]
    fn focus_from_the_review_selects_the_matching_item() {
        let mut s = with_tracks(3);
        s.select_focus(Focus::Join(1));
        assert_eq!(s.selection(), Selection::Join(1));
        s.select_focus(Focus::Track(2));
        assert_eq!(s.selection(), Selection::Track(2));
        s.select_focus(Focus::Set);
        assert_eq!(s.selection(), Selection::Settings);
        s.select_focus(Focus::Track(99));
        assert_eq!(s.selection(), Selection::Track(2), "out of range falls back to the last song");
        let _ = (IssueKind::EmptySet, TransitionType::Cut);
    }

    #[test]
    fn a_trial_needs_a_fresh_error_free_review_and_both_overviews() {
        let mut s = with_tracks(2);
        assert!(!s.start_trial(TrialKind::FromSong(0)), "not checked yet");
        s.tick(0.0);
        s.tick(1.0);
        let generation = analyses(&mut s)
            .into_iter()
            .find_map(|r| match r {
                Request::Analyze { generation, .. } => Some(generation),
                _ => None,
            })
            .expect("an analysis request");
        let mut result = result_for(&s, generation, true);
        result.review = Review { issues: Vec::new(), complete: true };
        s.on_analysis(result);
        assert!(s.can_start());
        assert!(
            !s.start_trial(TrialKind::Join { join: 0, autoplay: true }),
            "the overviews are missing, so the join cannot be cut out"
        );
        assert!(s.start_trial(TrialKind::FromSong(1)));
        let out = requests(&mut s);
        let Some(Request::StartTrial { plan, autoplay }) = out.last() else { panic!("{out:?}") };
        assert!(!autoplay);
        assert_eq!(plan.tracks.len(), 1);
        assert!(bmz_nonstop::trial::is_trial(plan));
        // 編集すると、確認し直すまで始められない
        s.edit(2.0, |e| e.set_gain_db(0, -2.0));
        assert!(!s.start_trial(TrialKind::FromSong(0)));
    }

    #[test]
    fn handoff_blocked_needs_both_overviews() {
        let s = with_tracks(2);
        assert!(s.handoff_blocked(0).is_empty());
        assert!(s.chart_ends().iter().all(|end| *end == 0));
    }

    // ---- おまかせ生成 ----

    fn auto_jobs(s: &mut NonstopEditorSession) -> Vec<Request> {
        requests(s).into_iter().filter(|r| matches!(r, Request::AutoJob { .. })).collect()
    }

    fn generated_for(plan: &MixPlan, makes_new_set: bool) -> bmz_nonstop::Generated {
        let mut generated = plan.clone();
        generated.tracks.reverse();
        generated.origin = "auto".into();
        bmz_nonstop::Generated {
            plan: generated,
            makes_new_set,
            notices: Vec::new(),
            issues: Vec::new(),
            difficulties: vec![5.0; plan.tracks.len()],
        }
    }

    fn finish(s: &mut NonstopEditorSession, generation: u64, generated: bmz_nonstop::Generated) {
        s.on_auto_result(
            JobResult {
                generation,
                kind: JobKind::Generate,
                output: Output::Generated(Box::new(Ok(generated))),
            },
            5_000,
        );
    }

    fn generation_of(request: &Request) -> u64 {
        match request {
            Request::AutoJob { generation, .. } => *generation,
            _ => panic!("not an auto job"),
        }
    }

    #[test]
    fn the_match_count_is_asked_only_on_the_auto_page_after_a_quiet_moment() {
        let mut s = with_tracks(1);
        s.tick(0.0);
        assert!(auto_jobs(&mut s).is_empty(), "ページを見ていない間は数えない");
        s.select(Selection::Auto);
        s.tick(1.0);
        assert!(auto_jobs(&mut s).is_empty(), "設定が落ち着くまで待つ");
        s.tick(1.0 + auto::COUNT_DEBOUNCE_S + 0.01);
        let jobs = auto_jobs(&mut s);
        assert_eq!(jobs.len(), 1);
        assert!(matches!(jobs[0], Request::AutoJob { kind: JobKind::Count, .. }));
        // 同じ設定では頼み直さない
        s.tick(3.0);
        assert!(auto_jobs(&mut s).is_empty());
        // ジャンルを変えると、また待ってから頼む
        s.auto_settings_mut().genre_text = "trance".into();
        s.tick(4.0);
        assert!(auto_jobs(&mut s).is_empty());
        s.tick(4.5);
        let second = auto_jobs(&mut s);
        assert_eq!(second.len(), 1);
        // 古い世代の結果は使わない
        let old = generation_of(&jobs[0]);
        s.on_auto_result(
            JobResult {
                generation: old,
                kind: JobKind::Count,
                output: Output::Counted(super::super::generate::CountSummary {
                    matching: 9,
                    total: 9,
                }),
            },
            0,
        );
        assert_eq!(s.auto().count(), None);
        s.on_auto_result(
            JobResult {
                generation: generation_of(&second[0]),
                kind: JobKind::Count,
                output: Output::Counted(super::super::generate::CountSummary {
                    matching: 3,
                    total: 7,
                }),
            },
            0,
        );
        assert_eq!(s.auto().count().map(|c| (c.matching, c.total)), Some((3, 7)));
        assert!(!s.auto().counting());
    }

    #[test]
    fn a_result_is_held_until_applied_and_the_set_is_untouched_meanwhile() {
        let mut s = with_tracks(3);
        s.auto_settings_mut().scope = AutoScope::OrderAndJoins;
        let before = s.plan().unwrap().clone();
        assert!(s.auto_generate(7));
        assert!(s.auto().generating());
        assert!(!s.auto_generate(8), "生成中は重ねて頼まない");
        let jobs = auto_jobs(&mut s);
        let generation = generation_of(&jobs[0]);
        let Request::AutoJob { seed, base, .. } = &jobs[0] else { unreachable!() };
        assert_eq!((*seed, base.tracks.len()), (7, 3));
        finish(&mut s, generation, generated_for(&before, false));
        assert!(!s.auto().generating());
        assert!(s.auto().result().is_some());
        assert_eq!(s.plan().unwrap().tracks, before.tracks, "適用するまで変わらない");

        assert!(s.auto_apply(1.0, 9_000));
        let after = s.plan().unwrap();
        assert_eq!(after.tracks[0].sha256, before.tracks[2].sha256);
        assert_eq!(after.id, before.id, "同じセットの中での適用");
        assert!(s.auto().result().is_none());
        assert_eq!(s.auto().message(), Some(&AutoMessage::Applied));
        // 元に戻せる
        s.undo(2.0);
        assert_eq!(s.plan().unwrap().tracks, before.tracks);
    }

    #[test]
    fn a_result_for_an_older_generation_is_ignored() {
        let mut s = with_tracks(2);
        s.auto_settings_mut().scope = AutoScope::JoinsOnly;
        let plan = s.plan().unwrap().clone();
        s.auto_generate(1);
        let first = generation_of(&auto_jobs(&mut s)[0]);
        s.auto_cancel();
        assert!(matches!(requests(&mut s).last(), Some(Request::CancelAuto)));
        s.auto_generate(2);
        let second = generation_of(&auto_jobs(&mut s)[0]);
        assert_ne!(first, second);
        finish(&mut s, first, generated_for(&plan, false));
        assert!(s.auto().result().is_none(), "古い世代");
        assert!(s.auto().generating());
        finish(&mut s, second, generated_for(&plan, false));
        assert!(s.auto().result().is_some());
    }

    #[test]
    fn a_result_is_not_applied_after_the_set_changed() {
        let mut s = with_tracks(2);
        s.auto_settings_mut().scope = AutoScope::JoinsOnly;
        let plan = s.plan().unwrap().clone();
        s.auto_generate(1);
        let generation = generation_of(&auto_jobs(&mut s)[0]);
        finish(&mut s, generation, generated_for(&plan, false));
        assert!(s.add_track(1.0, &candidate(9, KeyMode::K7)));
        assert!(!s.auto_apply(2.0, 0));
        assert_eq!(s.auto().message(), Some(&AutoMessage::Stale));
        assert_eq!(s.plan().unwrap().tracks.len(), 3);
    }

    #[test]
    fn a_full_generation_on_a_set_with_songs_opens_a_new_unsaved_set() {
        let mut s = with_tracks(2);
        // 編集中の未保存の内容は、新しいセットを開く前に下書きへ書く
        let old_id = s.plan().unwrap().id.clone();
        let old = s.plan().unwrap().clone();
        s.auto_settings_mut().scope = AutoScope::Everything;
        s.auto_generate(1);
        let generation = generation_of(&auto_jobs(&mut s)[0]);
        finish(&mut s, generation, generated_for(&old, true));
        assert!(s.auto_apply(1.0, 42_000));
        let new = s.plan().unwrap();
        assert_ne!(new.id, old_id);
        assert_eq!(new.id, "auto");
        assert_eq!(new.name, "auto");
        assert_eq!(new.created_at, 42_000);
        assert!(!s.saved_on_disk());
        assert!(s.is_dirty(), "保存するまで未保存");
        assert_eq!(s.auto().message(), Some(&AutoMessage::AppliedAsNewSet));
        let drafts: Vec<_> = requests(&mut s)
            .into_iter()
            .filter_map(|r| match r {
                Request::WriteDraft { plan } => Some(plan.id),
                _ => None,
            })
            .collect();
        assert!(drafts.contains(&old_id), "元のセットの下書き: {drafts:?}");
    }

    #[test]
    fn a_full_generation_on_an_empty_set_applies_in_place() {
        let mut s = NonstopEditorSession::new();
        open_new(&mut s);
        let id = s.plan().unwrap().id.clone();
        s.auto_generate(1);
        let generation = generation_of(&auto_jobs(&mut s)[0]);
        let mut generated = generated_for(&with_tracks(2).plan().unwrap().clone(), false);
        generated.plan.id = "other".into();
        finish(&mut s, generation, generated);
        assert!(s.auto_apply(1.0, 0));
        assert_eq!(s.plan().unwrap().id, id);
        assert_eq!(s.plan().unwrap().tracks.len(), 2);
    }

    #[test]
    fn partial_scopes_need_songs_and_a_range_inside_the_set() {
        let mut s = NonstopEditorSession::new();
        open_new(&mut s);
        s.auto_settings_mut().scope = AutoScope::JoinsOnly;
        assert!(!s.auto_generate(1));
        assert_eq!(s.auto().message(), Some(&AutoMessage::NeedSongs));
        let mut s = with_tracks(2);
        s.auto_settings_mut().scope = AutoScope::Range;
        s.auto_settings_mut().range_to = 5;
        assert!(!s.auto_generate(1));
        assert_eq!(s.auto().message(), Some(&AutoMessage::BadRange));
        s.auto_settings_mut().range_from = 1;
        s.auto_settings_mut().range_to = 1;
        assert!(s.auto_generate(1));
    }

    #[test]
    fn applied_results_are_remembered_as_recent_up_to_three_sets() {
        let mut s = with_tracks(2);
        s.auto_settings_mut().scope = AutoScope::OrderAndJoins;
        for round in 0..5_usize {
            let plan = s.plan().unwrap().clone();
            assert!(s.auto_generate(round as u64));
            let job = auto_jobs(&mut s).remove(0);
            let Request::AutoJob { recent, .. } = &job else { unreachable!() };
            // 直近の案は 3 件まで（1 件 2 曲）
            assert_eq!(recent.len(), 2 * round.min(3), "round {round}");
            // 並びを入れ替えた案を適用する
            finish(&mut s, generation_of(&job), generated_for(&plan, false));
            assert!(s.auto_apply(round as f64, 0), "round {round}");
        }
    }

    #[test]
    fn shifting_every_song_opens_a_new_set_named_after_the_old_one() {
        let mut s = with_tracks(2);
        s.edit(0.0, |e| e.set_name("night")).then_some(()).unwrap();
        let plan = s.plan().unwrap().clone();
        assert!(s.auto_shift(ShiftDirection::Easier));
        let job = auto_jobs(&mut s).remove(0);
        let mut shifted = plan.clone();
        shifted.tracks[0] = {
            let mut t = shifted.tracks[0].clone();
            t.sha256 = sha(9);
            t
        };
        s.on_auto_result(
            JobResult {
                generation: generation_of(&job),
                kind: JobKind::Shift(ShiftDirection::Easier),
                output: Output::Shifted(Box::new(bmz_nonstop::Shifted {
                    plan: shifted,
                    changed: 1,
                    unchanged: 1,
                })),
            },
            7_000,
        );
        let new = s.plan().unwrap();
        assert_eq!(new.name, "night (-1)");
        assert_eq!(new.tracks[0].sha256, sha(9));
        assert!(!s.saved_on_disk());
        assert!(matches!(
            s.auto().message(),
            Some(AutoMessage::Shifted { changed: 1, unchanged: 1, .. })
        ));
    }

    #[test]
    fn a_shift_that_changes_nothing_keeps_the_current_set() {
        let mut s = with_tracks(2);
        let plan = s.plan().unwrap().clone();
        s.auto_shift(ShiftDirection::Harder);
        let job = auto_jobs(&mut s).remove(0);
        s.on_auto_result(
            JobResult {
                generation: generation_of(&job),
                kind: JobKind::Shift(ShiftDirection::Harder),
                output: Output::Shifted(Box::new(bmz_nonstop::Shifted {
                    plan: plan.clone(),
                    changed: 0,
                    unchanged: 2,
                })),
            },
            0,
        );
        assert_eq!(s.plan().unwrap().id, plan.id);
        assert!(!s.auto().shifting());
    }

    #[test]
    fn a_failed_generation_leaves_a_message_and_no_result() {
        let mut s = with_tracks(1);
        s.auto_generate(1);
        let generation = generation_of(&auto_jobs(&mut s)[0]);
        s.on_auto_result(
            JobResult {
                generation,
                kind: JobKind::Generate,
                output: Output::Generated(Box::new(Err(bmz_nonstop::GenerateError::NoSongs))),
            },
            0,
        );
        assert!(s.auto().result().is_none());
        assert_eq!(
            s.auto().message(),
            Some(&AutoMessage::Failed(bmz_nonstop::GenerateError::NoSongs))
        );
        assert!(!s.auto().generating());
    }
}
