//! セットの編集操作と、元に戻す / やり直す。
//!
//! 編集画面は [`MixEditor`] の操作だけでセット（[`MixPlan`]）を変える。操作は検査してから
//! 反映し、失敗したときはセットを変えない。連続して同じ値を動かす操作（音量・区間の端・
//! 重なりの長さのドラッグ）は 1 回の履歴にまとめる。
//!
//! つなぎは位置（曲 `i` と `i + 1` の間）で持つ。曲の並べ替えではつなぎが動かない。
//! 曲を足すと、その前（先頭なら後ろ）に既定のつなぎが入り、曲を消すと、その曲の後ろ
//! （最後の曲なら前）のつなぎが消える。

use bmz_core::lane::KeyMode;

use crate::plan::{
    Curve, DEFAULT_BLEND_MS, DEFAULT_FADE_MS, GAIN_DB_MAX, GAIN_DB_MIN, IrLink, JudgeRule,
    MAX_OVERLAP_MS, MAX_TRACKS, MixPlan, MixTrack, MixTransition, TOTAL_SCALE_MAX, TransitionType,
};

/// 元に戻せる回数の上限。
pub const MAX_HISTORY: usize = 200;
pub const MAX_NAME_CHARS: usize = 100;
pub const MAX_DESCRIPTION_CHARS: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("song {0} does not exist")]
    NoSuchTrack(usize),
    #[error("join {0} does not exist")]
    NoSuchJoin(usize),
    #[error("the set already has the most songs ({0})")]
    TooManyTracks(usize),
    #[error("the song's key mode {track:?} differs from the set's {set:?}")]
    KeyModeMismatch { set: KeyMode, track: KeyMode },
    #[error("the range must start at 0 or later and end after its start")]
    InvalidRange,
    #[error("song gain is out of range")]
    GainOutOfRange,
    #[error("TOTAL scale is out of range")]
    TotalScaleOutOfRange,
    #[error("length is out of range")]
    LengthOutOfRange,
    #[error("the chart hand-off must be inside the overlap")]
    HandoffOutsideOverlap,
    #[error("the song is not a valid chart identity")]
    InvalidChart,
}

/// 連続操作をまとめる単位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MergeKey {
    Gain(usize),
    RangeIn(usize),
    RangeOut(usize),
    Overlap(usize),
    Gap(usize),
    Handoff(usize),
    TotalScale,
    Name,
    Description,
}

#[derive(Debug, Clone)]
pub struct MixEditor {
    plan: MixPlan,
    undo: Vec<MixPlan>,
    redo: Vec<MixPlan>,
    last_merge: Option<MergeKey>,
    saved: MixPlan,
}

impl MixEditor {
    /// 保存済み（または新規）のセットを開く。つなぎの数は揃える。
    pub fn new(mut plan: MixPlan) -> Self {
        plan.normalize_transitions();
        Self { saved: plan.clone(), plan, undo: Vec::new(), redo: Vec::new(), last_merge: None }
    }

    /// 下書きから復元する。保存済みとは別物なので、開いた直後から「未保存」になる。
    pub fn from_draft(draft: MixPlan, saved: MixPlan) -> Self {
        let mut editor = Self::new(draft);
        editor.saved = saved;
        editor
    }

    pub fn plan(&self) -> &MixPlan {
        &self.plan
    }

