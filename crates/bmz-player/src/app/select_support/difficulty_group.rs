//! 同曲まとめ（難易度表示「まとめる」）。
//!
//! 曲フォルダ（`folder_path`）と鍵盤モードが同じ所持譜面を1行にまとめ、行の上で難易度を
//! 切り替える。フォルダが空の譜面と、未所持の表エントリはまとめない。
//! 1行の中の並びは、難易度（BEGINNER〜INSANE、それ以外は後ろ）→ レベルの順。

use super::*;
use crate::screens::select_model::{DifficultyGroup, SelectChartRow};
use std::cmp::Ordering;
use std::sync::Arc;

/// 難易度の並び順。1..=5 はそのまま、それ以外（未設定など）は後ろへ回す。
fn difficulty_order(row: &SelectChartRow) -> u8 {
    let code = row.chart.as_ref().map_or(0, |chart| difficulty_code(&chart.difficulty_name));
    if (1..=5).contains(&code) { code } else { 100 }
}

fn level_number(row: &SelectChartRow) -> u32 {
    row.chart.as_ref().and_then(|chart| chart.play_level.trim().parse().ok()).unwrap_or(0)
}

fn compare_variants(a: &SelectChartRow, b: &SelectChartRow) -> Ordering {
    difficulty_order(a)
        .cmp(&difficulty_order(b))
        .then_with(|| level_number(a).cmp(&level_number(b)))
        .then_with(|| compare_case_insensitive(a.display_title(), b.display_title()))
        .then_with(|| a.score_sha256().cmp(&b.score_sha256()))
}

/// まとめる単位。フォルダが空・未所持の譜面は `None`（譜面ごとに1行のまま）。
fn group_key(row: &SelectChartRow) -> Option<(&str, &str)> {
    let chart = row.chart.as_ref()?;
    (!chart.folder_path.is_empty()).then_some((chart.mode.as_str(), chart.folder_path.as_str()))
}

/// 設定の難易度段階に合う譜面の位置。同じ段階があればそれ、無ければ段階より低い中で最も近い難易度、
/// それも無ければ最も低い難易度（先頭）。`variants` は難易度順に並んでいること。
fn stage_index(variants: &[SelectChartRow], stage: u8) -> usize {
    let mut fallback = None;
    for (index, row) in variants.iter().enumerate() {
        let order = difficulty_order(row);
        if order == stage {
            return index;
        }
        if (1..stage).contains(&order) {
            fallback = Some(index);
        }
    }
    fallback.unwrap_or(0)
}

/// 同じ曲の譜面を1行へまとめる。並びは各グループで最初に現れた位置（ソートは呼び出し側で後から掛ける）。
/// 代表は `preferred_chart_id` の譜面（直前に選んでいた譜面）、無ければ難易度段階 `stage` に合う譜面。
pub(in crate::app) fn group_select_difficulties(
    items: &mut Vec<SelectItem>,
    stage: u8,
    preferred_chart_id: Option<i64>,
) {
    type Key = (String, String);
    let key_of = |item: &SelectItem| -> Option<Key> {
        let SelectItem::Chart(row) = item else { return None };
        group_key(row).map(|(mode, folder)| (mode.to_owned(), folder.to_owned()))
    };
    let mut groups = std::collections::HashMap::<Key, Vec<SelectChartRow>>::new();
    for item in items.iter() {
        if let (Some(key), SelectItem::Chart(row)) = (key_of(item), item) {
            groups.entry(key).or_default().push(row.clone());
        }
    }
    if groups.values().all(|variants| variants.len() < 2) {
        return;
    }

    let mut emitted = std::collections::HashSet::<Key>::new();
    let mut grouped = Vec::with_capacity(items.len());
    for item in std::mem::take(items) {
        let Some(key) = key_of(&item) else {
            grouped.push(item);
            continue;
        };
        if emitted.contains(&key) {
            // 同じグループの2行目以降は、最初の行でまとめて出し済み。
            continue;
        }
        if groups.get(&key).is_none_or(|variants| variants.len() < 2) {
            grouped.push(item);
        } else {
            emitted.insert(key.clone());
            let mut variants = groups.remove(&key).unwrap_or_default();
            variants.sort_by(compare_variants);
            let current = preferred_chart_id
                .and_then(|id| {
                    variants.iter().position(|row| {
                        row.chart.as_ref().is_some_and(|chart| chart.chart_id == id)
                    })
                })
                .unwrap_or_else(|| stage_index(&variants, stage));
            grouped.push(SelectItem::Chart(group_row(variants, current)));
        }
    }
    *items = grouped;
}

