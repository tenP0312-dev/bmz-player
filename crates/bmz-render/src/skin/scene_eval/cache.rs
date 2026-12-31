//! 頂点を作る入力が前回と同じ Scene の、描画 item の再利用。
//!
//! 時間が進んでも、標本化した値が変わらない Scene は同じ頂点になる。そこで tick ではなく、
//! 標本化した後の [`LeafList`] と、root・スキン寸法・texture を比べる。頂点の生成はこれらと
//! Scene 定義（不変）だけを読む。
//!
//! 変化し続ける Scene の負担を抑えるため、初めて見た入力は標本だけを覚え、同じ入力がもう一度
//! 来たときに item を保存する。変化が続く slot は、しばらく比較そのものをやめる。
//! これらは再利用するかどうかだけを左右し、返す item の内容は変えない。

use std::cell::RefCell;
use std::sync::{Arc, Weak};

use super::{Level, Mask};
use crate::skin::{SceneDocument, SkinRenderItem, SkinTextureId};

/// 描く leaf 1 個。`masks` は [`LeafList::masks`] のうち、この leaf で有効な範囲。
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Leaf {
    pub clip: u32,
    pub instance: u32,
    pub level: Level,
    pub masks: (u32, u32),
}

/// ある tick で Scene を標本化した結果（描画の順）。
#[derive(Default, PartialEq)]
pub(super) struct LeafList {
    pub leaves: Vec<Leaf>,
    pub masks: Vec<Mask>,
}

impl LeafList {
    pub fn clear(&mut self) {
        self.leaves.clear();
        self.masks.clear();
    }

    pub fn push(&mut self, clip: usize, instance: usize, level: &Level, masks: &[Mask]) {
        let start = self.masks.len() as u32;
        self.masks.extend_from_slice(masks);
        self.leaves.push(Leaf {
            clip: clip as u32,
            instance: instance as u32,
            level: *level,
            masks: (start, self.masks.len() as u32),
        });
    }

    pub fn masks_of(&self, leaf: &Leaf) -> &[Mask] {
        &self.masks[leaf.masks.0 as usize..leaf.masks.1 as usize]
    }

    fn len(&self) -> usize {
        self.leaves.len() + self.masks.len()
    }
}

/// Scene 定義と標本以外で、頂点に効く入力。
#[derive(Clone, Copy)]
pub(super) struct SceneInputs<'a> {
    pub document: &'a Arc<SceneDocument>,
    /// destination の矩形と角度が決める行列。色は各 leaf の値に含まれる。
    pub root: [f32; 16],
    pub skin_size: (f32, f32),
    pub texture_ids: &'a [Option<SkinTextureId>],
}

struct Entry {
    /// 解放後も領域を保つので、別の Scene 定義が同じアドレスになることはない。
    document: Weak<SceneDocument>,
    root: [f32; 16],
    skin_size: (f32, f32),
    texture_ids: Vec<Option<SkinTextureId>>,
    list: LeafList,
    /// 同じ入力を 2 回見るまでは空。
    items: Vec<SkinRenderItem>,
    /// `items` が持つ頂点の数。
    vertices: usize,
    /// 続けて変化した回数。
    changes: u32,
    /// 比較をやめて直接描く、残りの回数。
    skip: u32,
}

impl Entry {
    /// 同じ Scene を同じ場所へ描いた entry か。
    fn is_slot(&self, inputs: &SceneInputs<'_>) -> bool {
        std::ptr::eq(self.document.as_ptr(), Arc::as_ptr(inputs.document))
            && self.root == inputs.root
    }
}

/// これより頂点の少ない Scene は作り直す方が安く、entry も使わせない。
pub(super) const MIN_CACHED_VERTICES: usize = 192;
/// これより instance 定義の多い Scene は再利用の対象外（毎フレーム変化するときの負担を避ける）。
pub(super) const MAX_CACHED_INSTANCES: usize = 512;
/// 続けてこの回数だけ変化した slot は、[`SKIPPED_DRAWS`] 回のあいだ直接描く。
pub(super) const CHANGE_LIMIT: u32 = 3;
pub(super) const SKIPPED_DRAWS: u32 = 60;
/// entry の数と、全 entry の頂点・leaf（と mask）の合計の上限。
pub(super) const MAX_ENTRIES: usize = 64;
pub(super) const MAX_CACHED_VERTICES: usize = 65_536;
pub(super) const MAX_CACHED_LEAVES: usize = 16_384;

thread_local! {
    /// 使った順（末尾が最新）。
    static CACHE: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}

