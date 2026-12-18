//! モード選択のノンストップミックスにある「IR のセット」。
//!
//! 入ると BMS-IR のセットの一覧を問い合わせ（1分は前の結果を使う）、選んだセットの詳細で
//! 「取り込んで遊ぶ」「取り込むだけ」とランキングを見られる。操作はコントローラーだけで足りる。
//! 通信は背景のワーカーで行い、失敗してもローカルのセットには影響しない。

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::ir::nonstop_mix::{ListQuery, ListSort, NonstopIrError, RankingEntry, SetSummary};
use crate::nonstop_ir::{ImportOutcome, IrOp, IrReply, IrWorker};

/// 一覧の結果を使い回す時間。
pub(super) const LIST_CACHE: Duration = Duration::from_secs(60);
/// 一覧に出す件数。
pub(super) const LIST_SIZE: u32 = 30;
/// 詳細に出すランキングの行数。
pub(super) const RANKING_ROWS: usize = 10;
/// 詳細の先頭にある操作の行（取り込んで遊ぶ・取り込むだけ）。
pub(super) const IR_DETAIL_ACTIONS: usize = 2;

/// 一覧の1行。
#[derive(Debug, Clone, PartialEq)]
pub(super) struct IrSetRow {
    pub(super) summary: SetSummary,
    /// `summary.tracks` の曲をライブラリに持っているか。
    pub(super) have: Vec<bool>,
    /// 取り込み済みの版の保存名。
    pub(super) imported_as: Option<String>,
}

impl IrSetRow {
    pub(super) fn all_present(&self) -> bool {
        !self.have.is_empty() && self.have.iter().all(|h| *h)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum IrList {
    Idle,
    Loading,
    Loaded { rows: Vec<IrSetRow>, at: Instant },
    Failed(NonstopIrError),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum RankingState {
    Idle,
    Loading,
    Loaded(Vec<RankingEntry>),
    Failed(NonstopIrError),
}

/// 今動いている取り込み。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ImportBusy {
    /// 取り込んだあとに始めるか。
    pub(super) play: bool,
}

enum Pending {
    List,
    Ranking { id: String, revision: u32 },
    Import { play: bool },
}

/// 取り込みの結果、アプリがすること。
#[derive(Debug, Clone, PartialEq)]
pub(super) enum IrAction {
    /// 保存したセットを通しプレイで始める。
    Play { set_id: String },
}

pub(super) struct FrontIr {
    worker: Option<IrWorker>,
    pending: HashMap<u64, Pending>,
    pub(super) list: IrList,
    /// 詳細で開いている行（`Loaded` の `rows` の何番目か）。
    pub(super) open: usize,
    pub(super) ranking: RankingState,
    pub(super) importing: Option<ImportBusy>,
    /// 直前の取り込み・通信の失敗。
    pub(super) error: Option<NonstopIrError>,
    /// 直前の取り込みで、持っていない曲があった。
    pub(super) last_import_missing: Option<usize>,
}

impl std::fmt::Debug for FrontIr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrontIr").field("list", &self.list).field("open", &self.open).finish()
    }
}

impl Default for FrontIr {
    fn default() -> Self {
        Self {
            worker: None,
            pending: HashMap::new(),
            list: IrList::Idle,
            open: 0,
            ranking: RankingState::Idle,
            importing: None,
            error: None,
            last_import_missing: None,
        }
    }
}

impl FrontIr {
    pub(super) fn rows(&self) -> &[IrSetRow] {
        match &self.list {
            IrList::Loaded { rows, .. } => rows,
            _ => &[],
        }
    }

    pub(super) fn open_row(&self) -> Option<&IrSetRow> {
        self.rows().get(self.open)
    }

    /// 前の一覧をそのまま使えるか（1分以内）。
    pub(super) fn is_fresh(&self, now: Instant) -> bool {
        matches!(&self.list, IrList::Loaded { at, .. } if now.saturating_duration_since(*at) < LIST_CACHE)
    }

    pub(super) fn worker(
        &mut self,
        factory: crate::nonstop_ir::ClientFactory,
        wake: impl Fn() + Send + 'static,
    ) -> &mut IrWorker {
        self.worker.get_or_insert_with(|| IrWorker::spawn(factory, wake))
    }

