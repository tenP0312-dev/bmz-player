use std::sync::Arc;

use bmz_core::lane::KeyMode;
use bmz_nonstop::plan::{MixPlan, MixTrack};
use serde_json::json;

use super::*;
use crate::ir::nonstop_mix::test_server::{Reply, fake_server, reply, reply_status};
use crate::ir::nonstop_mix::{NonstopIrAuth, NonstopIrClient};
use crate::nonstop_ir::ClientFactory;

fn factory(base: &str) -> ClientFactory {
    let base = base.to_string();
    Arc::new(move || {
        Ok(NonstopIrClient::with_options(&base, "1.2.3", Duration::from_secs(3))?
            .with_auth(NonstopIrAuth::new("1", "tok").unwrap()))
    })
}

fn summary(id: &str, revision: u32) -> SetSummary {
    serde_json::from_value(json!({
        "id": id, "revision": revision, "name": "N", "author_name": "A", "track_count": 1,
        "tracks": [{"sha256": "aa", "title": "T", "artist": "X"}]
    }))
    .unwrap()
}

fn rows(sets: Vec<SetSummary>) -> Vec<IrSetRow> {
    sets.into_iter()
        .map(|summary| {
            let have = vec![true; summary.tracks.len()];
            IrSetRow { summary, have, imported_as: None }
        })
        .collect()
}

