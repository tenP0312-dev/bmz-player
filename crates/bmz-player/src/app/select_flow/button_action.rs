//! 選曲のSTART（E1）・SELECT（E2）短押しに割り当てる動作。
//!
//! 動作は profile の `select.start_button_action` / `select_button_action`。
//! 「オプション」以外のときは、押した瞬間にはオプションを開かず、約0.35秒以上の長押しで開く。
//! それより短く離したときだけ割り当てた動作を実行する。START+SELECT の同時押しと、
//! STARTを押しながらの鍵盤は、これまでどおりすぐオプションを開く。
use super::*;
use crate::config::profile_config::SelectButtonAction;

/// この時間以上押し続けたら長押し（オプションを開く）。これより短く離すと短押し。
pub(in crate::app) const SELECT_BUTTON_LONG_PRESS: Duration = Duration::from_millis(350);

/// 1つのボタンの短押し・長押しの判別。
#[derive(Debug, Default)]
pub(in crate::app) struct SelectButtonGesture {
    pressed_at: Option<Instant>,
    long_active: bool,
    /// 同時押しなどで、離すまで短押し・長押しの判別をしない。
    suppressed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum SelectButtonGestureEvent {
    None,
    ShortPress,
}

impl SelectButtonGesture {
    /// ボタンの状態を1回分進める。
    ///
    /// - `delayed`: 割り当てが「オプション」以外（長押しまで待つ）。false なら何も数えない。
    /// - `suppress`: 同時押し等で、離すまでこの押下を判別しない。
    /// - `force_long`: 長押しとして扱う（STARTを押しながら鍵盤を押した）。
    pub(in crate::app) fn update(
        &mut self,
        pressed: bool,
        now: Instant,
        delayed: bool,
        suppress: bool,
        force_long: bool,
    ) -> SelectButtonGestureEvent {
        if !pressed {
            self.suppressed = false;
        }
        if suppress && pressed {
            self.suppressed = true;
        }
        if !delayed || self.suppressed {
            self.cancel();
            return SelectButtonGestureEvent::None;
        }
        if pressed {
            let started = *self.pressed_at.get_or_insert(now);
            if force_long || now.saturating_duration_since(started) >= SELECT_BUTTON_LONG_PRESS {
                self.long_active = true;
            }
            return SelectButtonGestureEvent::None;
        }
        let event = match self.pressed_at {
            Some(started)
                if !self.long_active
                    && now.saturating_duration_since(started) < SELECT_BUTTON_LONG_PRESS =>
            {
                SelectButtonGestureEvent::ShortPress
            }
            _ => SelectButtonGestureEvent::None,
        };
        self.cancel();
        event
    }

    /// 押している間、オプションを開いてよいか（長押しが成立した）。
    pub(in crate::app) fn long_active(&self) -> bool {
        self.long_active
    }

    /// 長押しの成立待ちか（時間経過で状態が変わる）。
    pub(in crate::app) fn waiting(&self) -> bool {
        self.pressed_at.is_some() && !self.long_active
    }

    pub(in crate::app) fn cancel(&mut self) {
        self.pressed_at = None;
        self.long_active = false;
    }
}

/// START / SELECT のうち、オプションパネルを開く判定に使う押下状態。
pub(in crate::app) fn effective_option_holds(
    raw: (bool, bool),
    actions: (SelectButtonAction, SelectButtonAction),
    gestures: (&SelectButtonGesture, &SelectButtonGesture),
    start_with_key: bool,
) -> (bool, bool) {
    if raw.0 && raw.1 {
        return raw;
    }
    let start = raw.0
        && (actions.0 == SelectButtonAction::Option || gestures.0.long_active() || start_with_key);
    let select = raw.1 && (actions.1 == SelectButtonAction::Option || gestures.1.long_active());
    (start, select)
}

#[derive(Debug, Default)]
pub(in crate::app) struct SelectButtonGestures {
    pub(in crate::app) start: SelectButtonGesture,
    pub(in crate::app) select: SelectButtonGesture,
}

impl SelectButtonGestures {
    pub(in crate::app) fn cancel(&mut self) {
        self.start.cancel();
        self.select.cancel();
    }
}

impl WinitApp {
    /// 選曲のSTART / SELECTの短押し・長押しを進め、オプションパネルに使う押下状態を返す。
    /// 短押しが成立していれば、割り当てた動作を実行する。
    pub(super) fn update_select_button_gestures(
        &mut self,
        available: bool,
        now: Instant,
    ) -> (bool, bool) {
        let raw = (self.input.start_held, self.input.select_held);
        let actions = (
            self.boot.profile_config.select.start_button_action,
            self.boot.profile_config.select.select_button_action,
        );
        let chord = raw.0 && raw.1;
        // 使えない間に押し始めたボタンは、離すまで判別しない。
        let blocked = !available;
        let start_with_key = raw.0 && !raw.1 && self.select_lane_key_held();
        let start_event = self.select.button_gestures.start.update(
            raw.0,
            now,
            actions.0 != SelectButtonAction::Option,
            chord || blocked,
            start_with_key,
        );
        let select_event = self.select.button_gestures.select.update(
            raw.1,
            now,
            actions.1 != SelectButtonAction::Option,
            chord || blocked,
            false,
        );
        let holds = effective_option_holds(
            raw,
            actions,
            (&self.select.button_gestures.start, &self.select.button_gestures.select),
            start_with_key,
        );
        if start_event == SelectButtonGestureEvent::ShortPress {
            self.run_select_button_action(actions.0);
        }
        if select_event == SelectButtonGestureEvent::ShortPress {
            self.run_select_button_action(actions.1);
        }
        holds
    }

