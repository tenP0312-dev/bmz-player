//! 編集画面の BMS-IR まわりの状態（公開・公開をやめる・IR で探す・取り込み）。
//!
//! egui を持たない。通信と取り込みは [`IrRequest`] として溜め、`host` が
//! [`crate::nonstop_ir::IrWorker`] で実行して結果を `on_*` で返す。
//! 一覧の問い合わせは世代つきで、古い結果は捨てる。

use bmz_nonstop::ir_recipe::IrShareError;
use bmz_nonstop::{IrLink, IrRecipe};

use crate::ir::nonstop_mix::{ListSort, NonstopIrError, Published, SetSummary};
use crate::nonstop_ir::ImportOutcome;

/// 一覧の1ページの件数。
pub const BROWSE_PAGE_SIZE: u32 = 20;

#[derive(Debug, Clone, PartialEq)]
pub enum IrRequest {
    Browse {
        generation: u64,
        query: String,
        sort: ListSort,
        page: u32,
    },
    /// IR のセットを取得して取り込む。
    Import {
        id: String,
    },
    Publish {
        recipe: Box<IrRecipe>,
        duration_ms: i64,
        id: Option<String>,
    },
    Unpublish {
        id: String,
    },
}

/// 「IR で探す」の1行。`have[i]` は `summary.tracks[i]` をライブラリに持っているか。
#[derive(Debug, Clone, PartialEq)]
pub struct BrowseRow {
    pub summary: SetSummary,
    pub have: Vec<bool>,
    /// 同じ版を取り込み済み。
    pub imported: bool,
}

impl BrowseRow {
    pub fn have_count(&self) -> usize {
        self.have.iter().filter(|h| **h).count()
    }
}

/// 今動いている操作（同時に1つだけ）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Busy {
    Browsing,
    Importing(String),
    Publishing,
    Unpublishing,
}

/// 結果を画面に出す短い通知。
#[derive(Debug, Clone, PartialEq)]
pub enum IrNotice {
    Published {
        revision: u32,
    },
    Unpublished,
    Imported {
        missing: usize,
    },
    AlreadyImported,
    /// 公開できない内容（範囲外の値など）。
    NotShareable(IrShareError),
    Failed(NonstopIrError),
    /// 保存してから公開する。
    SaveFirst,
}

#[derive(Debug)]
pub struct IrUi {
    pub query: String,
    pub sort: ListSort,
    pub page: u32,
    pub rows: Vec<BrowseRow>,
    pub total: u64,
    generation: u64,
    busy: Option<Busy>,
    notice: Option<IrNotice>,
    /// 「公開をやめる」の確認を出している。
    confirm_unpublish: bool,
    /// 公開した直後にセットを保存するために、成功した結び付きを渡す印。
    requested: bool,
}

impl Default for IrUi {
    fn default() -> Self {
        Self {
            query: String::new(),
            sort: ListSort::New,
            page: 0,
            rows: Vec::new(),
            total: 0,
            generation: 0,
            busy: None,
            notice: None,
            confirm_unpublish: false,
            requested: false,
        }
    }
}

impl IrUi {
    pub fn busy(&self) -> Option<&Busy> {
        self.busy.as_ref()
    }

    pub fn is_busy(&self) -> bool {
        self.busy.is_some()
    }

    pub fn notice(&self) -> Option<&IrNotice> {
        self.notice.as_ref()
    }

    pub fn clear_notice(&mut self) {
        self.notice = None;
    }

    pub fn set_notice(&mut self, notice: IrNotice) {
        self.notice = Some(notice);
    }

    pub fn confirm_unpublish(&self) -> bool {
        self.confirm_unpublish
    }

    pub fn ask_unpublish(&mut self) {
        self.confirm_unpublish = true;
    }

    pub fn cancel_unpublish(&mut self) {
        self.confirm_unpublish = false;
    }

    pub fn total_pages(&self) -> u32 {
        let pages = self.total.div_ceil(u64::from(BROWSE_PAGE_SIZE));
        u32::try_from(pages).unwrap_or(u32::MAX).max(1)
    }

    pub fn has_next(&self) -> bool {
        self.page + 1 < self.total_pages()
    }

    /// 開いたときに一度だけ一覧を頼む。
    pub fn needs_first_load(&mut self) -> bool {
        let first = !self.requested;
        self.requested = true;
        first
    }

    /// 一覧の問い合わせを始める。同じ世代の結果だけを受ける。
    pub fn begin_browse(&mut self, page: u32) -> IrRequest {
        self.generation += 1;
        self.page = page;
        self.busy = Some(Busy::Browsing);
        self.notice = None;
        IrRequest::Browse {
            generation: self.generation,
            query: self.query.clone(),
            sort: self.sort,
            page,
        }
    }

    pub fn on_listed(&mut self, generation: u64, total: u64, rows: Vec<BrowseRow>) {
        if generation != self.generation {
            return;
        }
        if self.busy == Some(Busy::Browsing) {
            self.busy = None;
        }
        self.total = total;
        self.rows = rows;
    }

    pub fn begin_import(&mut self, id: &str) -> Option<IrRequest> {
        if self.is_busy() {
            return None;
        }
        self.busy = Some(Busy::Importing(id.to_string()));
        self.notice = None;
        Some(IrRequest::Import { id: id.to_string() })
    }

