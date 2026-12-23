//! プレイ中の手元映像の一時録画の管理（アプリ側）。
//!
//! 録画そのもの（エンコードと書き込み）は `bmz-camera` の専用スレッドが行う。ここは
//! 「いつ始めて、いつ止めて、いつ捨てるか」だけを決める。gameplay スレッドと音声には関わらず、
//! window スレッドが毎フレーム最新フレームを渡すだけ（待たない）。
//!
//! 流れ: READY が始まったら録り始め、結果画面へ入ったら止めて保持し、結果画面を出たら捨てる。
//! 再試行・次のプレイ・選曲へ戻る・アプリ終了でも捨てる（`Drop` が一時ファイルを消す）。
//!
//! 空きが残しておく量（[`crate::disk_space::HANDCAM_RESERVE_BYTES`]）を下回るなら録らない。
//! スコアの保存が容量不足で失敗したら、録画を捨ててやり直す（[`save_with_space_retry`]）。
//! 録れなかったことは [`RecordingNotice`] として、プレイ画面を出たあとに知らせる。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bmz_camera::{
    CameraFrame, HandcamRecorder, RecorderConfig, RecordingFile, SpaceGuard, StopReason,
};
use serde::{Deserialize, Serialize};

use crate::config::hand_camera::HandCameraConfig;

/// 動画出力へ渡す手元の映像。録画ファイルと、重ねるときの見た目（表示設定と同じ）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandCameraExport {
    pub path: PathBuf,
    pub config: HandCameraConfig,
}

/// これより長く映像が途切れた所は、手元なしで続ける。
pub const EXPORT_MAX_GAP_US: i64 = 1_000_000;

/// 一時ファイルを置くフォルダ（データフォルダ内）。
pub fn temp_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("tmp")
}

/// 画面の種類。録画に関係する区別だけ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingView {
    Play,
    Result,
    Other,
}

/// 1フレーム分の入力。
#[derive(Debug, Clone, Copy)]
pub struct RecordingTick {
    pub view: RecordingView,
    /// 設定が録画ONで、このプレイが録画の対象か（単曲の手動プレイ）。
    pub wanted: bool,
    /// READY 以降か（ロード中は false）。
    pub ready: bool,
    /// 譜面の開始を0とした今の時刻（μs）。READY 中は負になる。
    pub chart_time_us: i64,
}

/// 録画できなかったことのお知らせ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingNotice {
    /// 空きが足りず、録画を始めなかった。
    NotStarted,
    /// 空きが少なくなり、途中で止めた。そこまでの録画は残る。
    Stopped,
    /// 空きが足りず、録画を捨てた。
    Discarded,
}

impl RecordingNotice {
    pub fn message_key(self) -> &'static str {
        match self {
            Self::NotStarted => "toast-hand-camera-record-not-started",
            Self::Stopped => "toast-hand-camera-record-stopped",
            Self::Discarded => "toast-hand-camera-record-discarded",
        }
    }

    fn from_stop(reason: StopReason, has_frames: bool) -> Self {
        match reason {
            StopReason::LowSpace if has_frames => Self::Stopped,
            StopReason::LowSpace => Self::NotStarted,
            StopReason::WriteFailed => Self::Discarded,
        }
    }
}

enum State {
    Idle,
    /// 保存のために捨てた。このプレイでは録り直さない。
    Suppressed {
        last_time_us: i64,
    },
    Recording {
        recorder: HandcamRecorder,
        last_time_us: i64,
    },
    /// 結果画面で保持している録画。
    Kept(RecordingFile),
}

pub struct HandCameraRecording {
    state: State,
    config: RecorderConfig,
    dir: PathBuf,
    start_error_logged: bool,
    guard: Option<SpaceGuard>,
    notice: Option<RecordingNotice>,
}

/// 時刻が1秒以上戻ったら、別のプレイ（再試行）が始まったとみなす。
const REWIND_RESTART_US: i64 = 1_000_000;

