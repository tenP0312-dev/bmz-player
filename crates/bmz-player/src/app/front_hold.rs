//! モード選択とその先の一覧（とコントローラーのクイックメニュー）の長押し。
//!
//! 上下に割り当てた入力（デジタルの皿・鍵盤・矢印キー）を押している間、選曲の長押しと同じ
//! 時間・間隔でカーソルを動かし続ける。OS のキーリピートは使わない。
//! 離した通知が届かなくても止まるように、始めた入力が物理的に押されているかを毎フレーム見る。

use super::front_menu::{FrontInput, FrontStage};
use super::quick_menu::{QuickMenuInput, QuickMenuPage};
use super::*;

/// 長押しを始めた場所。ここから変わったら止める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HoldTarget {
    List(FrontStage),
    QuickMenu(QuickMenuPage),
    DailyResult,
}

#[derive(Debug)]
struct Repeat {
    target: HoldTarget,
    input: FrontInput,
    source: InputSource,
    started_at: Instant,
    last_at: Instant,
}

#[derive(Debug, Default)]
pub(super) struct FrontHold {
    repeat: Option<Repeat>,
    /// モード選択の偶数鍵の長押し（[`super::front_menu::BlackKeyHold`]）を始めた入力。
    pub(super) black_source: Option<InputSource>,
}

impl FrontHold {
    /// 上下の入力を押した。後から押した入力が優先する。
    fn start(&mut self, target: HoldTarget, input: FrontInput, source: InputSource, now: Instant) {
        self.repeat = Some(Repeat { target, input, source, started_at: now, last_at: now });
    }

    /// 今のフレームで繰り返す操作。場所が変わった・入力を離したときは、長押しを捨てる。
    fn poll(
        &mut self,
        active: impl FnOnce(HoldTarget) -> bool,
        held: impl FnOnce(&InputSource) -> bool,
        now: Instant,
        delay: Duration,
        interval: Duration,
    ) -> Option<(HoldTarget, FrontInput)> {
        let repeat = self.repeat.as_mut()?;
        if !active(repeat.target) || !held(&repeat.source) {
            self.repeat = None;
            return None;
        }
        if now.saturating_duration_since(repeat.started_at) < delay
            || now.saturating_duration_since(repeat.last_at) < interval
        {
            return None;
        }
        repeat.last_at = now;
        Some((repeat.target, repeat.input))
    }
}

impl WinitApp {
    /// 一覧の画面で `input` を受けたあとに呼ぶ。`stage` は受ける前の画面。
    pub(super) fn start_front_list_hold(
        &mut self,
        stage: Option<FrontStage>,
        input: FrontInput,
        source: Option<&InputSource>,
    ) {
        let (Some(stage), Some(source)) = (stage, source) else {
            return;
        };
        if !matches!(input, FrontInput::Up | FrontInput::Down)
            || !stage.is_list()
            || self.front.stage() != Some(stage)
        {
            return;
        }
        self.front.hold.start(HoldTarget::List(stage), input, source.clone(), Instant::now());
    }

    /// コントローラーでクイックメニューを操作したあとに呼ぶ。
    /// キーボードは OS のキーリピートで動くので、ここは通さない。
    pub(super) fn start_quick_menu_hold(
        &mut self,
        input: QuickMenuInput,
        source: Option<&InputSource>,
    ) {
        let Some(page) = self.ui.quick_menu.menu.as_ref().map(|menu| menu.page()) else {
            return;
        };
        self.start_front_hold(HoldTarget::QuickMenu(page), input, source);
    }

    /// 上下の入力なら、`target` での長押しを始める。
    pub(super) fn start_front_hold(
        &mut self,
        target: HoldTarget,
        input: QuickMenuInput,
        source: Option<&InputSource>,
    ) {
        let input = match input {
            QuickMenuInput::Up => FrontInput::Up,
            QuickMenuInput::Down => FrontInput::Down,
            QuickMenuInput::Run | QuickMenuInput::Close => return,
        };
        if let Some(source) = source {
            self.front.hold.start(target, input, source.clone(), Instant::now());
        }
    }

    /// 毎フレーム: 押し続けている上下の入力で、カーソルを動かす。
    pub(super) fn advance_front_hold(&mut self, now: Instant) {
        let usable = self.input_focused()
            && !self.ui.egui.as_ref().is_some_and(|egui| egui.is_menu_visible());
        let stage = self.front.stage();
        let page = self.ui.quick_menu.menu.as_ref().map(|menu| menu.page());
        let delay = select_scroll_repeat_interval(self.select_scroll_duration_low());
        let interval = select_scroll_repeat_interval(self.select_scroll_duration_high());
        let daily = self.daily_result_open();
        let input = &self.input;
        let due = self.front.hold.poll(
            |target| {
                usable
                    && match target {
                        HoldTarget::List(held) => stage == Some(held) && page.is_none() && !daily,
                        HoldTarget::QuickMenu(held) => page == Some(held),
                        HoldTarget::DailyResult => daily,
                    }
            },
            |source| input.source_held(source.device, &source.control),
            now,
            delay,
            interval,
        );
        match due {
            Some((HoldTarget::List(_), front_input)) => {
                self.apply_front_input(front_input);
            }
            Some((HoldTarget::QuickMenu(_), front_input)) => {
                self.apply_quick_menu_input(if front_input == FrontInput::Up {
                    QuickMenuInput::Up
                } else {
                    QuickMenuInput::Down
                });
            }
            Some((HoldTarget::DailyResult, front_input)) => {
                self.apply_daily_result_input(if front_input == FrontInput::Up {
                    QuickMenuInput::Up
                } else {
                    QuickMenuInput::Down
                });
            }
            None => {}
        }
    }

    /// 偶数鍵の長押しを始めた入力を、まだ物理的に押しているか。
    pub(super) fn front_black_source_held(&self) -> bool {
        self.front
            .hold
            .black_source
            .as_ref()
            .is_some_and(|source| self.input.source_held(source.device, &source.control))
    }
}

#[cfg(test)]
mod tests;
