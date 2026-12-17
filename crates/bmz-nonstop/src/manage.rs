//! セットの一覧の操作（新規・複製の保存名）。

use crate::plan::{MixPlan, is_valid_id};

const MAX_ID_LEN: usize = 64;

/// `existing`（保存済み・下書きの保存名）と重ならない保存名を返す。
/// `base` が使えない文字だけなら `fallback` を使う。重なるときは `-2`、`-3` … を付ける。
pub fn unique_set_id(existing: &[String], base: &str, fallback: &str) -> String {
    let base = if is_valid_id(base) { base } else { fallback };
    let taken = |id: &str| existing.iter().any(|e| e.eq_ignore_ascii_case(id));
    if !taken(base) && is_valid_id(base) {
        return base.to_string();
    }
    for n in 2.. {
        let suffix = format!("-{n}");
        let keep = MAX_ID_LEN - suffix.len();
        let stem: String = base.chars().take(keep).collect();
        let candidate = format!("{stem}{suffix}");
        if !taken(&candidate) {
            return candidate;
        }
    }
    unreachable!("an unused suffix always exists")
}

/// 複製。内容は同じで、保存名・名前・日時だけが新しい。
pub fn duplicate_plan(plan: &MixPlan, new_id: &str, new_name: &str, now_ms: i64) -> MixPlan {
    let mut copy = plan.clone();
    copy.id = new_id.to_string();
    copy.name = new_name.to_string();
    copy.created_at = now_ms;
    copy.updated_at = now_ms;
    // 複製は別のセット。BMS-IR の版へ結び付けたままにしない。
    copy.ir = None;
    copy
}

#[cfg(test)]
mod tests {
    use bmz_core::lane::KeyMode;

    use super::*;
    use crate::plan::MixTrack;
    use crate::testutil::sha;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_free_id_is_used_as_is_and_a_taken_one_gets_a_number() {
        assert_eq!(unique_set_id(&[], "night", "mix"), "night");
        assert_eq!(unique_set_id(&ids(&["night"]), "night", "mix"), "night-2");
        assert_eq!(
            unique_set_id(&ids(&["night", "night-2", "NIGHT-3"]), "night", "mix"),
            "night-4"
        );
        assert_eq!(unique_set_id(&ids(&["mix"]), "夜", "mix"), "mix-2");
        assert_eq!(unique_set_id(&[], "夜", "mix"), "mix");
    }

    #[test]
    fn a_numbered_id_stays_within_the_length_limit() {
        let long = "a".repeat(64);
        let id = unique_set_id(std::slice::from_ref(&long), &long, "mix");
        assert!(is_valid_id(&id) && id.len() == 64 && id.ends_with("-2"));
    }

    #[test]
    fn a_copy_keeps_the_content_with_a_new_identity() {
        let mut plan = MixPlan::new("orig", KeyMode::K7);
        plan.name = "Original".into();
        plan.created_at = 1;
        plan.updated_at = 2;
        plan.tracks.push(MixTrack::new(sha(1)));
        let copy = duplicate_plan(&plan, "orig-2", "Original (copy)", 500);
        assert_eq!((copy.id.as_str(), copy.name.as_str()), ("orig-2", "Original (copy)"));
        assert_eq!((copy.created_at, copy.updated_at), (500, 500));
        assert_eq!(copy.identity_hash(), plan.identity_hash());
    }
}