    pub fn on_imported(&mut self, outcome: &ImportOutcome) {
        self.busy = None;
        self.notice = Some(match outcome {
            ImportOutcome::Imported { missing, .. } => IrNotice::Imported { missing: *missing },
            ImportOutcome::AlreadyImported { .. } => IrNotice::AlreadyImported,
        });
    }

    /// 取り込んだ行に「取り込み済み」の印を付ける。
    pub fn mark_imported(&mut self, ir_id: &str, revision: u32) {
        for row in &mut self.rows {
            if row.summary.id == ir_id && row.summary.revision == revision {
                row.imported = true;
            }
        }
    }

    pub fn begin_publish(
        &mut self,
        plan: &bmz_nonstop::MixPlan,
        duration_ms: i64,
    ) -> Result<IrRequest, IrNotice> {
        if self.is_busy() {
            return Err(IrNotice::Failed(NonstopIrError::Local("busy".into())));
        }
        let recipe = IrRecipe::from_plan(plan).map_err(IrNotice::NotShareable)?;
        // 自分が公開したセットなら、新しい版になる
        let id = plan.ir.as_ref().filter(|l| l.own).map(|l| l.id.clone());
        self.busy = Some(Busy::Publishing);
        self.notice = None;
        Ok(IrRequest::Publish { recipe: Box::new(recipe), duration_ms, id })
    }

    pub fn begin_unpublish(&mut self, id: &str) -> Option<IrRequest> {
        self.confirm_unpublish = false;
        if self.is_busy() {
            return None;
        }
        self.busy = Some(Busy::Unpublishing);
        self.notice = None;
        Some(IrRequest::Unpublish { id: id.to_string() })
    }

    pub fn on_failed(&mut self, error: NonstopIrError) {
        self.busy = None;
        self.notice = Some(IrNotice::Failed(error));
    }

    /// 公開できたとき、セットに持たせる結び付き。
    pub fn on_published(&mut self, published: &Published, identity: String) -> IrLink {
        self.busy = None;
        self.notice = Some(IrNotice::Published { revision: published.revision });
        IrLink { id: published.id.clone(), revision: published.revision, identity, own: true }
    }

    pub fn on_unpublished(&mut self) {
        self.busy = None;
        self.notice = Some(IrNotice::Unpublished);
    }
}

#[cfg(test)]
mod tests {
    use bmz_core::lane::KeyMode;
    use bmz_nonstop::plan::{MixPlan, MixTrack};

    use super::*;

    fn plan() -> MixPlan {
        let mut plan = MixPlan::new("local", KeyMode::K7);
        for n in 1..=2u8 {
            plan.tracks.push(MixTrack::new(format!("{n:02x}").repeat(32)));
        }
        plan
    }

    #[test]
    fn only_the_latest_browse_result_is_applied() {
        let mut ui = IrUi::default();
        let IrRequest::Browse { generation: first, .. } = ui.begin_browse(0) else { panic!() };
        let IrRequest::Browse { generation: second, .. } = ui.begin_browse(0) else { panic!() };
        ui.on_listed(first, 5, vec![]);
        assert_eq!(ui.total, 0);
        assert!(ui.is_busy());
        ui.on_listed(second, 5, vec![]);
        assert_eq!(ui.total, 5);
        assert!(!ui.is_busy());
    }

    #[test]
    fn only_one_operation_runs_at_a_time() {
        let mut ui = IrUi::default();
        assert!(ui.begin_import("a").is_some());
        assert!(ui.begin_import("b").is_none());
        assert!(ui.begin_publish(&plan(), 1000).is_err());
        assert!(ui.begin_unpublish("a").is_none());
    }

    #[test]
    fn publishing_a_new_set_has_no_id_and_a_republish_of_an_owned_one_has_it() {
        let mut ui = IrUi::default();
        let IrRequest::Publish { id, .. } = ui.begin_publish(&plan(), 1000).unwrap() else {
            panic!()
        };
        assert_eq!(id, None);
        let link = ui.on_published(&Published { id: "abc".into(), revision: 1 }, "f".repeat(64));
        assert!(link.own);
        let mut owned = plan();
        owned.ir = Some(link);
        let IrRequest::Publish { id, .. } = ui.begin_publish(&owned, 1000).unwrap() else {
            panic!()
        };
        assert_eq!(id.as_deref(), Some("abc"));
        // 取り込んだだけのセットは、編集しても元のセットの新しい版にはならない
        let mut imported = plan();
        imported.ir =
            Some(IrLink { id: "z".into(), revision: 3, identity: "0".repeat(64), own: false });
        ui.on_failed(NonstopIrError::NotFound);
        let IrRequest::Publish { id, .. } = ui.begin_publish(&imported, 1000).unwrap() else {
            panic!()
        };
        assert_eq!(id, None);
    }

    #[test]
    fn a_set_that_cannot_be_shared_says_why_and_sends_nothing() {
        let mut ui = IrUi::default();
        let mut bad = plan();
        bad.total_scale = 9.0;
        assert!(matches!(
            ui.begin_publish(&bad, 1000),
            Err(IrNotice::NotShareable(IrShareError::TotalScaleOutOfRange(_)))
        ));
        assert!(!ui.is_busy());
    }

    #[test]
    fn paging_follows_the_total() {
        let mut ui = IrUi::default();
        assert_eq!(ui.total_pages(), 1);
        ui.total = 41;
        assert_eq!(ui.total_pages(), 3);
        assert!(ui.has_next());
        ui.page = 2;
        assert!(!ui.has_next());
    }
}
