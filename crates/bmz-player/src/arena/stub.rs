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

    pub fn close(&mut self) {}

    pub fn shutdown(&mut self) {}
}