    /// 保存・試聴・通しプレイに渡すセットを取り出す。
    pub fn into_plan(self) -> MixPlan {
        self.plan
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    /// 保存した内容から変わっているか（保存時刻は見ない）。
    pub fn is_dirty(&self) -> bool {
        content_differs(&self.plan, &self.saved)
    }

    /// 保存の直前に呼ぶ。作成・更新の時刻を入れる（履歴には積まない）。
    pub fn stamp(&mut self, now_ms: i64) {
        if self.plan.created_at == 0 {
            self.plan.created_at = now_ms;
        }
        self.plan.updated_at = now_ms;
    }

    /// 保存に成功した後に呼ぶ。
    pub fn mark_saved(&mut self) {
        self.saved = self.plan.clone();
    }

    /// BMS-IR との結び付きを変える（公開した・公開をやめた後）。編集ではないので、履歴にも
    /// 「未保存」にも数えない。
    pub fn set_ir_link(&mut self, link: Option<IrLink>) {
        self.plan.ir = link.clone();
        self.saved.ir = link;
    }

    /// 次の操作を、直前の操作とまとめない（ドラッグの終わり）。
    pub fn break_merge(&mut self) {
        self.last_merge = None;
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        let link = self.plan.ir.clone();
        let mut previous = previous;
        // BMS-IR との結び付きは編集ではないので、元に戻しても外れない。
        previous.ir = link;
        let current = std::mem::replace(&mut self.plan, previous);
        self.redo.push(current);
        self.last_merge = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        let link = self.plan.ir.clone();
        let mut next = next;
        next.ir = link;
        let current = std::mem::replace(&mut self.plan, next);
        self.undo.push(current);
        self.last_merge = None;
        true
    }

    /// 検査して反映する。変わらなかった操作は履歴に積まない（`Ok(false)`）。
    fn apply(
        &mut self,
        key: Option<MergeKey>,
        change: impl FnOnce(&mut MixPlan) -> Result<(), EditError>,
    ) -> Result<bool, EditError> {
        let mut next = self.plan.clone();
        change(&mut next)?;
        next.normalize_transitions();
        if next == self.plan {
            return Ok(false);
        }
        let merging = key.is_some() && key == self.last_merge && !self.undo.is_empty();
        if !merging {
            self.undo.push(self.plan.clone());
            if self.undo.len() > MAX_HISTORY {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.plan = next;
        self.last_merge = key;
        Ok(true)
    }

    // ---- 曲 ----

    /// 曲を `index` の位置に足す（`None` は最後）。最初の曲が、セットの鍵盤モードを決める。
    pub fn add_track(
        &mut self,
        track: MixTrack,
        key_mode: KeyMode,
        index: Option<usize>,
    ) -> Result<bool, EditError> {
        self.apply(None, |plan| {
            if plan.tracks.len() >= MAX_TRACKS {
                return Err(EditError::TooManyTracks(MAX_TRACKS));
            }
            if track.sha256.len() != 64 || !track.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(EditError::InvalidChart);
            }
            if plan.tracks.is_empty() {
                plan.key_mode = key_mode;
            } else if plan.key_mode != key_mode {
                return Err(EditError::KeyModeMismatch { set: plan.key_mode, track: key_mode });
            }
            plan.normalize_transitions();
            let at = index.unwrap_or(plan.tracks.len()).min(plan.tracks.len());
            let mut track = track;
            track.sha256.make_ascii_lowercase();
            plan.tracks.insert(at, track);
            // 新しい曲の前（先頭なら後ろ）に既定のつなぎを入れる
            if plan.tracks.len() >= 2 {
                let join = at.saturating_sub(1).min(plan.transitions.len());
                plan.transitions.insert(join, MixTransition::default());
            }
            Ok(())
        })
    }

    pub fn remove_track(&mut self, index: usize) -> Result<bool, EditError> {
        self.apply(None, |plan| {
            if index >= plan.tracks.len() {
                return Err(EditError::NoSuchTrack(index));
            }
            plan.tracks.remove(index);
            if !plan.transitions.is_empty() {
                let join = if index < plan.transitions.len() { index } else { index - 1 };
                plan.transitions.remove(join.min(plan.transitions.len() - 1));
            }
            Ok(())
        })
    }

    /// 曲 `from` を `to` の位置へ動かす。
    pub fn move_track(&mut self, from: usize, to: usize) -> Result<bool, EditError> {
        self.apply(None, |plan| {
            let len = plan.tracks.len();
            if from >= len {
                return Err(EditError::NoSuchTrack(from));
            }
            if to >= len {
                return Err(EditError::NoSuchTrack(to));
            }
            let track = plan.tracks.remove(from);
            plan.tracks.insert(to, track);
            Ok(())
        })
    }

    /// 使う区間の開始（譜面内の時刻 ms）。
    pub fn set_range_in(&mut self, index: usize, in_ms: i64) -> Result<bool, EditError> {
        self.apply(Some(MergeKey::RangeIn(index)), |plan| {
            let track = plan.tracks.get_mut(index).ok_or(EditError::NoSuchTrack(index))?;
            if in_ms < 0 || track.out_ms.is_some_and(|out| out <= in_ms) {
                return Err(EditError::InvalidRange);
            }
            track.in_ms = in_ms;
            Ok(())
        })
    }

    /// 使う区間の終了。`None` は譜面の最後まで。
    pub fn set_range_out(&mut self, index: usize, out_ms: Option<i64>) -> Result<bool, EditError> {
        self.apply(Some(MergeKey::RangeOut(index)), |plan| {
            let track = plan.tracks.get_mut(index).ok_or(EditError::NoSuchTrack(index))?;
            if out_ms.is_some_and(|out| out <= track.in_ms) {
                return Err(EditError::InvalidRange);
            }
            track.out_ms = out_ms;
            Ok(())
        })
    }

    /// 開始と終了を一度に変える（「使う区間を全体に戻す」など）。
    pub fn set_range(
        &mut self,
        index: usize,
        in_ms: i64,
        out_ms: Option<i64>,
    ) -> Result<bool, EditError> {
        self.apply(None, |plan| {
            let track = plan.tracks.get_mut(index).ok_or(EditError::NoSuchTrack(index))?;
            if in_ms < 0 || out_ms.is_some_and(|out| out <= in_ms) {
                return Err(EditError::InvalidRange);
            }
            track.in_ms = in_ms;
            track.out_ms = out_ms;
            Ok(())
        })
    }

    pub fn set_gain_db(&mut self, index: usize, gain_db: f64) -> Result<bool, EditError> {
        self.apply(Some(MergeKey::Gain(index)), |plan| {
            let track = plan.tracks.get_mut(index).ok_or(EditError::NoSuchTrack(index))?;
            if !(gain_db.is_finite() && (GAIN_DB_MIN..=GAIN_DB_MAX).contains(&gain_db)) {
                return Err(EditError::GainOutOfRange);
            }
            track.gain_db = gain_db;
            Ok(())
        })
    }

    /// 同じ曲の別の差分に替える。区間・音量補正・ロックは引き継ぎ、固定した `#RANDOM` は外す。
    /// 鍵盤モードは同じものだけ（差分の候補を作る側が絞る）。
    pub fn replace_chart(
        &mut self,
        index: usize,
        replacement: MixTrack,
        key_mode: KeyMode,
    ) -> Result<bool, EditError> {
        self.apply(None, |plan| {
            if plan.key_mode != key_mode {
                return Err(EditError::KeyModeMismatch { set: plan.key_mode, track: key_mode });
            }
            if replacement.sha256.len() != 64
                || !replacement.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(EditError::InvalidChart);
            }
            let track = plan.tracks.get_mut(index).ok_or(EditError::NoSuchTrack(index))?;
            let mut next = replacement;
            next.sha256.make_ascii_lowercase();
            next.in_ms = track.in_ms;
            next.out_ms = track.out_ms;
            next.gain_db = track.gain_db;
            next.lock_song = track.lock_song;
            next.lock_range = track.lock_range;
            next.random = None;
            *track = next;
            Ok(())
        })
    }

    /// 固定（おまかせ生成が、この曲をこの位置に保つ）。
    pub fn set_lock_song(&mut self, index: usize, locked: bool) -> Result<bool, EditError> {
        self.apply(None, |plan| {
            plan.tracks.get_mut(index).ok_or(EditError::NoSuchTrack(index))?.lock_song = locked;
            Ok(())
        })
    }

    /// 固定（おまかせ生成が、この曲の使う区間を変えない）。
    pub fn set_lock_range(&mut self, index: usize, locked: bool) -> Result<bool, EditError> {
        self.apply(None, |plan| {
            plan.tracks.get_mut(index).ok_or(EditError::NoSuchTrack(index))?.lock_range = locked;
            Ok(())
        })
    }

    /// 固定（おまかせ生成が、このつなぎを変えない）。
    pub fn set_join_locked(&mut self, join: usize, locked: bool) -> Result<bool, EditError> {
        self.apply(None, |plan| {
            Self::join_mut(plan, join)?.locked = locked;
            Ok(())
        })
    }

    /// おまかせ生成の案を反映する。曲・つなぎ・鍵盤モード・作り方の印だけを替え、保存名・名前・説明・
    /// 作者・判定・TOTAL などは今のセットのまま。1回の操作として元に戻せる。
    pub fn apply_generated(&mut self, generated: &MixPlan) -> Result<bool, EditError> {
        self.apply(None, |plan| {
            plan.key_mode = generated.key_mode;
            plan.tracks = generated.tracks.clone();
            plan.transitions = generated.transitions.clone();
            plan.origin = generated.origin.clone();
            Ok(())
        })
    }

    // ---- つなぎ ----

    fn join_mut(plan: &mut MixPlan, join: usize) -> Result<&mut MixTransition, EditError> {
        plan.transitions.get_mut(join).ok_or(EditError::NoSuchJoin(join))
    }

    /// つなぎの種類。重なり・交代位置は、種類の既定の長さを使っていたときだけ新しい種類の
    /// 既定へ替える（手で決めた長さは保つ）。
    pub fn set_transition_kind(
        &mut self,
        join: usize,
        kind: TransitionType,
    ) -> Result<bool, EditError> {
        self.apply(None, |plan| {
            let t = Self::join_mut(plan, join)?;
            if t.kind == kind {
                return Ok(());
            }
            let old_default = default_overlap(t.kind);
            let was_default = t.overlap_ms == old_default;
            let was_middle = t.handoff_ms == t.overlap_ms / 2;
            t.kind = kind;
            if was_default && let Some(new_default) = default_overlap_opt(kind) {
                t.overlap_ms = new_default;
            }
            if was_middle {
                t.handoff_ms = t.overlap_ms / 2;
            }
            t.handoff_ms = t.handoff_ms.clamp(0, t.overlap_ms);
            Ok(())
        })
    }

    pub fn set_curve(&mut self, join: usize, curve: Curve) -> Result<bool, EditError> {
        self.apply(None, |plan| {
            Self::join_mut(plan, join)?.curve = curve;
            Ok(())
        })
    }

    /// 混ぜる: 重ねる長さ。フェード: 減衰・上昇の長さ。交代位置は重なりの中へ収める。
    pub fn set_overlap_ms(&mut self, join: usize, overlap_ms: i64) -> Result<bool, EditError> {
        self.apply(Some(MergeKey::Overlap(join)), |plan| {
            let t = Self::join_mut(plan, join)?;
            if !(0..=MAX_OVERLAP_MS).contains(&overlap_ms) {
                return Err(EditError::LengthOutOfRange);
            }
            // 真ん中にあった交代位置は、真ん中に付いてくる
            let was_middle = t.handoff_ms == t.overlap_ms / 2;
            t.overlap_ms = overlap_ms;
            if was_middle {
                t.handoff_ms = overlap_ms / 2;
            }
            t.handoff_ms = t.handoff_ms.clamp(0, overlap_ms);
            Ok(())
        })
    }

    /// カット・フェードで曲の間に入れる無音。
    pub fn set_gap_ms(&mut self, join: usize, gap_ms: i64) -> Result<bool, EditError> {
        self.apply(Some(MergeKey::Gap(join)), |plan| {
            let t = Self::join_mut(plan, join)?;
            if !(0..=MAX_OVERLAP_MS).contains(&gap_ms) {
                return Err(EditError::LengthOutOfRange);
            }
            t.gap_ms = gap_ms;
            Ok(())
        })
    }

    /// 譜面の交代位置（次の曲の頭から数える。重なりの中）。
    /// ロングノーツの途中かどうかは見ない（確認の一覧と、概観の選べない範囲が扱う）。
    pub fn set_handoff_ms(&mut self, join: usize, handoff_ms: i64) -> Result<bool, EditError> {
        self.apply(Some(MergeKey::Handoff(join)), |plan| {
            let t = Self::join_mut(plan, join)?;
            if !(0..=t.overlap_ms).contains(&handoff_ms) {
                return Err(EditError::HandoffOutsideOverlap);
            }
            t.handoff_ms = handoff_ms;
            Ok(())
        })
    }

    /// つなぎを丸ごと入れ替える（元に戻す 1 回）。
    pub fn set_transition(
        &mut self,
        join: usize,
        transition: MixTransition,
    ) -> Result<bool, EditError> {
        self.apply(None, |plan| {
            let t = Self::join_mut(plan, join)?;
            if !(0..=MAX_OVERLAP_MS).contains(&transition.overlap_ms)
                || !(0..=MAX_OVERLAP_MS).contains(&transition.gap_ms)
            {
                return Err(EditError::LengthOutOfRange);
            }
            let mut next = transition;
            next.handoff_ms = next.handoff_ms.clamp(0, next.overlap_ms);
            *t = next;
            Ok(())
        })
    }

    // ---- セットの設定 ----

    pub fn set_name(&mut self, name: &str) -> Result<bool, EditError> {
        let name: String = name.chars().take(MAX_NAME_CHARS).collect();
        self.apply(Some(MergeKey::Name), |plan| {
            plan.name = name;
            Ok(())
        })
    }

    pub fn set_description(&mut self, text: &str) -> Result<bool, EditError> {
        let text: String = text.chars().take(MAX_DESCRIPTION_CHARS).collect();
        self.apply(Some(MergeKey::Description), |plan| {
            plan.description = text;
            Ok(())
        })
    }

    pub fn set_judge(&mut self, judge: JudgeRule) -> Result<bool, EditError> {
        self.apply(None, |plan| {
            plan.judge = judge;
            Ok(())
        })
    }

    pub fn set_total_scale(&mut self, scale: f64) -> Result<bool, EditError> {
        self.apply(Some(MergeKey::TotalScale), |plan| {
            if !(scale.is_finite() && scale > 0.0 && scale <= TOTAL_SCALE_MAX) {
                return Err(EditError::TotalScaleOutOfRange);
            }
            plan.total_scale = scale;
            Ok(())
        })
    }

    pub fn set_no_bga(&mut self, no_bga: bool) -> Result<bool, EditError> {
        self.apply(None, |plan| {
            plan.no_bga = no_bga;
            Ok(())
        })
    }
}

const fn default_overlap(kind: TransitionType) -> i64 {
    match kind {
        TransitionType::Blend => DEFAULT_BLEND_MS,
        TransitionType::FadeOut | TransitionType::FadeIn => DEFAULT_FADE_MS,
        TransitionType::Cut => 0,
    }
}

/// 種類を替えたときに使う既定の長さ。カットは長さを使わないので替えない。
const fn default_overlap_opt(kind: TransitionType) -> Option<i64> {
    match kind {
        TransitionType::Cut => None,
        other => Some(default_overlap(other)),
    }
}

/// 名前・説明・内容が同じか（更新時刻は見ない）。
pub(crate) fn content_differs(a: &MixPlan, b: &MixPlan) -> bool {
    let mut a = a.clone();
    let mut b = b.clone();
    a.updated_at = 0;
    b.updated_at = 0;
    a.ir = None;
    b.ir = None;
    a.created_at = 0;
    b.created_at = 0;
    a.normalize_transitions();
    b.normalize_transitions();
    a != b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::sha;

    fn track(n: u8) -> MixTrack {
        let mut t = MixTrack::new(sha(n));
        t.title = format!("song {n}");
        t
    }

    fn editor(n: u8) -> MixEditor {
        let mut editor = MixEditor::new(MixPlan::new("set-1", KeyMode::K7));
        for i in 1..=n {
            editor.add_track(track(i), KeyMode::K7, None).unwrap();
        }
        editor
    }

    fn titles(editor: &MixEditor) -> Vec<String> {
        editor.plan().tracks.iter().map(|t| t.title.clone()).collect()
    }

    #[test]
    fn the_ir_link_is_not_an_edit_and_survives_undo_and_redo() {
        let mut e = editor(2);
        e.mark_saved();
        let link = IrLink { id: "abc".into(), revision: 1, identity: "f".repeat(64), own: true };
        e.set_ir_link(Some(link.clone()));
        // 履歴にも「未保存」にも数えない
        assert!(!e.is_dirty());
        e.set_total_scale(2.0).unwrap();
        assert!(e.is_dirty());
        // 元に戻しても、やり直しても、結び付きは外れない
        assert!(e.undo());
        assert_eq!(e.plan().ir.as_ref(), Some(&link));
        assert!(e.redo());
        assert_eq!(e.plan().ir.as_ref(), Some(&link));
        assert!(e.undo());
        assert!(!e.is_dirty());
        // 外したあとに元へ戻しても、結び付きは戻らない
        e.set_total_scale(3.0).unwrap();
        e.set_ir_link(None);
        assert!(e.undo());
        assert!(e.plan().ir.is_none());
    }

    #[test]
    fn the_first_song_decides_the_key_mode_and_others_must_match() {
        let mut e = MixEditor::new(MixPlan::new("a", KeyMode::K7));
        e.add_track(track(1), KeyMode::K5, None).unwrap();
        assert_eq!(e.plan().key_mode, KeyMode::K5);
        assert_eq!(
            e.add_track(track(2), KeyMode::K7, None),
            Err(EditError::KeyModeMismatch { set: KeyMode::K5, track: KeyMode::K7 })
        );
        assert_eq!(e.plan().tracks.len(), 1, "a refused edit changes nothing");
        assert_eq!(e.undo_depth(), 1);
    }

    #[test]
    fn adding_keeps_one_fewer_transition_than_songs() {
        let mut e = editor(3);
        assert_eq!(e.plan().transitions.len(), 2);
        e.set_transition_kind(0, TransitionType::Cut).unwrap();
        e.add_track(track(9), KeyMode::K7, Some(0)).unwrap();
        assert_eq!(e.plan().transitions.len(), 3);
        assert_eq!(e.plan().transitions[0].kind, TransitionType::Blend, "new default at the head");
        assert_eq!(e.plan().transitions[1].kind, TransitionType::Cut, "the old join moves down");

        let mut e = editor(3);
        e.add_track(track(9), KeyMode::K7, Some(1)).unwrap();
        assert_eq!(e.plan().transitions.len(), 3);
        assert_eq!(titles(&e), ["song 1", "song 9", "song 2", "song 3"]);
    }

    #[test]
    fn invalid_chart_ids_and_overflow_are_refused() {
        let mut e = editor(1);
        assert_eq!(
            e.add_track(MixTrack::new("xyz"), KeyMode::K7, None),
            Err(EditError::InvalidChart)
        );
        let mut full = MixEditor::new(MixPlan::new("a", KeyMode::K7));
        for i in 0..MAX_TRACKS {
            full.add_track(track(i as u8), KeyMode::K7, None).unwrap();
        }
        assert_eq!(
            full.add_track(track(200), KeyMode::K7, None),
            Err(EditError::TooManyTracks(MAX_TRACKS))
        );
    }

    #[test]
    fn removing_a_song_removes_its_following_join() {
        let mut e = editor(3);
        e.set_transition_kind(0, TransitionType::Cut).unwrap();
        e.set_transition_kind(1, TransitionType::FadeOut).unwrap();
        e.remove_track(0).unwrap();
        assert_eq!(titles(&e), ["song 2", "song 3"]);
        assert_eq!(e.plan().transitions.len(), 1);
        assert_eq!(e.plan().transitions[0].kind, TransitionType::FadeOut);

        // 最後の曲を消すと、その前のつなぎが消える
        let mut e = editor(3);
        e.set_transition_kind(1, TransitionType::FadeOut).unwrap();
        e.remove_track(2).unwrap();
        assert_eq!(e.plan().transitions.len(), 1);
        assert_eq!(e.plan().transitions[0].kind, TransitionType::Blend);

        let mut e = editor(1);
        e.remove_track(0).unwrap();
        assert!(e.plan().tracks.is_empty() && e.plan().transitions.is_empty());
        assert_eq!(e.remove_track(0), Err(EditError::NoSuchTrack(0)));
    }

    #[test]
    fn moving_reorders_songs_and_keeps_joins_in_place() {
        let mut e = editor(3);
        e.set_transition_kind(0, TransitionType::Cut).unwrap();
        e.move_track(0, 2).unwrap();
        assert_eq!(titles(&e), ["song 2", "song 3", "song 1"]);
        assert_eq!(e.plan().transitions[0].kind, TransitionType::Cut);
        assert_eq!(e.move_track(0, 0), Ok(false));
        assert_eq!(e.move_track(0, 3), Err(EditError::NoSuchTrack(3)));
    }

    #[test]
    fn range_edits_validate_each_end() {
        let mut e = editor(1);
        e.set_range_out(0, Some(60_000)).unwrap();
        e.set_range_in(0, 10_000).unwrap();
        assert_eq!(e.set_range_in(0, 60_000), Err(EditError::InvalidRange));
        assert_eq!(e.set_range_in(0, -1), Err(EditError::InvalidRange));
        assert_eq!(e.set_range_out(0, Some(10_000)), Err(EditError::InvalidRange));
        e.set_range_out(0, None).unwrap();
        assert_eq!(e.plan().tracks[0].out_ms, None);
        e.set_range(0, 0, Some(5_000)).unwrap();
        assert_eq!((e.plan().tracks[0].in_ms, e.plan().tracks[0].out_ms), (0, Some(5_000)));
        assert_eq!(e.set_range(0, 5_000, Some(5_000)), Err(EditError::InvalidRange));
        assert_eq!(e.set_range_in(4, 0), Err(EditError::NoSuchTrack(4)));
    }

    #[test]
    fn gain_is_range_checked() {
        let mut e = editor(1);
        e.set_gain_db(0, -3.5).unwrap();
        assert_eq!(e.set_gain_db(0, 99.0), Err(EditError::GainOutOfRange));
        assert_eq!(e.set_gain_db(0, f64::NAN), Err(EditError::GainOutOfRange));
        assert_eq!(e.plan().tracks[0].gain_db, -3.5);
    }

    #[test]
    fn replacing_a_chart_keeps_the_range_and_gain_but_drops_the_random_branch() {
        let mut e = editor(2);
        e.set_range(0, 4_000, Some(40_000)).unwrap();
        e.set_gain_db(0, -2.0).unwrap();
        e.plan.tracks[0].random = Some(vec![1]);
        e.plan.tracks[0].lock_range = true;
        let mut alt = track(7);
        alt.title = "song 1 [ANOTHER]".into();
        alt.sha256 = sha(7).to_ascii_uppercase();
        e.replace_chart(0, alt, KeyMode::K7).unwrap();
        let t = &e.plan().tracks[0];
        assert_eq!(t.sha256, sha(7));
        assert_eq!((t.in_ms, t.out_ms, t.gain_db), (4_000, Some(40_000), -2.0));
        assert_eq!(t.random, None);
        assert!(t.lock_range);
        assert_eq!(
            e.replace_chart(0, track(8), KeyMode::K5),
            Err(EditError::KeyModeMismatch { set: KeyMode::K7, track: KeyMode::K5 })
        );
    }

    #[test]
    fn switching_the_kind_swaps_default_lengths_but_keeps_hand_set_ones() {
        let mut e = editor(2);
        e.set_transition_kind(0, TransitionType::FadeOut).unwrap();
        assert_eq!(e.plan().transitions[0].overlap_ms, DEFAULT_FADE_MS);
        assert_eq!(e.plan().transitions[0].handoff_ms, DEFAULT_FADE_MS / 2);
        e.set_transition_kind(0, TransitionType::Blend).unwrap();
        assert_eq!(e.plan().transitions[0].overlap_ms, DEFAULT_BLEND_MS);

        e.set_overlap_ms(0, 5_000).unwrap();
        e.set_transition_kind(0, TransitionType::Cut).unwrap();
        e.set_transition_kind(0, TransitionType::FadeIn).unwrap();
        assert_eq!(e.plan().transitions[0].overlap_ms, 5_000, "a hand-set length survives");
        assert_eq!(e.set_transition_kind(0, TransitionType::FadeIn), Ok(false));
    }

    #[test]
    fn overlap_and_handoff_stay_consistent() {
        let mut e = editor(2);
        e.set_handoff_ms(0, 7_000).unwrap();
        e.set_overlap_ms(0, 4_000).unwrap();
        assert_eq!(e.plan().transitions[0].handoff_ms, 4_000, "pulled inside the new overlap");
        assert_eq!(e.set_handoff_ms(0, 4_001), Err(EditError::HandoffOutsideOverlap));
        assert_eq!(e.set_overlap_ms(0, MAX_OVERLAP_MS + 1), Err(EditError::LengthOutOfRange));
        assert_eq!(e.set_gap_ms(0, -1), Err(EditError::LengthOutOfRange));
        e.set_gap_ms(0, 250).unwrap();
        assert_eq!(e.set_handoff_ms(3, 0), Err(EditError::NoSuchJoin(3)));
        assert!(e.plan().validate().is_empty(), "{:?}", e.plan().validate());

        // 真ん中にあった交代位置は重なりの長さに付いてくる
        let mut e = editor(2);
        e.set_overlap_ms(0, 6_000).unwrap();
        assert_eq!(e.plan().transitions[0].handoff_ms, 3_000);
    }

    #[test]
    fn whole_transition_replace_clamps_the_handoff() {
        let mut e = editor(2);
        let t = MixTransition { overlap_ms: 2_000, handoff_ms: 9_000, ..MixTransition::default() };
        e.set_transition(0, t).unwrap();
        assert_eq!(e.plan().transitions[0].handoff_ms, 2_000);
        let bad = MixTransition { gap_ms: -5, ..MixTransition::default() };
        assert_eq!(e.set_transition(0, bad), Err(EditError::LengthOutOfRange));
    }

    #[test]
    fn settings_are_validated_and_text_is_trimmed_to_a_limit() {
        let mut e = editor(1);
        e.set_judge(JudgeRule::Hard).unwrap();
        e.set_no_bga(true).unwrap();
        e.set_total_scale(1.5).unwrap();
        assert_eq!(e.set_total_scale(0.0), Err(EditError::TotalScaleOutOfRange));
        assert_eq!(e.set_total_scale(TOTAL_SCALE_MAX + 1.0), Err(EditError::TotalScaleOutOfRange));
        assert_eq!(e.set_total_scale(f64::INFINITY), Err(EditError::TotalScaleOutOfRange));
        e.set_name(&"あ".repeat(MAX_NAME_CHARS + 20)).unwrap();
        assert_eq!(e.plan().name.chars().count(), MAX_NAME_CHARS);
        assert_eq!(
            (e.plan().judge, e.plan().no_bga, e.plan().total_scale),
            (JudgeRule::Hard, true, 1.5)
        );
    }

    #[test]
    fn undo_and_redo_walk_through_each_operation() {
        let mut e = editor(2);
        let base = e.undo_depth();
        e.set_transition_kind(0, TransitionType::Cut).unwrap();
        e.remove_track(0).unwrap();
        assert_eq!(e.plan().tracks.len(), 1);
        assert!(e.undo());
        assert_eq!(e.plan().tracks.len(), 2);
        assert_eq!(e.plan().transitions[0].kind, TransitionType::Cut);
        assert!(e.undo());
        assert_eq!(e.plan().transitions[0].kind, TransitionType::Blend);
        assert_eq!(e.undo_depth(), base);
        assert!(e.redo() && e.redo());
        assert_eq!(e.plan().tracks.len(), 1);
        assert!(!e.redo());
        // 新しい操作でやり直しは消える
        e.undo();
        e.set_judge(JudgeRule::Easy).unwrap();
        assert!(!e.can_redo());
    }

    #[test]
    fn undo_on_a_fresh_editor_does_nothing() {
        let mut e = MixEditor::new(MixPlan::new("a", KeyMode::K7));
        assert!(!e.undo() && !e.redo());
        assert!(!e.can_undo() && !e.can_redo());
    }

    #[test]
    fn dragging_one_value_is_one_undo_step_until_the_drag_breaks() {
        let mut e = editor(2);
        let before = e.undo_depth();
        for db in [-1.0, -2.0, -3.0, -4.0] {
            e.set_gain_db(0, db).unwrap();
        }
        assert_eq!(e.undo_depth(), before + 1);
        e.break_merge();
        e.set_gain_db(0, -6.0).unwrap();
        assert_eq!(e.undo_depth(), before + 2);
        e.undo();
        assert_eq!(e.plan().tracks[0].gain_db, -4.0);
        e.undo();
        assert_eq!(e.plan().tracks[0].gain_db, 0.0);

        // 別の曲・別の項目はまとめない
        let mut e = editor(2);
        let before = e.undo_depth();
        e.set_gain_db(0, -1.0).unwrap();
        e.set_gain_db(1, -1.0).unwrap();
        e.set_range_in(0, 100).unwrap();
        assert_eq!(e.undo_depth(), before + 3);
    }

    #[test]
    fn a_no_op_edit_does_not_grow_the_history() {
        let mut e = editor(1);
        let depth = e.undo_depth();
        assert_eq!(e.set_gain_db(0, 0.0), Ok(false));
        assert_eq!(e.set_judge(JudgeRule::Normal), Ok(false));
        assert_eq!(e.undo_depth(), depth);
    }

    #[test]
    fn history_is_capped() {
        let mut e = editor(1);
        for i in 0..(MAX_HISTORY + 50) {
            e.set_judge(if i % 2 == 0 { JudgeRule::Hard } else { JudgeRule::Easy }).unwrap();
        }
        assert_eq!(e.undo_depth(), MAX_HISTORY);
    }

    #[test]
    fn dirty_follows_the_saved_content_not_the_history() {
        let mut e = editor(1);
        e.mark_saved();
        assert!(!e.is_dirty());
        e.set_judge(JudgeRule::Hard).unwrap();
        assert!(e.is_dirty());
        e.undo();
        assert!(!e.is_dirty(), "undoing back to the saved content is clean");
        e.set_judge(JudgeRule::Hard).unwrap();
        e.stamp(1234);
        assert_eq!((e.plan().created_at, e.plan().updated_at), (1234, 1234));
        e.mark_saved();
        assert!(!e.is_dirty());
        e.stamp(9999);
        assert!(!e.is_dirty(), "the stamp alone is not a change");
        assert_eq!(e.plan().created_at, 1234);
    }

    #[test]
    fn a_draft_starts_dirty_against_the_saved_set() {
        let saved = editor(1).plan().clone();
        let mut draft = saved.clone();
        draft.name = "work in progress".into();
        let e = MixEditor::from_draft(draft, saved);
        assert!(e.is_dirty());
        assert!(!e.can_undo());
    }

    #[test]
    fn locks_are_edits_that_can_be_undone() {
        let mut e = editor(3);
        assert!(e.set_lock_song(1, true).unwrap());
        assert!(!e.set_lock_song(1, true).unwrap(), "同じ値は履歴に積まない");
        assert!(e.set_lock_range(2, true).unwrap());
        assert!(e.set_join_locked(0, true).unwrap());
        let plan = e.plan();
        assert!(
            plan.tracks[1].lock_song && plan.tracks[2].lock_range && plan.transitions[0].locked
        );
        assert_eq!(e.set_lock_song(9, true), Err(EditError::NoSuchTrack(9)));
        assert_eq!(e.set_join_locked(9, true), Err(EditError::NoSuchJoin(9)));
        assert!(e.undo() && !e.plan().transitions[0].locked);
    }

    #[test]
    fn a_generated_plan_replaces_the_content_in_one_undoable_step() {
        let mut e = editor(3);
        e.set_name("mine").unwrap();
        e.mark_saved();
        let mut generated = editor(2).plan().clone();
        generated.id = "other".into();
        generated.name = "generated".into();
        generated.origin = "auto".into();
        generated.transitions[0].gap_ms = 700;
        assert!(e.apply_generated(&generated).unwrap());
        let plan = e.plan();
        assert_eq!(
            (plan.id.as_str(), plan.name.as_str()),
            ("set-1", "mine"),
            "名前・保存名は今のセットのまま"
        );
        assert_eq!(plan.tracks.len(), 2);
        assert_eq!(plan.transitions[0].gap_ms, 700);
        assert_eq!(plan.origin, "auto");
        assert!(e.is_dirty());
        assert!(e.undo());
        assert_eq!(e.plan().tracks.len(), 3);
        assert!(!e.is_dirty());
    }
}
