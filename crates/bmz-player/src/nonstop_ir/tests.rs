use std::sync::Arc;
use std::time::{Duration, Instant};

use bmz_core::lane::KeyMode;
use bmz_nonstop::breakdown::TrackTally;
use bmz_nonstop::plan::{MixPlan, MixTrack};
use bmz_nonstop::record::RECORD_FORMAT_VERSION;
use bmz_nonstop::{IrRecipe, MixRecord};

use super::*;
use crate::ir::nonstop_mix::test_server::{fake_server, reply, reply_status};

fn sha(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}

fn base_plan() -> MixPlan {
    let mut plan = MixPlan::new("local", KeyMode::K7);
    plan.name = "Mix".into();
    for n in 1..=2u8 {
        plan.tracks.push(MixTrack::new(sha(n)));
    }
    plan
}

/// IR の版 2 を取り込んだ状態のセット。
fn linked_plan() -> MixPlan {
    let recipe = IrRecipe::from_plan(&base_plan()).unwrap();
    recipe.to_plan("ir-abc-r2", Some(("abc", 2)), false, 1, |_| None).unwrap()
}

const OK: PlayFacts = PlayFacts {
    completed: true,
    autoplay: false,
    replay: false,
    assist_allows_score: true,
    judge_ir_eligible: true,
};

fn tally(notes: u32, pg: u32, gr: u32, gd: u32, bd: u32, pr: u32) -> TrackTally {
    TrackTally {
        notes,
        pgreat: pg,
        great: gr,
        good: gd,
        bad: bd,
        poor: pr,
        empty_poor: 3,
        max_combo: 10,
    }
}

fn record() -> MixRecord {
    let tracks = vec![tally(100, 60, 20, 10, 5, 5), tally(200, 100, 60, 20, 10, 10)];
    let total = bmz_nonstop::sum_tallies(&tracks);
    MixRecord {
        format_version: RECORD_FORMAT_VERSION,
        identity: "0".repeat(64),
        set_id: "ir-abc-r2".into(),
        set_name: "Mix".into(),
        played_at: 1,
        ex_score: total.ex_score(),
        max_ex_score: 600,
        max_combo: 250,
        clear: "Hard".into(),
        clear_rank: 6,
        gauge: "Hard".into(),
        gauge_value: 80.0,
        options: String::new(),
        total,
        tracks,
    }
}

fn factory(base: &str) -> ClientFactory {
    let base = base.to_string();
    Arc::new(move || {
        Ok(NonstopIrClient::with_options(&base, "1.2.3", Duration::from_secs(3))?
            .with_auth(NonstopIrAuth::new("123", "tok").unwrap()))
    })
}

