//! 終了の確認で「はい」を選んだあとに出す「今日のリザルト」（Issue #319）。
//!
//! 画面は `daily_result_ui` が画面全体に重ねて描き、下の画面の状態は変えない。
//! Escape（偶数鍵・E2・E4）は終了をやめて、そのまま元の画面に戻る。
//! 出している間は、入力をすべてここで受けて、ほかの画面へ流さない。

use std::sync::mpsc::{Receiver, TryRecvError};

use super::front_hold::HoldTarget;
use super::quick_menu::{
    AnalogStepper, QuickMenuInput, quick_menu_input_for, quick_menu_keyboard_input,
};
use super::system_button::classify_system_input;
use super::*;
use crate::config::profile_config::DailyResultChoice;
use crate::daily_result_ui::{
    DailyResultBest, DailyResultChoices, DailyResultPanel, DailyResultRow, DailyResultUiOutput,
};
use crate::storage::daily_result::{DailyChart, DailySummary, day_window, load_daily_summary};

/// 選択肢。カーソルの番号は並び順。
const CHOICES: [DailyResultChoice; 2] =
    [DailyResultChoice::SaveImageAndExit, DailyResultChoice::ExitOnly];
/// 値が分からないときの表示。
const UNKNOWN: &str = "—";

pub(super) struct DailyResultState {
    /// 選択肢を除いた表示内容。
    pub(super) panel: DailyResultPanel,
    pub(super) cursor: usize,
    pub(super) phase: DailyResultPhase,
    pub(super) error: Option<String>,
    analog: AnalogStepper,
    /// 開いた画面。変わったら閉じる。
    view: AppViewState,
}

pub(super) enum DailyResultPhase {
    Choosing,
    /// 次のフレームを、選択肢を除いて撮る。
    CaptureRequested,
    /// 書き出しを待っている。
    Saving(Receiver<Result<(), String>>),
}

/// 書き出しを待った結果。
#[derive(Debug, PartialEq, Eq)]
pub(super) enum SavePoll {
    Waiting,
    Saved,
    Failed(Option<String>),
}

pub(super) fn poll_save(rx: &Receiver<Result<(), String>>) -> SavePoll {
    match rx.try_recv() {
        Ok(Ok(())) => SavePoll::Saved,
        Ok(Err(reason)) => SavePoll::Failed(Some(reason)),
        Err(TryRecvError::Empty) => SavePoll::Waiting,
        // 撮れないまま要求が捨てられた（描画の作り直しなど）。
        Err(TryRecvError::Disconnected) => SavePoll::Failed(None),
    }
}

fn choice_index(choice: DailyResultChoice) -> usize {
    CHOICES.iter().position(|item| *item == choice).unwrap_or(0)
}

impl WinitApp {
    /// 終了の確認を受けたときに呼ぶ。今日のリザルトを出したら true（まだ終了しない）。
    pub(super) fn open_daily_result(&mut self) -> bool {
        if self.viewer_mode || self.viewer_waiting || !self.boot.profile_config.daily_result.show {
            return false;
        }
        let summary = match day_window(now_unix_seconds())
            .and_then(|window| load_daily_summary(&self.boot.profile_paths, &window))
        {
            Ok(summary) => summary,
            Err(error) => {
                tracing::warn!(%error, "failed to summarize today's plays");
                return false;
            }
        };
        if summary.play_count == 0 {
            return false;
        }
        let panel = self.daily_result_panel(&summary);
        self.clear_select_hold();
        self.reset_select_analog_scroll();
        self.select.select_back_hold.clear();
        self.front.black_hold.clear();
        self.ui.daily_result = Some(Box::new(DailyResultState {
            panel,
            cursor: choice_index(self.boot.profile_config.daily_result.last_choice),
            phase: DailyResultPhase::Choosing,
            error: None,
            analog: AnalogStepper::default(),
            view: self.view_state(),
        }));
        self.play_system_sound(crate::system_sound::SoundType::ResultClear);
        self.request_redraw();
        true
    }

    pub(super) fn daily_result_open(&self) -> bool {
        self.ui.daily_result.is_some()
    }

    fn daily_result_choosing(&self) -> bool {
        self.ui
            .daily_result
            .as_ref()
            .is_some_and(|state| matches!(state.phase, DailyResultPhase::Choosing))
    }

    /// 終了をやめて、元の画面に戻る。
    fn close_daily_result(&mut self) {
        if self.ui.daily_result.take().is_some() {
            self.sync_select_holds_from_pressed_controls();
            self.play_system_sound(crate::system_sound::SoundType::FolderClose);
        }
    }

