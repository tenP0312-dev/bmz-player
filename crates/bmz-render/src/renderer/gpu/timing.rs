//! profile ログ用の GPU 時間。frame の encoder の先頭と末尾に timestamp を書き、
//! 結果は数フレーム後に待たずに受け取る。

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// 計測に使う device feature。adapter が両方を持つときだけ計測する。
pub(super) const GPU_TIMING_FEATURES: wgpu::Features =
    wgpu::Features::TIMESTAMP_QUERY.union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);

/// 結果待ちにできる frame の数。空きがない frame は計測しない。
const SLOTS: usize = 4;
/// timestamp 2 個分。
const BYTES: u64 = 16;

const FREE: u8 = 0;
const PENDING: u8 = 1;
const MAPPED: u8 = 2;
const FAILED: u8 = 3;

struct Slot {
    query_set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    staging: wgpu::Buffer,
    state: Arc<AtomicU8>,
}

pub(in crate::renderer) struct GpuTimer {
    slots: Vec<Slot>,
    period_ns: f32,
}

impl GpuTimer {
    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        if !device.features().contains(GPU_TIMING_FEATURES) {
            return None;
        }
        let buffer = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: BYTES,
                usage,
                mapped_at_creation: false,
            })
        };
        let slots = (0..SLOTS)
            .map(|_| Slot {
                query_set: device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("bmz-render frame timestamps"),
                    ty: wgpu::QueryType::Timestamp,
                    count: 2,
                }),
                resolve: buffer(
                    "bmz-render timestamp resolve",
                    wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                ),
                staging: buffer(
                    "bmz-render timestamp readback",
                    wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                ),
                state: Arc::new(AtomicU8::new(FREE)),
            })
            .collect();
        Some(Self { slots, period_ns: queue.get_timestamp_period() })
    }

    /// 届いた結果の合計（µs）と件数。device の poll は呼び出し側が待たずに行う。
    pub(super) fn collect(&mut self) -> (u64, u32) {
        let mut total_us = 0;
        let mut samples = 0;
        for slot in &self.slots {
            match slot.state.load(Ordering::Acquire) {
                MAPPED => {
                    let range = slot.staging.slice(..).get_mapped_range();
                    let (words, _) = range.as_chunks::<8>();
                    let [begin, end] = [words[0], words[1]].map(u64::from_le_bytes);
                    drop(range);
                    slot.staging.unmap();
                    slot.state.store(FREE, Ordering::Release);
                    if let Some(ticks) = end.checked_sub(begin) {
                        total_us += (ticks as f64 * f64::from(self.period_ns) / 1000.0) as u64;
                        samples += 1;
                    }
                }
                FAILED => slot.state.store(FREE, Ordering::Release),
                _ => {}
            }
        }
        (total_us, samples)
    }

    /// 空きがあれば開始の timestamp を書き、その slot を返す。
    pub(super) fn begin(&self, encoder: &mut wgpu::CommandEncoder) -> Option<usize> {
        let index =
            self.slots.iter().position(|slot| slot.state.load(Ordering::Acquire) == FREE)?;
        encoder.write_timestamp(&self.slots[index].query_set, 0);
        Some(index)
    }

    pub(super) fn end(&self, encoder: &mut wgpu::CommandEncoder, index: usize) {
        let slot = &self.slots[index];
        encoder.write_timestamp(&slot.query_set, 1);
        encoder.resolve_query_set(&slot.query_set, 0..2, &slot.resolve, 0);
        encoder.copy_buffer_to_buffer(&slot.resolve, 0, &slot.staging, 0, BYTES);
    }

    /// `end` を含む command buffer を submit した後に呼ぶ。
    pub(super) fn submitted(&self, index: usize) {
        let slot = &self.slots[index];
        slot.state.store(PENDING, Ordering::Release);
        let state = Arc::clone(&slot.state);
        slot.staging.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            state.store(if result.is_ok() { MAPPED } else { FAILED }, Ordering::Release);
        });
    }
}