fn pump(ir: &mut FrontIr, now: Instant) -> Option<IrAction> {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let action = ir.poll(now, rows, |_| {
            Ok(ImportOutcome::Imported { set_id: "ir-abc-r1".into(), missing: 2 })
        });
        if action.is_some() || (!ir.is_busy() && ir.pending.is_empty()) {
            return action;
        }
        assert!(Instant::now() < end, "timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn list_reply() -> Reply {
    reply(
        &json!({"ok": true, "total": 1, "sets": [{"id": "abc", "revision": 1, "name": "N",
            "author_name": "A", "track_count": 1,
            "tracks": [{"sha256": "aa", "title": "T", "artist": "X"}]}]})
        .to_string(),
    )
}

fn remote_reply() -> Reply {
    let mut plan = MixPlan::new("x", KeyMode::K7);
    plan.tracks.push(MixTrack::new("aa".repeat(32)));
    let recipe = bmz_nonstop::IrRecipe::from_plan(&plan).unwrap();
    reply(
        &json!({"ok": true, "set": {"id": "abc", "revision": 1, "author_name": "A",
            "own": false, "recipe": recipe.to_value()}})
        .to_string(),
    )
}

#[test]
fn the_list_is_asked_once_and_reused_for_a_minute() {
    let (base, seen) = fake_server(vec![list_reply(), list_reply()]);
    let mut ir = FrontIr::default();
    let t0 = Instant::now();
    assert!(ir.request_list(t0, false, factory(&base), || {}));
    assert_eq!(ir.list, IrList::Loading);
    // 取得中にもう一度入っても、重ねて頼まない
    assert!(!ir.request_list(t0, false, factory(&base), || {}));
    pump(&mut ir, t0);
    assert_eq!(ir.rows().len(), 1);
    let request = seen.recv().unwrap();
    assert_eq!(request.body["action"], "list");
    assert_eq!(request.body["sort"], "new");
    // 1分以内は前の結果をそのまま使う
    assert!(ir.is_fresh(t0 + Duration::from_secs(59)));
    assert!(!ir.request_list(t0 + Duration::from_secs(59), false, factory(&base), || {}));
    assert!(seen.recv_timeout(Duration::from_millis(200)).is_err());
    // 1分を過ぎたら問い合わせ直す
    assert!(!ir.is_fresh(t0 + Duration::from_secs(61)));
    assert!(ir.request_list(t0 + Duration::from_secs(61), false, factory(&base), || {}));
    pump(&mut ir, t0 + Duration::from_secs(61));
    assert_eq!(seen.recv().unwrap().body["action"], "list");
}

#[test]
fn a_failed_list_shows_the_error_and_can_be_asked_again() {
    let (base, _seen) = fake_server(vec![
        reply_status("503 Service Unavailable", r#"{"ok":false,"error":"db_busy"}"#),
        list_reply(),
    ]);
    let mut ir = FrontIr::default();
    let t0 = Instant::now();
    ir.request_list(t0, false, factory(&base), || {});
    pump(&mut ir, t0);
    assert_eq!(ir.list, IrList::Failed(NonstopIrError::DbBusy));
    assert!(!ir.is_fresh(t0));
    assert!(ir.request_list(t0, false, factory(&base), || {}));
    pump(&mut ir, t0);
    assert_eq!(ir.rows().len(), 1);
}

#[test]
fn importing_to_play_returns_the_saved_set_and_marks_the_row() {
    let (base, seen) = fake_server(vec![list_reply(), remote_reply()]);
    let mut ir = FrontIr::default();
    let t0 = Instant::now();
    ir.request_list(t0, false, factory(&base), || {});
    pump(&mut ir, t0);
    ir.open = 0;
    ir.request_import(true, factory(&base), || {});
    assert!(ir.is_busy());
    // 取り込み中に重ねて頼まない
    ir.request_import(false, factory(&base), || {});
    let action = pump(&mut ir, t0);
    assert_eq!(action, Some(IrAction::Play { set_id: "ir-abc-r1".into() }));
    assert!(!ir.is_busy());
    assert_eq!(ir.open_row().unwrap().imported_as.as_deref(), Some("ir-abc-r1"));
    assert_eq!(ir.last_import_missing, Some(2));
    assert_eq!(seen.recv().unwrap().body["action"], "list");
    let get = seen.recv().unwrap();
    assert_eq!(get.body["action"], "get");
    assert_eq!(get.body["id"], "abc");
    assert!(seen.recv_timeout(Duration::from_millis(200)).is_err());
}

#[test]
fn import_only_does_not_start_playing() {
    let (base, _seen) = fake_server(vec![list_reply(), remote_reply()]);
    let mut ir = FrontIr::default();
    let t0 = Instant::now();
    ir.request_list(t0, false, factory(&base), || {});
    pump(&mut ir, t0);
    ir.request_import(false, factory(&base), || {});
    assert_eq!(pump(&mut ir, t0), None);
    assert_eq!(ir.open_row().unwrap().imported_as.as_deref(), Some("ir-abc-r1"));
}

#[test]
fn a_failed_import_keeps_the_error_and_frees_the_menu() {
    let (base, _seen) = fake_server(vec![
        list_reply(),
        reply_status("404 Not Found", r#"{"ok":false,"error":"not_found"}"#),
    ]);
    let mut ir = FrontIr::default();
    let t0 = Instant::now();
    ir.request_list(t0, false, factory(&base), || {});
    pump(&mut ir, t0);
    ir.request_import(true, factory(&base), || {});
    assert_eq!(pump(&mut ir, t0), None);
    assert_eq!(ir.error, Some(NonstopIrError::NotFound));
    assert!(!ir.is_busy());
    assert!(ir.open_row().unwrap().imported_as.is_none());
}

#[test]
fn a_ranking_for_a_set_that_is_no_longer_open_is_dropped() {
    let (base, _seen) = fake_server(vec![
        list_reply(),
        reply(r#"{"ok":true,"scores":[{"player_name":"P","ex_score":10,"max_ex_score":20}]}"#),
    ]);
    let mut ir = FrontIr::default();
    let t0 = Instant::now();
    ir.request_list(t0, false, factory(&base), || {});
    pump(&mut ir, t0);
    ir.request_ranking(factory(&base), || {});
    assert_eq!(ir.ranking, RankingState::Loading);
    // 結果が届く前に、詳細を閉じて一覧が作り直された
    ir.list = IrList::Idle;
    ir.ranking = RankingState::Idle;
    pump(&mut ir, t0);
    assert_eq!(ir.ranking, RankingState::Idle);
}

#[test]
fn the_ranking_is_kept_for_the_open_set() {
    let (base, seen) = fake_server(vec![
        list_reply(),
        reply(r#"{"ok":true,"scores":[{"player_name":"P","ex_score":10,"max_ex_score":20}]}"#),
    ]);
    let mut ir = FrontIr::default();
    let t0 = Instant::now();
    ir.request_list(t0, false, factory(&base), || {});
    pump(&mut ir, t0);
    ir.request_ranking(factory(&base), || {});
    pump(&mut ir, t0);
    let RankingState::Loaded(list) = &ir.ranking else { panic!("{:?}", ir.ranking) };
    assert_eq!(list[0].player_name, "P");
    seen.recv().unwrap();
    let ranking = seen.recv().unwrap();
    assert_eq!(ranking.body["action"], "ranking");
    assert_eq!(ranking.body["revision"], 1);
}

#[test]
fn a_set_can_be_played_only_when_every_song_is_in_the_library() {
    let mut row = rows(vec![summary("a", 1)]).remove(0);
    assert!(row.all_present());
    row.have = vec![true, false];
    assert!(!row.all_present());
    row.have = vec![];
    assert!(!row.all_present());
}
