//! 取得ワーカー。最新の1フレームだけを保持し、失敗時は映像だけを消して裏で開き直す。

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// 取得するカメラと形式。これが変わったときだけ開き直す。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureSettings {
    pub device_name: String,
    pub device_id: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

/// 1フレーム（RGBA8、行詰め）。
#[derive(Debug)]
pub struct CameraFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// 取得ごとに増える番号。同じ番号なら再アップロード不要。
    pub seq: u64,
    pub captured_at: Instant,
}

/// 再試行と停止判定の時間。既定値は仕様どおり、テストでは短くする。
#[derive(Debug, Clone)]
pub struct CaptureTimings {
    /// 失敗後に開き直すまでの間隔。末尾の値を繰り返す（2→4→8→10秒…）。
    pub retry_delays: Vec<Duration>,
    /// 最後の取得からこれを過ぎたフレームは出さない。
    pub stale_after: Duration,
    /// 起動・読み取りがこれだけ進まなければ中断して開き直す。
    pub stall_timeout: Duration,
}

impl Default for CaptureTimings {
    fn default() -> Self {
        Self {
            retry_delays: [2, 4, 8, 10].map(Duration::from_secs).to_vec(),
            stale_after: Duration::from_secs(1),
            stall_timeout: Duration::from_secs(10),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureStatus {
    /// 開いている最中、または開き直しの待機中。
    Connecting,
    /// 映像を受信している。
    Receiving,
}

/// ワーカーを止める印。実デバイスの待ちもこれで中断される。
#[derive(Debug, Default)]
pub struct StopFlag(AtomicBool);

impl StopFlag {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// 開いたデバイス。`next_frame` は1フレーム取るまで待つ。ワーカースレッドで開いてそこで使い切るため `Send` は要らない。
pub trait FrameSource {
    /// `Ok(None)` はこの回は出せるフレームがなかった。`Err` で開き直す。
    fn next_frame(&mut self) -> Result<Option<CameraFrame>, String>;
}

/// デバイスを開く処理。テストでは差し替える。
pub type Opener = dyn Fn(&CaptureSettings, &CaptureTimings, &Arc<StopFlag>) -> Result<Box<dyn FrameSource>, String>
    + Send
    + Sync;

struct Shared {
    frame: Mutex<Option<Arc<CameraFrame>>>,
    status: AtomicU8,
    seq: AtomicU64,
}

/// 取得ワーカー1つ。Drop で止める。
pub struct CameraCapture {
    settings: CaptureSettings,
    timings: CaptureTimings,
    shared: Arc<Shared>,
    stop: Arc<StopFlag>,
    thread: Option<JoinHandle<()>>,
}

impl CameraCapture {
    pub fn spawn(settings: CaptureSettings, timings: CaptureTimings, opener: Arc<Opener>) -> Self {
        let shared = Arc::new(Shared {
            frame: Mutex::new(None),
            status: AtomicU8::new(0),
            seq: AtomicU64::new(0),
        });
        let stop = Arc::new(StopFlag::default());
        let thread = {
            let (settings, timings, shared, stop) =
                (settings.clone(), timings.clone(), shared.clone(), stop.clone());
            std::thread::Builder::new()
                .name("bmz-camera".into())
                .spawn(move || worker(settings, timings, opener, shared, stop))
                .map_err(|error| tracing::warn!(%error, "手元カメラの取得スレッドを起動できません"))
                .ok()
        };
        Self { settings, timings, shared, stop, thread }
    }

    pub fn settings(&self) -> &CaptureSettings {
        &self.settings
    }

    pub fn status(&self) -> CaptureStatus {
        if self.shared.status.load(Ordering::Relaxed) == 1 {
            CaptureStatus::Receiving
        } else {
            CaptureStatus::Connecting
        }
    }

    /// 最新のフレーム。最後の取得から `stale_after` を過ぎていれば `None`。
    pub fn latest_fresh(&self, now: Instant) -> Option<Arc<CameraFrame>> {
        let frame = self.shared.frame.lock().ok()?.clone()?;
        is_fresh(frame.captured_at, now, self.timings.stale_after).then_some(frame)
    }
}

impl Drop for CameraCapture {
    fn drop(&mut self) {
        self.stop.stop();
        // 実デバイスの待ちは割り込みで中断される。join は待たずに切り離す。
        drop(self.thread.take());
    }
}

/// 古いフレームを出さない判定。
pub fn is_fresh(captured_at: Instant, now: Instant, stale_after: Duration) -> bool {
    now.saturating_duration_since(captured_at) <= stale_after
}

fn worker(
    settings: CaptureSettings,
    timings: CaptureTimings,
    opener: Arc<Opener>,
    shared: Arc<Shared>,
    stop: Arc<StopFlag>,
) {
    let mut failures = 0usize;
    let mut outage_logged = false;
    while !stop.is_stopped() {
        shared.status.store(0, Ordering::Relaxed);
        let reason = match opener(&settings, &timings, &stop) {
            Ok(mut source) => {
                if outage_logged {
                    tracing::info!("手元カメラに接続しました");
                    outage_logged = false;
                }
                failures = 0;
                shared.status.store(1, Ordering::Relaxed);
                let reason = loop {
                    if stop.is_stopped() {
                        break None;
                    }
                    match source.next_frame() {
                        Ok(Some(mut frame)) => {
                            frame.seq = shared.seq.fetch_add(1, Ordering::Relaxed) + 1;
                            if let Ok(mut slot) = shared.frame.lock() {
                                *slot = Some(Arc::new(frame));
                            }
                        }
                        Ok(None) => {}
                        Err(error) => break Some(error),
                    }
                };
                shared.status.store(0, Ordering::Relaxed);
                reason
            }
            Err(error) => Some(error),
        };
        if let Some(reason) = reason
            && !stop.is_stopped()
            && !outage_logged
        {
            tracing::warn!(%reason, "手元カメラを利用できません。映像を消してゲームを続けます");
            outage_logged = true;
        }
        let delay = retry_delay(&timings.retry_delays, failures);
        failures += 1;
        let until = Instant::now() + delay;
        while !stop.is_stopped() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20).min(delay));
        }
    }
}

/// 失敗 `failures` 回目の次の待ち時間。表の末尾を繰り返す。
pub fn retry_delay(delays: &[Duration], failures: usize) -> Duration {
    delays.get(failures).or(delays.last()).copied().unwrap_or(Duration::from_secs(10))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn settings() -> CaptureSettings {
        CaptureSettings {
            device_name: "Cam".into(),
            device_id: String::new(),
            width: 4,
            height: 2,
            fps: 30,
        }
    }

    fn fast() -> CaptureTimings {
        CaptureTimings {
            retry_delays: vec![Duration::from_millis(10), Duration::from_millis(20)],
            stale_after: Duration::from_millis(80),
            stall_timeout: Duration::from_secs(1),
        }
    }

    fn frame() -> CameraFrame {
        CameraFrame { width: 4, height: 2, rgba: vec![7; 32], seq: 0, captured_at: Instant::now() }
    }

    struct Burst(usize);
    impl FrameSource for Burst {
        fn next_frame(&mut self) -> Result<Option<CameraFrame>, String> {
            if self.0 == 0 {
                // 取得が止まった状態を模す。停止指示までは新しいフレームを出さない。
                std::thread::sleep(Duration::from_millis(5));
                return Ok(None);
            }
            self.0 -= 1;
            Ok(Some(frame()))
        }
    }

    fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
        for _ in 0..200 {
            if condition() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn open_failure_does_not_panic_and_retries() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let counter = attempts.clone();
        let opener: Arc<Opener> = Arc::new(move |_, _, _| {
            counter.fetch_add(1, Ordering::Relaxed);
            Err("permission denied".to_string())
        });
        let capture = CameraCapture::spawn(settings(), fast(), opener);
        assert!(wait_until(|| attempts.load(Ordering::Relaxed) >= 3));
        assert!(capture.latest_fresh(Instant::now()).is_none());
        assert_eq!(capture.status(), CaptureStatus::Connecting);
    }

    #[test]
    fn stalled_frame_goes_stale() {
        let opener: Arc<Opener> = Arc::new(|_, _, _| Ok(Box::new(Burst(2))));
        let capture = CameraCapture::spawn(settings(), fast(), opener);
        assert!(wait_until(|| capture.latest_fresh(Instant::now()).is_some()));
        let seq = capture.latest_fresh(Instant::now()).unwrap().seq;
        assert!(seq >= 1);
        assert!(wait_until(|| capture.latest_fresh(Instant::now()).is_none()));
    }

    #[test]
    fn reconnects_after_source_error_and_keeps_newest_frame() {
        let opens = Arc::new(AtomicUsize::new(0));
        let counter = opens.clone();
        struct FailAfterOne(bool);
        impl FrameSource for FailAfterOne {
            fn next_frame(&mut self) -> Result<Option<CameraFrame>, String> {
                if std::mem::replace(&mut self.0, true) {
                    Err("unplugged".into())
                } else {
                    Ok(Some(frame()))
                }
            }
        }
        let opener: Arc<Opener> = Arc::new(move |_, _, _| {
            counter.fetch_add(1, Ordering::Relaxed);
            Ok(Box::new(FailAfterOne(false)))
        });
        let capture = CameraCapture::spawn(settings(), fast(), opener);
        assert!(wait_until(|| opens.load(Ordering::Relaxed) >= 2));
        assert!(wait_until(|| capture.latest_fresh(Instant::now()).is_some_and(|f| f.seq >= 2)));
    }

    #[test]
    fn drop_stops_the_worker() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let counter = attempts.clone();
        let opener: Arc<Opener> = Arc::new(move |_, _, _| {
            counter.fetch_add(1, Ordering::Relaxed);
            Err("x".into())
        });
        drop(CameraCapture::spawn(settings(), fast(), opener));
        std::thread::sleep(Duration::from_millis(100));
        let settled = attempts.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(attempts.load(Ordering::Relaxed), settled);
    }

    #[test]
    fn retry_delays_grow_then_repeat_last() {
        let delays: Vec<_> = [2, 4, 8, 10].map(Duration::from_secs).to_vec();
        let seq: Vec<u64> = (0..6).map(|n| retry_delay(&delays, n).as_secs()).collect();
        assert_eq!(seq, [2, 4, 8, 10, 10, 10]);
    }

    #[test]
    fn freshness_boundary() {
        let t0 = Instant::now();
        let limit = Duration::from_secs(1);
        assert!(is_fresh(t0, t0 + Duration::from_millis(999), limit));
        assert!(!is_fresh(t0, t0 + Duration::from_millis(1001), limit));
    }
}