    pub(super) fn apply_daily_result_input(&mut self, input: QuickMenuInput) {
        // 書き出しを待つ間は、操作を受けない。
        if !self.daily_result_choosing() {
            return;
        }
        let Some(state) = self.ui.daily_result.as_mut() else {
            return;
        };
        match input {
            QuickMenuInput::Up | QuickMenuInput::Down => {
                state.cursor = (state.cursor + 1) % CHOICES.len();
                self.play_system_sound(crate::system_sound::SoundType::Scratch);
            }
            QuickMenuInput::Run => {
                let choice = CHOICES[state.cursor];
                self.boot.profile_config.daily_result.last_choice = choice;
                match choice {
                    DailyResultChoice::SaveImageAndExit => {
                        state.error = None;
                        state.phase = DailyResultPhase::CaptureRequested;
                    }
                    DailyResultChoice::ExitOnly => self.ui.daily_result_exit = true,
                }
                self.request_redraw();
            }
            QuickMenuInput::Close => self.close_daily_result(),
        }
    }

    /// 今日のリザルトを出している間のキーボード入力。処理したら true。
    pub(super) fn route_daily_result_keyboard(&mut self, event: &Stroke) -> bool {
        if !self.daily_result_open() {
            return false;
        }
        let control_event = ControlInputEvent::keyboard(event);
        self.input.track_control(&control_event);
        if event.state != ElementState::Pressed {
            return true;
        }
        let input = self.resolve_control_event(control_event);
        let system = classify_system_input(input.scene());
        if let Some(menu_input) = quick_menu_keyboard_input(input.scene().standard(), system)
            // 長押しの繰り返しは `front_hold` が出すので、OS の repeat は使わない。
            && !event.repeat
        {
            self.apply_daily_result_input(menu_input);
            self.start_daily_result_hold(menu_input, input.source());
        }
        true
    }

    /// コントローラーのボタン。今日のリザルトを出していれば true。
    pub(super) fn route_daily_result_gamepad(
        &mut self,
        event: &crate::input::gamepad::GamepadButtonEvent,
    ) -> bool {
        if !self.daily_result_open() {
            return false;
        }
        let control_event = ControlInputEvent::gamepad_button(event);
        self.input.track_control(&control_event);
        let input = self.resolve_control_event(control_event);
        let device_event = crate::input::gamepad::to_device_input_event(event);
        let accepted = self.filter_app_input_bounce(device_event).is_some();
        if !accepted || !input.pressed() {
            return true;
        }
        let menu_input = quick_menu_input_for(classify_system_input(input.scene()))
            // アナログ皿の合成ボタンは回転量（route_daily_result_axis_ticks）で動かす。
            .filter(|menu_input| {
                !(input.uses_analog_scroll()
                    && matches!(menu_input, QuickMenuInput::Up | QuickMenuInput::Down))
            });
        if let Some(menu_input) = menu_input {
            self.apply_daily_result_input(menu_input);
            self.start_daily_result_hold(menu_input, input.source());
        }
        true
    }

    /// アナログ皿の回転量。今日のリザルトを出していれば true。
    pub(super) fn route_daily_result_axis_ticks(
        &mut self,
        device: DeviceId,
        axis: &str,
        ticks: i32,
    ) -> bool {
        if !self.daily_result_open() {
            return false;
        }
        let Some(delta) = self.resolve_gamepad_axis_tick(device, axis, ticks).scene_scroll else {
            return true;
        };
        let ticks_per_scroll = self.boot.profile_config.input.analog_ticks_per_scroll.max(1) as i32;
        let idle_after = Duration::from_millis(SELECT_ANALOG_SCROLL_TOLERANCE_MS);
        let Some(state) = self.ui.daily_result.as_mut() else {
            return true;
        };
        let steps = state.analog.push(delta, Instant::now(), ticks_per_scroll, idle_after);
        if steps != 0 {
            self.apply_daily_result_input(if steps < 0 {
                QuickMenuInput::Up
            } else {
                QuickMenuInput::Down
            });
        }
        true
    }

    fn start_daily_result_hold(&mut self, input: QuickMenuInput, source: Option<&InputSource>) {
        if self.daily_result_choosing() {
            self.start_front_hold(HoldTarget::DailyResult, input, source);
        }
    }

    /// egui の1フレームを、今日のリザルトだけで作る。ほかの重ね表示は描かない。
    pub(super) fn run_daily_result_egui_frame(&mut self, window: &Window) {
        let Some(state) = self.ui.daily_result.as_ref() else {
            return;
        };
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let mut panel = state.panel.clone();
        panel.choices =
            matches!(state.phase, DailyResultPhase::Choosing).then(|| DailyResultChoices {
                labels: [text.text("daily-result-save-exit"), text.text("daily-result-exit")],
                cursor: state.cursor,
                hint: text.text("daily-result-hint"),
                error: state.error.clone(),
            });
        let capture = matches!(state.phase, DailyResultPhase::CaptureRequested);
        let coverage = self.boot.profile_config.ui.locale().font_coverage();
        let Some(egui) = self.ui.egui.as_mut() else {
            return;
        };
        let (frame, output) = egui.run_daily_result_frame(window, coverage, &panel);
        self.renderer.set_egui_frame(frame);
        // このあと描くフレーム（選択肢なし）を撮る。
        if capture {
            let rx = self.request_daily_result_screenshot();
            if let Some(state) = self.ui.daily_result.as_mut() {
                match rx {
                    Some(rx) => state.phase = DailyResultPhase::Saving(rx),
                    None => self.fail_daily_result_save(None),
                }
            }
        }
        self.apply_daily_result_output(output);
    }

