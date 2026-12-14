//! 編集画面の状態。egui を持たず、画面の操作とアプリの応答をここで受ける。
//!
//! 画面（`ui::nonstop_editor`）は毎フレーム、この状態を読んで描き、操作を `edit` などのメソッドで
//! 返す。ファイル・ライブラリ・ワーカーに関わる仕事は [`Request`] として溜め、アプリ側
//! （`app::nonstop_editor`）が実行して結果を `on_*` で返す。
//! 解析・検索は世代つきで、古い結果は捨てる。

use std::collections::HashMap;
use std::sync::Arc;

use bmz_core::lane::KeyMode;
use bmz_nonstop::draft::{AutosaveClock, needs_recovery};
use bmz_nonstop::review::Focus;
use bmz_nonstop::{
    ChartCandidate, ChartOverview, EditError, MissingSong, MixEditor, MixPlan, Recipe, RecipeError,
    Review,
};

use super::analysis::{AnalysisResult, TrackAnalysis};

/// 操作が止まってから解析を頼むまでの待ち（秒）。
pub const ANALYSIS_DEBOUNCE_S: f64 = 0.3;
/// 下書きを書くまでの静かな時間と、その上限（ms）。
pub const AUTOSAVE_QUIET_MS: u64 = 2_000;
pub const AUTOSAVE_MAX_WAIT_MS: u64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    List,
    Edit,
}

/// 右の詳細に出す項目。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    Settings,
    Track(usize),
    Join(usize),
    /// 確認が必要な点の一覧。
    Review,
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
    /// 切り出したセットを、通しプレイと同じ経路で始める（記録は保存しない）。
    StartTrial {
        plan: MixPlan,
        autoplay: bool,
    },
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
    autosave: AutosaveClock,
    outbox: Vec<Request>,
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
            autosave: AutosaveClock::new(AUTOSAVE_QUIET_MS, AUTOSAVE_MAX_WAIT_MS),
            outbox: Vec::new(),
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
        self.analyzing() || self.autosave.is_pending() || self.search.pending
    }

    // ---- 開く・閉じる ----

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
        if self.close_after_save {
            self.close_now();
        } else {
            self.refresh_list();
        }
    }

    pub fn on_failed(&mut self, message: String) {
        self.close_after_save = false;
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
}