/// この Scene を比較の対象にするか。変化が続いている slot は `false`。
pub(super) fn should_compare(inputs: &SceneInputs<'_>) -> bool {
    CACHE.with_borrow_mut(|cache| {
        let Some(entry) = cache.iter_mut().find(|entry| entry.is_slot(inputs)) else {
            return true;
        };
        if entry.skip == 0 {
            return true;
        }
        entry.skip -= 1;
        false
    })
}

pub(super) enum Lookup {
    /// 前回の item をそのまま使える。
    Reuse(Vec<SkinRenderItem>),
    /// 入力は前回と同じだが item が無い。作って保存する。
    Unchanged,
    /// 新しい入力。
    Changed,
}

pub(super) fn lookup(inputs: &SceneInputs<'_>, list: &LeafList) -> Lookup {
    CACHE.with_borrow_mut(|cache| {
        let Some(index) = cache.iter().position(|entry| entry.is_slot(inputs)) else {
            return Lookup::Changed;
        };
        let entry = &mut cache[index];
        if entry.skin_size != inputs.skin_size
            || entry.texture_ids != inputs.texture_ids
            || entry.list != *list
        {
            // 古い頂点バッファを、これから作る頂点で使い回せるようにする。
            entry.items.clear();
            entry.vertices = 0;
            return Lookup::Changed;
        }
        if entry.items.is_empty() {
            return Lookup::Unchanged;
        }
        entry.changes = 0;
        let items = entry.items.clone();
        cache[index..].rotate_left(1);
        Lookup::Reuse(items)
    })
}

/// 作り直した結果を覚える。`list` の中身は entry と入れ替わる。
/// 同じ slot の entry は領域ごと使い回し、毎フレーム変化する Scene で確保を増やさない。
pub(super) fn store(
    inputs: &SceneInputs<'_>,
    list: &mut LeafList,
    unchanged: bool,
    items: &[SkinRenderItem],
    vertices: usize,
) {
    CACHE.with_borrow_mut(|cache| {
        let slot = cache.iter().position(|entry| entry.is_slot(inputs));
        if vertices < MIN_CACHED_VERTICES
            || vertices > MAX_CACHED_VERTICES
            || list.len() > MAX_CACHED_LEAVES
        {
            if let Some(index) = slot {
                cache.remove(index);
            }
            return;
        }
        let existing = slot.is_some();
        let mut entry = match slot {
            Some(index) => cache.remove(index),
            None => {
                cache.retain(|entry| entry.document.strong_count() > 0);
                Entry {
                    document: Arc::downgrade(inputs.document),
                    root: inputs.root,
                    skin_size: inputs.skin_size,
                    texture_ids: Vec::new(),
                    list: LeafList::default(),
                    items: Vec::new(),
                    vertices: 0,
                    changes: 0,
                    skip: 0,
                }
            }
        };
        entry.skin_size = inputs.skin_size;
        entry.texture_ids.clear();
        entry.texture_ids.extend_from_slice(inputs.texture_ids);
        std::mem::swap(&mut entry.list, list);
        entry.items.clear();
        entry.vertices = 0;
        if unchanged {
            entry.items.extend_from_slice(items);
            entry.vertices = vertices;
            entry.changes = 0;
        } else if existing {
            entry.changes += 1;
            if entry.changes >= CHANGE_LIMIT {
                // 次に比較するときは、1 回変化すればまた直接描きに戻る。
                entry.changes = CHANGE_LIMIT - 2;
                entry.skip = SKIPPED_DRAWS;
                entry.list.clear();
            }
        }

        let mut total_vertices = entry.vertices + cache.iter().map(|e| e.vertices).sum::<usize>();
        let mut total_leaves = entry.list.len() + cache.iter().map(|e| e.list.len()).sum::<usize>();
        let mut evicted = 0;
        while evicted < cache.len()
            && (cache.len() - evicted >= MAX_ENTRIES
                || total_vertices > MAX_CACHED_VERTICES
                || total_leaves > MAX_CACHED_LEAVES)
        {
            total_vertices -= cache[evicted].vertices;
            total_leaves -= cache[evicted].list.len();
            evicted += 1;
        }
        cache.drain(..evicted);
        cache.push(entry);
    });
}

#[cfg(test)]
pub(super) fn clear() {
    CACHE.with_borrow_mut(Vec::clear);
}

/// entry の数と、頂点の合計。
#[cfg(test)]
pub(super) fn usage() -> (usize, usize) {
    CACHE.with_borrow(|cache| (cache.len(), cache.iter().map(|e| e.vertices).sum()))
}
