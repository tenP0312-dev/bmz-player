//! Arena なしのビルド用の箱。何も持たず、何も起こさない。

use bmz_gameplay::rule::RuleMode;

use super::ArenaScreen;

#[derive(Debug, Default)]
pub struct ArenaSlot {
    _private: (),
}

impl ArenaSlot {
    pub fn is_open(&self) -> bool {
        false
    }

    pub fn set_screen(&mut self, _screen: ArenaScreen) {}

    pub fn close_if_stale(&mut self, _profile_id: &str, _rule_mode: RuleMode) {}

    pub fn sync_select(
        &mut self,
        _library_db: &std::path::Path,
        _selected: impl FnOnce() -> Option<String>,
    ) {
    }

    /// このビルドには Arena が入っていない。モード選択では選べない（`MODE_AVAILABLE`）。
    pub fn enter_mode(
        &mut self,
        _profile_root: &std::path::Path,
        _profile_id: &str,
        _rule_mode: RuleMode,
    ) -> Result<(), &'static str> {
        Err("front-mode-arena-not-in-build")
    }

    pub fn close(&mut self) {}

    pub fn shutdown(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mode_cannot_be_entered_without_the_feature() {
        const { assert!(!crate::arena::MODE_AVAILABLE) };
        let mut slot = ArenaSlot::default();
        assert_eq!(
            slot.enter_mode(std::path::Path::new("."), "p", RuleMode::Lr2Oraja),
            Err("front-mode-arena-not-in-build")
        );
        assert!(!slot.is_open());
    }
}