    fn apply_daily_result_output(&mut self, output: DailyResultUiOutput) {
        if !self.daily_result_choosing() {
            return;
        }
        if let Some(state) = self.ui.daily_result.as_mut()
            && let Some(index) = output.clicked.or(output.hovered)
        {
            state.cursor = index.min(CHOICES.len() - 1);
        }
        if output.clicked.is_some() {
            self.apply_daily_result_input(QuickMenuInput::Run);
        }
    }

    fn fail_daily_result_save(&mut self, reason: Option<String>) {
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let reason = reason.unwrap_or_else(|| text.text("daily-result-save-not-captured"));
        tracing::warn!(%reason, "failed to save the daily result image");
        let mut args = FluentArgs::new();
        args.set("reason", reason);
        if let Some(state) = self.ui.daily_result.as_mut() {
            state.phase = DailyResultPhase::Choosing;
            state.error = Some(text.format("daily-result-save-failed", &args));
        }
        self.request_redraw();
    }

    /// 毎フレーム: 書き出しを見届ける。終了してよくなったら true。
    pub(super) fn tick_daily_result(&mut self) -> bool {
        if std::mem::take(&mut self.ui.daily_result_exit) {
            return true;
        }
        let Some(state) = self.ui.daily_result.as_ref() else {
            return false;
        };
        // 画面が切り替わったら（アリーナの開始など）、終了をやめる。
        if state.view != self.view_state() {
            self.ui.daily_result = None;
            return false;
        }
        let DailyResultPhase::Saving(rx) = &state.phase else {
            return false;
        };
        match poll_save(rx) {
            SavePoll::Waiting => false,
            SavePoll::Saved => true,
            SavePoll::Failed(reason) => {
                self.fail_daily_result_save(reason);
                false
            }
        }
    }

    fn daily_result_panel(&self, summary: &DailySummary) -> DailyResultPanel {
        let text = Localizer::new(self.boot.profile_config.ui.locale());
        let mut names = HashMap::new();
        let mut chart = |sha: [u8; 32]| -> (String, String) {
            names.entry(sha).or_insert_with(|| self.daily_chart_name(sha, &text)).clone()
        };
        let rows = summary
            .charts
            .iter()
            .map(|row| {
                let (title, level) = chart(row.chart_sha256);
                daily_result_row(row, summary.no_updates, title, &level)
            })
            .collect();
        let count = |key: &str, value: u64| {
            let mut args = FluentArgs::new();
            args.set("count", value);
            text.format(key, &args)
        };
        let mut best = |heading: &str, value: Option<(String, [u8; 32])>| {
            let (value, title) = match value {
                Some((value, sha)) => (value, chart(sha).0),
                None => (UNKNOWN.to_string(), String::new()),
            };
            DailyResultBest { heading: text.text(heading), value, title }
        };
        let bests = vec![
            best(
                "daily-result-best-rate",
                summary
                    .best_rate
                    .as_ref()
                    .map(|row| (format!("{:.2}%", row.rate), row.chart_sha256)),
            ),
            best(
                "daily-result-max-combo",
                summary.max_combo.map(|(combo, sha)| (combo.to_string(), sha)),
            ),
            best(
                "daily-result-most-played",
                summary
                    .most_played
                    .as_ref()
                    .map(|most| (count("daily-result-times", most.plays), most.chart_sha256)),
            ),
        ];
        let totals = vec![
            (text.text("daily-result-plays"), summary.play_count.to_string()),
            (text.text("daily-result-clears"), summary.clear_count.to_string()),
            (text.text("daily-result-playtime"), playtime_text(&text, summary.playtime_seconds)),
            (text.text("daily-result-notes"), summary.notes.to_string()),
        ];
        let judges = summary.judges;
        DailyResultPanel {
            title: text.text("daily-result-title"),
            date: summary.date.clone(),
            player: self.boot.profile_config.display_name.clone(),
            totals,
            list_heading: text.text(if summary.no_updates {
                "daily-result-top-rates"
            } else {
                "daily-result-updates"
            }),
            rows,
            more: (summary.more > 0).then(|| count("daily-result-more", summary.more as u64)),
            bests,
            judges: vec![
                ("PGREAT", judges.pgreat),
                ("GREAT", judges.great),
                ("GOOD", judges.good),
                ("BAD", judges.bad),
                ("POOR", judges.poor),
            ],
            fast: summary.fast,
            slow: summary.slow,
            choices: None,
        }
    }