    /// 一覧を頼む。新しい結果が `now` から1分以内なら頼まない（`force` なら頼む）。
    pub(super) fn request_list(
        &mut self,
        now: Instant,
        force: bool,
        factory: crate::nonstop_ir::ClientFactory,
        wake: impl Fn() + Send + 'static,
    ) -> bool {
        if !force && (self.is_fresh(now) || self.list == IrList::Loading) {
            return false;
        }
        self.error = None;
        self.list = IrList::Loading;
        let op = IrOp::List(ListQuery {
            sort: ListSort::New,
            page: 0,
            page_size: LIST_SIZE,
            ..ListQuery::default()
        });
        let token = self.worker(factory, wake).submit(op);
        self.pending.insert(token, Pending::List);
        true
    }

    pub(super) fn request_ranking(
        &mut self,
        factory: crate::nonstop_ir::ClientFactory,
        wake: impl Fn() + Send + 'static,
    ) {
        let Some(row) = self.open_row() else {
            return;
        };
        let (id, revision) = (row.summary.id.clone(), row.summary.revision);
        self.ranking = RankingState::Loading;
        let op = IrOp::Ranking { id: id.clone(), revision: Some(revision) };
        let token = self.worker(factory, wake).submit(op);
        self.pending.insert(token, Pending::Ranking { id, revision });
    }

    /// 開いているセットを取り込む（`play` なら、取り込んだあとに始める）。
    pub(super) fn request_import(
        &mut self,
        play: bool,
        factory: crate::nonstop_ir::ClientFactory,
        wake: impl Fn() + Send + 'static,
    ) {
        if self.importing.is_some() {
            return;
        }
        let Some(row) = self.open_row() else {
            return;
        };
        let id = row.summary.id.clone();
        self.error = None;
        self.importing = Some(ImportBusy { play });
        let token = self.worker(factory, wake).submit(IrOp::Get { id });
        self.pending.insert(token, Pending::Import { play });
    }

    /// 通信の結果を受ける。`resolve_rows` は一覧の曲をライブラリと突き合わせ、`import` は取り込む。
    /// 取り込んだあとに始めるときは、そのセットの保存名を返す。
    pub(super) fn poll(
        &mut self,
        now: Instant,
        resolve_rows: impl Fn(Vec<SetSummary>) -> Vec<IrSetRow>,
        import: impl Fn(&crate::ir::nonstop_mix::RemoteSet) -> Result<ImportOutcome, String>,
    ) -> Option<IrAction> {
        let events = self.worker.as_ref().map(IrWorker::poll).unwrap_or_default();
        let mut action = None;
        for event in events {
            let Some(pending) = self.pending.remove(&event.token) else {
                continue;
            };
            match (pending, event.result) {
                (Pending::List, Ok(IrReply::List(page))) => {
                    self.list = IrList::Loaded { rows: resolve_rows(page.sets), at: now };
                }
                (Pending::List, Err(error)) => self.list = IrList::Failed(error),
                (Pending::Ranking { id, revision }, result) => {
                    // 詳細を閉じた・別のセットを開いたあとの結果は捨てる
                    let still_open = self.open_row().is_some_and(|row| {
                        row.summary.id == id && row.summary.revision == revision
                    });
                    if still_open {
                        self.ranking = match result {
                            Ok(IrReply::Ranking(list)) => RankingState::Loaded(list),
                            Ok(_) => RankingState::Idle,
                            Err(error) => RankingState::Failed(error),
                        };
                    }
                }
                (Pending::Import { play }, Ok(IrReply::Get(remote))) => {
                    self.importing = None;
                    match import(&remote) {
                        Ok(outcome) => {
                            let (set_id, missing) = match outcome {
                                ImportOutcome::Imported { set_id, missing } => {
                                    (set_id, Some(missing))
                                }
                                ImportOutcome::AlreadyImported { set_id } => (set_id, None),
                            };
                            self.last_import_missing = missing;
                            if let IrList::Loaded { rows, .. } = &mut self.list
                                && let Some(row) = rows.iter_mut().find(|r| {
                                    r.summary.id == remote.id
                                        && r.summary.revision == remote.revision
                                })
                            {
                                row.imported_as = Some(set_id.clone());
                            }
                            if play {
                                action = Some(IrAction::Play { set_id });
                            }
                        }
                        Err(message) => {
                            tracing::warn!(%message, "front ir: import failed");
                            self.error = Some(NonstopIrError::Local(message));
                        }
                    }
                }
                (Pending::Import { .. }, Err(error)) => {
                    self.importing = None;
                    self.error = Some(error);
                }
                _ => tracing::warn!("front ir: unexpected reply"),
            }
        }
        action
    }

