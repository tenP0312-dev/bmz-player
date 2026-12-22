//! 選んだ譜面の傾向レーダーを、描画スレッドの外で読んで作る。

use std::collections::VecDeque;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use bmz_chart::import::BmsRandomSource;
use bmz_render::scene::ChartRadar;

use crate::storage::library_db::{LibraryDatabase, chart_radar};

const CACHE_LIMIT: usize = 256;
/// スクロール中に通り過ぎる譜面は読まない。
const SELECTION_DELAY: Duration = Duration::from_millis(150);

struct Pending {
    generation: u64,
    chart_id: i64,
    result: Receiver<Result<ChartRadar, String>>,
}

/// 読み込みは同時に 1 件だけ。結果は譜面ごとに覚えるので、別の譜面には出ない。
#[derive(Default)]
pub(super) struct SelectRadarRuntime {
    /// 古い順。読めなかった譜面は `None` で覚え、繰り返し読まない。
    cache: VecDeque<(i64, Option<ChartRadar>)>,
    pending: Option<Pending>,
    selected: Option<(i64, Instant)>,
    generation: u64,
}

impl SelectRadarRuntime {
    /// 曲 DB やプロファイルが変わったときに、覚えた値を捨てる。
    pub(super) fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.cache.clear();
    }

    /// 選択中の譜面の値を返す。まだ無ければ読み込みを始めて `None` を返す。
    pub(super) fn refresh(
        &mut self,
        path: &Path,
        selected: Option<i64>,
        now: Instant,
    ) -> Option<ChartRadar> {
        self.poll();
        let Some(chart_id) = selected else {
            self.selected = None;
            return None;
        };
        let since = match self.selected {
            Some((id, since)) if id == chart_id => since,
            _ => {
                self.selected = Some((chart_id, now));
                now
            }
        };
        if let Some((_, radar)) = self.cache.iter().find(|(id, _)| *id == chart_id) {
            return *radar;
        }
        if self.pending.is_none() && now.saturating_duration_since(since) >= SELECTION_DELAY {
            self.start(path, chart_id);
        }
        None
    }

    fn start(&mut self, path: &Path, chart_id: i64) {
        let path = path.to_owned();
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("select-radar".into()).spawn(move || {
            crate::generated_preview::lower_current_thread_priority();
            let _ = tx.send(load(&path, chart_id).map_err(|error| format!("{error:#}")));
        });
        match spawned {
            Ok(_) => {
                self.pending = Some(Pending { generation: self.generation, chart_id, result: rx });
            }
            Err(error) => {
                tracing::warn!(%error, "failed to start the chart radar worker");
                self.store(chart_id, None);
            }
        }
    }

    fn poll(&mut self) {
        let Some(pending) = &self.pending else { return };
        let result = match pending.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("chart radar worker disconnected".to_string()),
        };
        let (generation, chart_id) = (pending.generation, pending.chart_id);
        self.pending = None;
        if generation != self.generation {
            return;
        }
        let radar = result
            .inspect_err(|error| tracing::warn!(chart_id, %error, "failed to read chart radar"))
            .ok();
        self.store(chart_id, radar);
    }

    fn store(&mut self, chart_id: i64, radar: Option<ChartRadar>) {
        self.cache.push_back((chart_id, radar));
        if self.cache.len() > CACHE_LIMIT {
            self.cache.pop_front();
        }
    }
}

fn load(path: &Path, chart_id: i64) -> anyhow::Result<ChartRadar> {
    let db = LibraryDatabase::open_read_only(path)?;
    // `#RANDOM` は曲の取り込みと同じ固定の分岐で読む。
    let (_, _resolved, import) =
        db.resolve_chart_source_for_play(chart_id, BmsRandomSource::Seed(None), false)?;
    Ok(chart_radar(&import.chart))
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNUSED: &str = "missing-library.db";

    fn deliver(
        runtime: &mut SelectRadarRuntime,
        chart_id: i64,
        generation: u64,
        radar: ChartRadar,
    ) {
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(radar)).unwrap();
        runtime.pending = Some(Pending { generation, chart_id, result: rx });
    }

    #[test]
    fn a_late_result_is_not_shown_for_the_newly_selected_chart() {
        let mut runtime = SelectRadarRuntime::default();
        let now = Instant::now();
        deliver(&mut runtime, 1, 0, [10; 6]);
        assert_eq!(runtime.refresh(Path::new(UNUSED), Some(2), now), None);
        assert_eq!(runtime.refresh(Path::new(UNUSED), Some(1), now), Some([10; 6]));
    }

    #[test]
    fn invalidation_drops_cached_and_in_flight_values() {
        let mut runtime = SelectRadarRuntime::default();
        let now = Instant::now();
        deliver(&mut runtime, 1, 0, [10; 6]);
        assert_eq!(runtime.refresh(Path::new(UNUSED), Some(1), now), Some([10; 6]));
        deliver(&mut runtime, 2, 0, [20; 6]);
        runtime.invalidate();
        assert_eq!(runtime.refresh(Path::new(UNUSED), Some(2), now), None);
        assert!(runtime.cache.is_empty());
    }

    #[test]
    fn loading_waits_until_the_selection_settles() {
        let mut runtime = SelectRadarRuntime::default();
        let now = Instant::now();
        runtime.refresh(Path::new(UNUSED), Some(1), now);
        assert!(runtime.pending.is_none());
        runtime.refresh(Path::new(UNUSED), Some(1), now + SELECTION_DELAY);
        assert!(runtime.pending.is_some());
    }
}