    /// 曲名と難易度。ライブラリに無い曲は、その旨を出す。
    fn daily_chart_name(&self, sha256: [u8; 32], text: &Localizer) -> (String, String) {
        let item = self
            .boot
            .with_primary_library(|db| db.list_charts_by_sha256(sha256))
            .ok()
            .and_then(|items| items.into_iter().next());
        let Some(item) = item else {
            return (text.text("daily-result-unknown-chart"), String::new());
        };
        let title = [item.title.trim(), item.subtitle.trim()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let account = RianTableIdentity::from_ir_config(&self.boot.profile_config.ir);
        let table = self
            .boot
            .with_primary_library(|db| {
                super::difficulty_table_memberships::load_memberships(
                    db,
                    super::difficulty_table_memberships::ChartTableHashes {
                        sha256: Some(sha256),
                        md5: Some(item.md5),
                    },
                    &table_source_order(&self.boot.app_config),
                    account.as_ref().map(RianTableIdentity::source_prefix),
                )
            })
            .ok()
            .map(|memberships| memberships.label(0).to_string())
            .filter(|label| !label.is_empty());
        let level = table.unwrap_or_else(|| chart_level(&item.difficulty_name, &item.play_level));
        (title, level)
    }
}

/// 難易度表に無い曲の難易度（`ANOTHER 12`）。
fn chart_level(difficulty_name: &str, play_level: &str) -> String {
    let name = match bmz_render::plan::skin_difficulty_code(difficulty_name) {
        1 => "BEGINNER",
        2 => "NORMAL",
        3 => "HYPER",
        4 => "ANOTHER",
        5 => "INSANE",
        _ => "LEVEL",
    };
    if play_level.trim().is_empty() {
        String::new()
    } else {
        format!("{name} {}", play_level.trim())
    }
}

fn clear_label(clear: ClearType) -> &'static str {
    match clear {
        ClearType::NoPlay => "NO PLAY",
        ClearType::Failed => "FAILED",
        ClearType::AssistEasy => "ASSIST",
        ClearType::LightAssistEasy => "L-ASSIST",
        ClearType::Easy => "EASY",
        ClearType::Normal => "CLEAR",
        ClearType::Hard => "HARD",
        ClearType::ExHard => "EX-HARD",
        ClearType::FullCombo => "FULL COMBO",
        ClearType::Perfect => "PERFECT",
        ClearType::Max => "MAX",
    }
}

fn clear_color(clear: ClearType) -> egui::Color32 {
    let (r, g, b) = match clear {
        ClearType::NoPlay => (150, 150, 150),
        ClearType::Failed => (220, 80, 80),
        ClearType::AssistEasy | ClearType::LightAssistEasy => (200, 140, 240),
        ClearType::Easy => (140, 225, 130),
        ClearType::Normal => (110, 190, 255),
        ClearType::Hard => (255, 255, 255),
        ClearType::ExHard => (255, 225, 90),
        ClearType::FullCombo | ClearType::Perfect | ClearType::Max => (120, 240, 235),
    };
    egui::Color32::from_rgb(r, g, b)
}

fn daily_result_row(
    row: &DailyChart,
    no_updates: bool,
    title: String,
    level: &str,
) -> DailyResultRow {
    let rule = row.rule.label();
    let detail = [level, rule.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("  ·  ");
    let (lamp, score) = if no_updates {
        (
            Some((clear_label(row.clear).to_string(), clear_color(row.clear))),
            Some(format!("{:.2}%", row.rate)),
        )
    } else if row.is_new {
        let label = match row.lamp {
            Some((_, after)) => format!("NEW  {}", clear_label(after)),
            None => "NEW".to_string(),
        };
        (Some((label, clear_color(row.lamp.map_or(row.clear, |(_, after)| after)))), None)
    } else {
        (
            row.lamp.map(|(before, after)| {
                (format!("{} → {}", clear_label(before), clear_label(after)), clear_color(after))
            }),
            row.score_gain.map(|gain| format!("+{gain}")),
        )
    };
    DailyResultRow { title, detail, lamp, score }
}

fn playtime_text(text: &Localizer, seconds: Option<u64>) -> String {
    let Some(seconds) = seconds else {
        return UNKNOWN.to_string();
    };
    let mut args = FluentArgs::new();
    args.set("hours", seconds / 3600);
    args.set("minutes", seconds / 60 % 60);
    text.format(
        if seconds >= 3600 { "daily-result-duration-hours" } else { "daily-result-duration" },
        &args,
    )
}

#[cfg(test)]
#[path = "daily_result/tests.rs"]
mod tests;