impl HandCameraRecording {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            state: State::Idle,
            config: RecorderConfig::default(),
            dir,
            start_error_logged: false,
            guard: None,
            notice: None,
        }
    }

    /// 空きを残して録る。
    pub fn with_space_guard(mut self, guard: SpaceGuard) -> Self {
        self.guard = Some(guard);
        self
    }

    /// まだ知らせていないお知らせを受け取る。プレイ画面の外で呼ぶ。
    pub fn take_notice(&mut self) -> Option<RecordingNotice> {
        self.notice.take()
    }

    /// 保存の空きを作るために、録りかけか保持中の録画を捨てる。捨てるものがあれば `true`。
    pub fn discard_for_space(&mut self) -> bool {
        let next = match &self.state {
            State::Recording { last_time_us, .. } => {
                State::Suppressed { last_time_us: *last_time_us }
            }
            State::Kept(_) => State::Idle,
            State::Idle | State::Suppressed { .. } => return false,
        };
        self.state = next;
        self.notice = Some(RecordingNotice::Discarded);
        true
    }

    /// 起動時に、落ちて残った一時ファイルを片付ける。別スレッドで行う。
    pub fn spawn_startup_cleanup(dir: PathBuf) {
        let _ = std::thread::Builder::new().name("bmz-handcam-cleanup".into()).spawn(move || {
            let removed = bmz_camera::cleanup_stale(&dir);
            if removed > 0 {
                tracing::info!(removed, "手元の一時録画の残りを片付けました");
            }
        });
    }

    pub fn set_config(&mut self, config: RecorderConfig) {
        self.config = config;
    }

    /// 録りかけも保持中も捨てる（アプリ終了時）。
    pub fn discard(&mut self) {
        self.state = State::Idle;
    }

    pub fn is_recording(&self) -> bool {
        matches!(self.state, State::Recording { .. })
    }

    /// 結果画面で保持している録画があるか。
    pub fn has_kept(&self) -> bool {
        matches!(self.state, State::Kept(_))
    }

    /// 保持している録画を受け取る（動画出力のキューが持つ）。
    pub fn take_kept(&mut self) -> Option<RecordingFile> {
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Kept(file) => Some(file),
            other => {
                self.state = other;
                None
            }
        }
    }

    /// 毎フレーム呼ぶ。`frame` は最新の映像と、その映像が撮れてからの経過μs。
    pub fn update(&mut self, tick: RecordingTick, frame: Option<(&Arc<CameraFrame>, i64)>) {
        let state = std::mem::replace(&mut self.state, State::Idle);
        self.state = self.step(state, tick, frame);
    }

    fn step(
        &mut self,
        state: State,
        tick: RecordingTick,
        frame: Option<(&Arc<CameraFrame>, i64)>,
    ) -> State {
        match (state, tick.view) {
            // 結果画面を出たら捨てる。
            (State::Kept(file), RecordingView::Result) => State::Kept(file),
            (State::Kept(_), _) => self.step(State::Idle, tick, frame),
            // 結果画面へ入った: 止めて保持する。
            (State::Recording { recorder, .. }, RecordingView::Result) => {
                let (file, stopped) = recorder.finish_with_stop();
                if let Some(reason) = stopped {
                    self.notice = Some(RecordingNotice::from_stop(reason, file.is_some()));
                }
                file.map_or(State::Idle, State::Kept)
            }
            // 選曲へ戻った・中断した: 捨てる。
            (State::Recording { recorder, .. }, RecordingView::Other) => {
                if let Some(reason) = recorder.stop_reason() {
                    self.notice = Some(RecordingNotice::from_stop(reason, false));
                }
                State::Idle
            }
            // 保存のために捨てたプレイが終わった・やり直された。
            (State::Suppressed { last_time_us }, RecordingView::Play)
                if tick.ready && tick.chart_time_us + REWIND_RESTART_US >= last_time_us =>
            {
                State::Suppressed { last_time_us: tick.chart_time_us }
            }
            (State::Suppressed { .. }, _) => self.step(State::Idle, tick, frame),
            (State::Recording { mut recorder, last_time_us }, RecordingView::Play) => {
                // 再試行・設定OFF・対象外になった。録りかけを捨て、必要なら新しく始める。
                let restart = !tick.wanted
                    || !tick.ready
                    || tick.chart_time_us + REWIND_RESTART_US < last_time_us;
                if restart {
                    drop(recorder);
                    return self.step(State::Idle, tick, frame);
                }
                if let Some((frame, age_us)) = frame {
                    recorder.push(frame, tick.chart_time_us - age_us);
                }
                State::Recording { recorder, last_time_us: tick.chart_time_us }
            }
            (State::Idle, RecordingView::Play) if tick.wanted && tick.ready => match self.start() {
                Some(mut recorder) => {
                    if let Some((frame, age_us)) = frame {
                        recorder.push(frame, tick.chart_time_us - age_us);
                    }
                    State::Recording { recorder, last_time_us: tick.chart_time_us }
                }
                None => State::Idle,
            },
            (State::Idle, _) => State::Idle,
        }
    }

    fn start(&mut self) -> Option<HandcamRecorder> {
        let started = match &self.guard {
            Some(guard) => HandcamRecorder::start_guarded(&self.dir, self.config, guard.clone()),
            None => HandcamRecorder::start(&self.dir, self.config),
        };
        match started {
            Ok(recorder) => {
                // 前の録画のお知らせは、新しく録り始めたら出さない。
                self.notice = None;
                Some(recorder)
            }
            Err(error) => {
                if error.kind() == std::io::ErrorKind::StorageFull {
                    self.notice = Some(RecordingNotice::NotStarted);
                }
                if !std::mem::replace(&mut self.start_error_logged, true) {
                    tracing::warn!(%error, "手元の一時録画を始められません。録画せずに続けます");
                }
                None
            }
        }
    }
}

/// `save` が空き容量の不足で失敗したら、`release` で場所を空けて、もう一度だけ保存する。
/// `release` は、空けるものが無いか原因が違うときに `false` を返す。
pub fn save_with_space_retry<T>(
    mut save: impl FnMut() -> anyhow::Result<T>,
    release: impl FnOnce(&anyhow::Error) -> bool,
) -> anyhow::Result<T> {
    match save() {
        Err(error) if release(&error) => {
            tracing::warn!(%error, "空き容量が足りないので、手元の録画を捨てて保存し直します");
            save()
        }
        result => result,
    }
}

#[cfg(test)]
mod tests;