    pub(super) fn is_busy(&self) -> bool {
        self.importing.is_some()
    }
}

use super::*;

impl WinitApp {
    fn front_ir_wake(&self) -> impl Fn() + Send + 'static + use<> {
        let proxy = self.event_proxy.clone();
        move || {
            let _ = proxy.send_event(AppUserEvent::NonstopEditorAnalysis);
        }
    }

    fn front_ir_factory(&self) -> crate::nonstop_ir::ClientFactory {
        crate::nonstop_ir::production_factory(self.boot.profile_paths.root_dir.clone())
    }

    /// 「IR のセット」へ入る。前の一覧が1分以内ならそれを使い、そうでなければ問い合わせる。
    pub(super) fn enter_ir_sets(&mut self) {
        let (wake, factory) = (self.front_ir_wake(), self.front_ir_factory());
        self.front.ir.request_list(Instant::now(), false, factory, wake);
        self.front.show_ir_sets();
        self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
    }

    pub(super) fn open_ir_set(&mut self, index: usize) {
        if index >= self.front.ir.rows().len() {
            return;
        }
        self.front.show_ir_detail(index);
        let (wake, factory) = (self.front_ir_wake(), self.front_ir_factory());
        self.front.ir.request_ranking(factory, wake);
        self.play_system_sound(crate::system_sound::SoundType::FolderOpen);
    }

    /// 開いている IR のセットを取り込む。持っている版は取り込み直さず、そのまま遊ぶ。
    pub(super) fn run_ir_set(&mut self, play: bool) {
        if self.integrations.arena.is_open() {
            self.front.set_notice("front-mode-nonstop-arena");
            return;
        }
        if let Some(set_id) = self.front.ir.open_row().and_then(|row| row.imported_as.clone()) {
            if play {
                self.play_imported_ir_set(&set_id);
            }
            return;
        }
        let (wake, factory) = (self.front_ir_wake(), self.front_ir_factory());
        self.front.ir.request_import(play, factory, wake);
    }

    fn play_imported_ir_set(&mut self, set_id: &str) {
        tracing::info!(set_id, "starting an imported BMS-IR nonstop mix");
        self.front.leave();
        self.start_saved_nonstop_mix(set_id, false);
    }

    /// IR の通信の結果を受ける（毎フレーム）。取り込んで遊ぶ指示なら始める。
    pub(super) fn pump_front_ir(&mut self) {
        let sets_dir = self.boot.profile_paths.nonstop_mix_sets_dir();
        let action = {
            let library = &self.boot.library_db;
            let paths = &self.boot.profile_paths;
            self.front.ir.poll(
                Instant::now(),
                |sets| resolve_rows(library, &sets_dir, sets),
                |remote| {
                    crate::nonstop_ir::import_remote_set(
                        paths,
                        library,
                        remote,
                        crate::nonstop_editor::host::now_ms(),
                    )
                },
            )
        };
        if let Some(IrAction::Play { set_id }) = action {
            self.play_imported_ir_set(&set_id);
        }
    }
}

/// 一覧の曲をライブラリと突き合わせ、取り込み済みの版に印を付ける。
fn resolve_rows(
    library: &crate::storage::library_db::LibraryDatabase,
    sets_dir: &std::path::Path,
    sets: Vec<SetSummary>,
) -> Vec<IrSetRow> {
    let shas: Vec<String> =
        sets.iter().flat_map(|s| s.tracks.iter().map(|t| t.sha256.to_ascii_lowercase())).collect();
    let found = crate::nonstop_editor::library::lookup(library, &shas);
    sets.into_iter()
        .map(|summary| {
            let have = summary
                .tracks
                .iter()
                .map(|t| found.contains_key(&t.sha256.to_ascii_lowercase()))
                .collect();
            let imported_as =
                crate::nonstop_ir::find_imported(sets_dir, &summary.id, summary.revision);
            IrSetRow { summary, have, imported_as }
        })
        .collect()
}

#[cfg(test)]
mod tests;