    /// 鍵盤（レーン）かスクラッチの入力が押されているか。
    fn select_lane_key_held(&self) -> bool {
        self.pressed_scene_controls().any(|control| control.select_lane().is_some())
    }

    fn run_select_button_action(&mut self, action: SelectButtonAction) {
        match action {
            SelectButtonAction::Option => {}
            SelectButtonAction::Difficulty => self.cycle_select_difficulty_by_button(),
            SelectButtonAction::KeyMode => self.cycle_select_mode_filter(1),
        }
    }

    /// 長押し待ちのボタンがあれば、時間経過でオプションパネルを開けるよう判定を進める。
    pub(super) fn tick_select_button_gestures(&mut self) {
        if self.select.button_gestures.start.waiting()
            || self.select.button_gestures.select.waiting()
        {
            self.update_select_option_panel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gesture() -> (SelectButtonGesture, Instant) {
        (SelectButtonGesture::default(), Instant::now())
    }

    fn ms(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn release_before_the_long_press_time_is_a_short_press() {
        let (mut g, t) = gesture();
        assert_eq!(g.update(true, t, true, false, false), SelectButtonGestureEvent::None);
        assert!(!g.long_active());
        assert_eq!(
            g.update(false, ms(t, 349), true, false, false),
            SelectButtonGestureEvent::ShortPress
        );
        assert!(!g.waiting());
    }

    #[test]
    fn holding_to_the_long_press_time_opens_options_and_is_not_a_short_press() {
        let (mut g, t) = gesture();
        g.update(true, t, true, false, false);
        g.update(true, ms(t, 350), true, false, false);
        assert!(g.long_active());
        assert_eq!(g.update(false, ms(t, 900), true, false, false), SelectButtonGestureEvent::None);
        assert!(!g.long_active());
    }

    #[test]
    fn a_release_noticed_late_is_not_a_short_press() {
        let (mut g, t) = gesture();
        g.update(true, t, true, false, false);
        assert_eq!(g.update(false, ms(t, 500), true, false, false), SelectButtonGestureEvent::None);
    }

    #[test]
    fn option_action_never_counts() {
        let (mut g, t) = gesture();
        assert_eq!(g.update(true, t, false, false, false), SelectButtonGestureEvent::None);
        assert!(!g.waiting());
        assert_eq!(g.update(false, ms(t, 50), false, false, false), SelectButtonGestureEvent::None);
    }

    #[test]
    fn a_chord_suppresses_the_gesture_until_release() {
        let (mut g, t) = gesture();
        g.update(true, t, true, false, false);
        assert_eq!(g.update(true, ms(t, 50), true, true, false), SelectButtonGestureEvent::None);
        // The partner is released first; this button is still suppressed.
        assert_eq!(g.update(true, ms(t, 80), true, false, false), SelectButtonGestureEvent::None);
        assert!(!g.long_active());
        assert_eq!(g.update(false, ms(t, 100), true, false, false), SelectButtonGestureEvent::None);
        // The next press counts again.
        g.update(true, ms(t, 200), true, false, false);
        assert_eq!(
            g.update(false, ms(t, 250), true, false, false),
            SelectButtonGestureEvent::ShortPress
        );
    }

    #[test]
    fn a_key_pressed_with_start_opens_options_immediately_and_is_not_a_short_press() {
        let (mut g, t) = gesture();
        g.update(true, t, true, false, false);
        g.update(true, ms(t, 20), true, false, true);
        assert!(g.long_active());
        assert_eq!(g.update(false, ms(t, 60), true, false, false), SelectButtonGestureEvent::None);
    }

    #[test]
    fn option_panel_holds_follow_the_assigned_action() {
        let idle = SelectButtonGesture::default();
        let mut long = SelectButtonGesture::default();
        let t = Instant::now();
        long.update(true, t, true, false, false);
        long.update(true, ms(t, 400), true, false, false);
        let opt = SelectButtonAction::Option;
        let dif = SelectButtonAction::Difficulty;
        // The default keeps the immediate hold.
        assert_eq!(
            effective_option_holds((true, false), (opt, opt), (&idle, &idle), false),
            (true, false)
        );
        assert_eq!(
            effective_option_holds((false, true), (opt, opt), (&idle, &idle), false),
            (false, true)
        );
        // A reassigned button waits for the long press.
        assert_eq!(
            effective_option_holds((true, false), (dif, opt), (&idle, &idle), false),
            (false, false)
        );
        assert_eq!(
            effective_option_holds((true, false), (dif, opt), (&long, &idle), false),
            (true, false)
        );
        assert_eq!(
            effective_option_holds((false, true), (opt, dif), (&idle, &idle), false),
            (false, false)
        );
        // The other button is unaffected, and a key chord or both buttons open immediately.
        assert_eq!(
            effective_option_holds((false, true), (dif, opt), (&idle, &idle), false),
            (false, true)
        );
        assert_eq!(
            effective_option_holds((true, false), (dif, dif), (&idle, &idle), true),
            (true, false)
        );
        assert_eq!(
            effective_option_holds((true, true), (dif, dif), (&idle, &idle), false),
            (true, true)
        );
    }
}