fn wait<T>(mut check: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(Instant::now() < end, "timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_finished_plain_play_of_a_linked_set_is_sent_with_the_contract_numbers() {
    let plan = linked_plan();
    let s = score_submission(&plan, &record(), OK).unwrap();
    assert_eq!((s.id.as_str(), s.revision), ("abc", 2));
    assert_eq!(s.identity, plan.ir.as_ref().unwrap().identity);
    assert_eq!(s.notes, 300);
    assert_eq!(s.clear, 6);
    assert_eq!(s.gauge, 3);
    assert_eq!(s.max_combo, 250);
    // BP は BAD + POOR。空 POOR は数えない。
    assert_eq!(s.bad_poor, 15 + 15);
    assert_eq!(s.tracks[0].sha256, sha(1));
    assert_eq!(s.tracks[0].judges, [60, 20, 10, 5, 5, 0]);
    assert_eq!(s.tracks[1].notes, 200);
}

#[test]
fn plays_that_must_not_be_sent_say_why() {
    let linked = linked_plan();
    let rec = record();
    assert_eq!(score_submission(&base_plan(), &rec, OK), Err(NotSent::NotLinked));
    assert_eq!(
        score_submission(&linked, &rec, PlayFacts { completed: false, ..OK }),
        Err(NotSent::Incomplete)
    );
    assert_eq!(
        score_submission(&linked, &rec, PlayFacts { autoplay: true, ..OK }),
        Err(NotSent::Autoplay)
    );
    assert_eq!(
        score_submission(&linked, &rec, PlayFacts { replay: true, ..OK }),
        Err(NotSent::Replay)
    );
    let mut edited = linked.clone();
    edited.tracks[0].in_ms = 500;
    assert_eq!(score_submission(&edited, &rec, OK), Err(NotSent::ContentChanged));
    let mut bad = record();
    bad.ex_score += 1;
    assert_eq!(score_submission(&linked, &bad, OK), Err(NotSent::Inconsistent));
    let mut short = record();
    short.tracks.pop();
    assert_eq!(score_submission(&linked, &short, OK), Err(NotSent::Inconsistent));
}

#[test]
fn assisted_plays_and_judges_that_normal_ir_refuses_are_not_sent() {
    let linked = linked_plan();
    let rec = record();
    // 通常の IR 送信と同じ基準（アシスト・IR に送れない判定）。それぞれ単独でも送らない
    assert_eq!(
        score_submission(&linked, &rec, PlayFacts { assist_allows_score: false, ..OK }),
        Err(NotSent::Assist)
    );
    assert_eq!(
        score_submission(&linked, &rec, PlayFacts { judge_ir_eligible: false, ..OK }),
        Err(NotSent::JudgeNotEligible)
    );
    assert_eq!(
        score_submission(
            &linked,
            &rec,
            PlayFacts { assist_allows_score: false, judge_ir_eligible: false, ..OK }
        ),
        Err(NotSent::Assist)
    );
    // どちらも満たすなら送れる
    assert!(score_submission(&linked, &rec, OK).is_ok());
}

#[test]
fn the_criteria_are_the_same_functions_normal_ir_uses() {
    use bmz_gameplay::judge_id::JudgeId;
    use bmz_gameplay::rule::RuleMode;
    // 通常の IR 送信が使う判定の関数と同じ結果になる（新しい判断を作らない）
    for (judge, expected) in [
        (JudgeId::Builtin(RuleMode::Beatoraja), true),
        (JudgeId::Builtin(RuleMode::Lr2Oraja), true),
        (JudgeId::Builtin(RuleMode::Dx), false),
        (JudgeId::Plugin { id: "osu".into(), rule_revision: 1 }, false),
    ] {
        assert_eq!(judge.ir_eligible(), expected, "{judge:?}");
    }
    let plain = bmz_gameplay::session::AssistRuntime::default();
    assert!(plain.score_update_enabled(), "no assist keeps the score eligible");
}

#[test]
fn a_trial_cut_of_a_linked_set_is_never_sent() {
    let linked = linked_plan();
    // 切り出した試聴・試奏のセットは、結び付きを引き継がない。
    let cut = bmz_nonstop::trial::from_song_trial(&linked, 0).unwrap();
    assert!(bmz_nonstop::trial::is_trial(&cut));
    assert_eq!(score_submission(&cut, &record(), OK), Err(NotSent::NotLinked));
    // 結び付きが残っていても、試聴・試奏の印があれば送らない。
    let mut marked = linked;
    marked.origin = cut.origin.clone();
    assert_eq!(score_submission(&marked, &record(), OK), Err(NotSent::Trial));
}

#[test]
fn submit_then_fetch_the_ranking_into_the_cell() {
    let (base, seen) = fake_server(vec![
        reply(r#"{"ok":true,"rank":2,"best_ex_score":480}"#),
        reply(
            r#"{"ok":true,"scores":[{"player_name":"A","ex_score":500,"max_ex_score":600,"clear":6,"bad_poor":3,"played_at":1}]}"#,
        ),
    ]);
    let s = score_submission(&linked_plan(), &record(), OK).unwrap();
    let cell = spawn_score_submit(factory(&base), s, || {});
    let status = wait(|| match cell.get() {
        ScoreSendStatus::Pending => None,
        other => Some(other),
    });
    let ScoreSendStatus::Sent { result, ranking } = status else { panic!("{status:?}") };
    assert_eq!((result.rank, result.best_ex_score), (2, Some(480)));
    assert_eq!(ranking[0].player_name, "A");
    assert_eq!(seen.recv().unwrap().body["action"], "submit_score");
    let second = seen.recv().unwrap();
    assert_eq!(second.body["action"], "ranking");
    assert_eq!(second.body["revision"], 2);
}

#[test]
fn errors_are_kept_in_the_cell_and_not_retried() {
    for (status, code, expected) in [
        ("403 Forbidden", "client_not_allowed", NonstopIrError::ClientNotAllowed),
        ("409 Conflict", "revision_mismatch", NonstopIrError::RevisionMismatch),
        (
            "429 Too Many Requests",
            "rate_limited",
            NonstopIrError::RateLimited { retry_after_seconds: None },
        ),
    ] {
        let (base, seen) =
            fake_server(vec![reply_status(status, &format!(r#"{{"ok":false,"error":"{code}"}}"#))]);
        let s = score_submission(&linked_plan(), &record(), OK).unwrap();
        let cell = spawn_score_submit(factory(&base), s, || {});
        let got = wait(|| match cell.get() {
            ScoreSendStatus::Pending => None,
            other => Some(other),
        });
        assert_eq!(got, ScoreSendStatus::Failed(expected), "{code}");
        assert_eq!(seen.recv().unwrap().body["action"], "submit_score");
        assert!(seen.recv_timeout(Duration::from_millis(200)).is_err(), "{code} was retried");
    }
}

#[test]
fn a_network_failure_leaves_a_failed_status_only() {
    let s = score_submission(&linked_plan(), &record(), OK).unwrap();
    let cell = spawn_score_submit(factory("http://127.0.0.1:1"), s, || {});
    let got = wait(|| match cell.get() {
        ScoreSendStatus::Pending => None,
        other => Some(other),
    });
    assert!(matches!(got, ScoreSendStatus::Failed(NonstopIrError::Transport(_))));
}

#[test]
fn the_worker_runs_jobs_in_order_and_tags_the_results() {
    let (base, _seen) = fake_server(vec![
        reply(r#"{"ok":true,"total":0,"sets":[]}"#),
        reply_status("404 Not Found", r#"{"ok":false,"error":"not_found"}"#),
        reply(r#"{"ok":true}"#),
    ]);
    let mut worker = IrWorker::spawn(factory(&base), || {});
    let a = worker.submit(IrOp::List(ListQuery { page_size: 10, ..Default::default() }));
    let b = worker.submit(IrOp::Get { id: "x".into() });
    let c = worker.submit(IrOp::Unpublish { id: "x".into() });
    let mut events = Vec::new();
    wait(|| {
        events.extend(worker.poll());
        (events.len() == 3).then_some(())
    });
    assert_eq!(events.iter().map(|e| e.token).collect::<Vec<_>>(), vec![a, b, c]);
    assert!(matches!(events[0].result, Ok(IrReply::List(_))));
    assert_eq!(events[1].result.as_ref().unwrap_err(), &NonstopIrError::NotFound);
    assert!(matches!(events[2].result, Ok(IrReply::Unpublished)));
}

fn remote(revision: u32) -> RemoteSet {
    RemoteSet {
        id: "abc".into(),
        revision,
        author_name: "Au".into(),
        own: false,
        recipe: IrRecipe::from_plan(&base_plan()).unwrap(),
    }
}

#[test]
fn importing_the_same_version_twice_keeps_one_set_and_a_new_version_is_added() {
    use crate::bootstrap::profile_tests::ProfileTestDir;
    let data = ProfileTestDir::new();
    let boot = data.boot();
    let paths = &boot.profile_paths;
    let first = import_remote_set(paths, &boot.library_db, &remote(1), 10).unwrap();
    let ImportOutcome::Imported { set_id, missing } = first else { panic!("{first:?}") };
    assert_eq!(missing, 2, "songs are not in the library");
    let again = import_remote_set(paths, &boot.library_db, &remote(1), 20).unwrap();
    assert_eq!(again, ImportOutcome::AlreadyImported { set_id: set_id.clone() });
    let next = import_remote_set(paths, &boot.library_db, &remote(2), 30).unwrap();
    assert!(matches!(next, ImportOutcome::Imported { .. }));
    let stored = store::list_plans(&paths.nonstop_mix_sets_dir()).unwrap();
    assert_eq!(stored.len(), 2);
    let plan = stored.iter().find(|s| s.id == set_id).unwrap().plan.as_ref().unwrap();
    let link = plan.ir.as_ref().unwrap();
    assert_eq!((link.id.as_str(), link.revision, link.own), ("abc", 1, false));
    assert!(plan.ir_link_matches_content());
    assert_eq!(plan.origin, "ir");
    // 保存したファイルに場所・トークンは入らない
    let text = std::fs::read_to_string(paths.nonstop_mix_sets_dir().join(format!("{set_id}.json")))
        .unwrap();
    assert!(!text.contains("tok"));
}
