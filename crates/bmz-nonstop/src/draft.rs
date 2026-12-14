//! 下書きの自動保存。
//!
//! 編集中のセットを、保存とは別の場所（`nonstopmix/drafts/<id>.json`）へこまめに書く。
//! 保存したセットは書き換えない。保存すると下書きは消える。強制終了などで下書きが残って
//! いれば、次に開くときに「下書きから続ける」を選べる。

use std::path::Path;

use crate::edit::content_differs;
use crate::plan::MixPlan;
use crate::store::{self, StoreError, StoredSet};

pub fn write_draft(drafts_dir: &Path, plan: &MixPlan) -> Result<(), StoreError> {
    store::write_plan(drafts_dir, plan).map(|_| ())
}

/// 下書きを読む。無ければ `Ok(None)`。
pub fn read_draft(drafts_dir: &Path, id: &str) -> Result<Option<MixPlan>, StoreError> {
    let path = store::set_file_path(drafts_dir, id)?;
    if !path.exists() {
        return Ok(None);
    }
    store::read_plan(&path).map(Some)
}

pub fn delete_draft(drafts_dir: &Path, id: &str) -> Result<bool, StoreError> {
    store::delete_plan(drafts_dir, id)
}

/// 残っている下書き（新しい順。読めないものも理由つきで含む）。
pub fn list_drafts(drafts_dir: &Path) -> Result<Vec<StoredSet>, StoreError> {
    store::list_plans(drafts_dir)
}

/// 下書きを「続ける」候補として出すか。保存済みのセットが無い（保存前に止まった）か、
/// 内容が保存済みと違うとき。同じ内容の下書きは出さない。
pub fn needs_recovery(saved: Option<&MixPlan>, draft: &MixPlan) -> bool {
    match saved {
        None => true,
        Some(saved) => content_differs(saved, draft),
    }
}

/// 自動保存のタイミング。最後の編集から `quiet_ms` 経ったら書く。編集が続いても、
/// 最初の未保存の編集から `max_wait_ms` 以内には必ず書く。
#[derive(Debug, Clone, Copy)]
pub struct AutosaveClock {
    quiet_ms: u64,
    max_wait_ms: u64,
    first_dirty: Option<u64>,
    last_edit: u64,
}

impl AutosaveClock {
    pub const fn new(quiet_ms: u64, max_wait_ms: u64) -> Self {
        Self { quiet_ms, max_wait_ms, first_dirty: None, last_edit: 0 }
    }

    /// 編集があった。`now_ms` は単調な時計（起動からの ms など）。
    pub fn note_edit(&mut self, now_ms: u64) {
        self.first_dirty.get_or_insert(now_ms);
        self.last_edit = now_ms;
    }

    /// いま書くべきか。
    pub fn due(&self, now_ms: u64) -> bool {
        let Some(first) = self.first_dirty else {
            return false;
        };
        now_ms.saturating_sub(self.last_edit) >= self.quiet_ms
            || now_ms.saturating_sub(first) >= self.max_wait_ms
    }

    /// 書き終えた。
    pub fn written(&mut self) {
        self.first_dirty = None;
    }

    pub fn is_pending(&self) -> bool {
        self.first_dirty.is_some()
    }
}

#[cfg(test)]
mod tests {
    use bmz_core::lane::KeyMode;

    use super::*;
    use crate::plan::MixTrack;
    use crate::testutil::sha;

    fn plan(id: &str) -> MixPlan {
        let mut plan = MixPlan::new(id, KeyMode::K7);
        plan.tracks.push(MixTrack::new(sha(1)));
        plan
    }

    #[test]
    fn drafts_are_written_read_listed_and_deleted_apart_from_sets() {
        let dir = tempfile::tempdir().unwrap();
        let drafts = dir.path().join("nonstopmix").join("drafts");
        assert_eq!(read_draft(&drafts, "a").unwrap(), None);
        assert!(list_drafts(&drafts).unwrap().is_empty());

        write_draft(&drafts, &plan("a")).unwrap();
        write_draft(&drafts, &plan("b")).unwrap();
        assert_eq!(read_draft(&drafts, "a").unwrap().unwrap().id, "a");
        assert_eq!(list_drafts(&drafts).unwrap().len(), 2);
        assert!(delete_draft(&drafts, "a").unwrap());
        assert!(!delete_draft(&drafts, "a").unwrap());
        assert_eq!(read_draft(&drafts, "a").unwrap(), None);
        assert!(read_draft(&drafts, "../x").is_err());
    }

    #[test]
    fn a_corrupt_draft_is_an_error_not_a_silent_loss() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.json"), "{").unwrap();
        assert!(read_draft(dir.path(), "a").is_err());
    }

    #[test]
    fn recovery_is_offered_only_for_a_real_difference() {
        let saved = plan("a");
        let mut same = saved.clone();
        same.updated_at = 5_000;
        assert!(!needs_recovery(Some(&saved), &same));
        let mut changed = saved.clone();
        changed.tracks[0].gain_db = -3.0;
        assert!(needs_recovery(Some(&saved), &changed));
        assert!(needs_recovery(None, &saved), "never saved: the draft is all there is");
    }

    #[test]
    fn autosave_waits_for_quiet_but_never_longer_than_the_cap() {
        let mut clock = AutosaveClock::new(2_000, 10_000);
        assert!(!clock.due(0) && !clock.is_pending());
        clock.note_edit(1_000);
        assert!(clock.is_pending());
        assert!(!clock.due(2_500));
        assert!(clock.due(3_000));
        // 編集が続くと静かになるのを待つ
        clock.note_edit(2_900);
        assert!(!clock.due(3_000));
        for t in (3_000..11_000).step_by(500) {
            clock.note_edit(t);
        }
        assert!(clock.due(11_000), "the cap forces a write while edits continue");
        clock.written();
        assert!(!clock.due(20_000) && !clock.is_pending());
        clock.note_edit(20_000);
        assert!(clock.due(22_000));
    }
}