/// `variants[current]` を代表にした、まとめた行を作る。
fn group_row(variants: Vec<SelectChartRow>, current: usize) -> SelectChartRow {
    let mut row = variants[current].clone();
    row.difficulty_group = Some(Arc::new(DifficultyGroup { variants, current }));
    row
}

/// 代表を `next` へ入れ替えた行。直前の代表に起きた更新（スコア・お気に入りなど）は、
/// 入れ替える前に `variants` へ書き戻す。
fn switch_variant(row: &SelectChartRow, next: usize) -> Option<SelectChartRow> {
    let group = row.difficulty_group.as_ref()?;
    if next >= group.variants.len() || next == group.current {
        return None;
    }
    let mut variants = group.variants.clone();
    let mut previous = row.clone();
    previous.difficulty_group = None;
    variants[group.current] = previous;
    Some(group_row(variants, next))
}

/// 代表の難易度を次へ回す。難易度 → レベルの順で、末尾の次は先頭へ戻る。
/// まとめていない行・譜面が1つだけの行は `None`。
pub(in crate::app) fn cycle_difficulty_variant(row: &SelectChartRow) -> Option<SelectChartRow> {
    let group = row.difficulty_group.as_ref()?;
    switch_variant(row, (group.current + 1) % group.variants.len())
}

/// 別々表示で、選んでいる譜面と同じ曲（鍵盤モードと曲フォルダが同じ）の、難易度順で次の譜面の行番号。
/// 末尾の次は先頭へ戻る。同じ曲の譜面が他に無い・選んでいる行が譜面でないときは `None`。
pub(in crate::app) fn next_difficulty_chart_index(
    items: &[SelectItem],
    selected: usize,
) -> Option<usize> {
    let SelectItem::Chart(current) = items.get(selected)? else { return None };
    let key = group_key(current)?;
    let mut siblings: Vec<(usize, &SelectChartRow)> = items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| match item {
            SelectItem::Chart(row) if group_key(row) == Some(key) => Some((index, row)),
            _ => None,
        })
        .collect();
    if siblings.len() < 2 {
        return None;
    }
    siblings.sort_by(|a, b| compare_variants(a.1, b.1).then(a.0.cmp(&b.0)));
    let position = siblings.iter().position(|(index, _)| *index == selected)?;
    Some(siblings[(position + 1) % siblings.len()].0)
}

/// 指定の難易度（1..=5）の譜面を代表にした行。同じ難易度が複数ならレベルが高い方。
/// その難易度の譜面が無い、またはすでに代表なら `None`。
pub(in crate::app) fn difficulty_variant_for_code(
    row: &SelectChartRow,
    code: u8,
) -> Option<SelectChartRow> {
    let group = row.difficulty_group.as_ref()?;
    let next = group
        .variants
        .iter()
        .enumerate()
        .filter(|(_, variant)| difficulty_order(variant) == code)
        .max_by_key(|&(index, variant)| (level_number(variant), std::cmp::Reverse(index)))
        .map(|(index, _)| index)?;
    switch_variant(row, next)
}

/// 難易度段階 `stage` を、一覧のまとめた行すべてへ当てる（`skip` の行は除く）。
/// 各行の代表は、段階に合う譜面（無ければ段階より低い中で最も近い難易度、それも無ければ最も低い難易度）へ入れ替わる。
/// 行の位置と数は変わらないので、カーソルは今の曲のまま。入れ替えた行があれば `true`。
pub(in crate::app) fn apply_difficulty_stage_to_groups(
    items: &mut [SelectItem],
    stage: u8,
    skip: Option<usize>,
) -> bool {
    let mut changed = false;
    for (index, item) in items.iter_mut().enumerate() {
        if skip == Some(index) {
            continue;
        }
        let SelectItem::Chart(row) = item else { continue };
        let Some(group) = row.difficulty_group.as_ref() else { continue };
        let target = stage_index(&group.variants, stage);
        if let Some(next) = switch_variant(row, target) {
            *row = next;
            changed = true;
        }
    }
    changed
}

/// 代表の難易度の段階（1..=5）。BEGINNER〜INSANE の外（未設定など）は `None`。
pub(in crate::app) fn difficulty_stage_of(row: &SelectChartRow) -> Option<u8> {
    match difficulty_order(row) {
        stage @ 1..=5 => Some(stage),
        _ => None,
    }
}
