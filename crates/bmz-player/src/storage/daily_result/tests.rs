use super::*;

fn play(chart: u8, played_at: i64) -> Play {
    Play {
        rule: DailyRule::Builtin("beatoraja"),
        chart_sha256: [chart; 32],
        ln_policy: "ForceLn".to_string(),
        double_option: "Off".to_string(),
        played_at,
        id: played_at,
        clear: ClearType::Normal,
        ex_score: 100,
        total_notes: 100,
        max_combo: 50,
        judges: DailyJudges { pgreat: 40, great: 20, good: 3, bad: 2, poor: 5 },
        fast: 10,
        slow: 15,
        old_clear: Some(ClearType::Normal),
        old_ex: Some(100),
        playtime_seconds: Some(60),
    }
}

fn run(plays: &[Play]) -> DailySummary {
    summarize("2026-12-22".to_string(), plays)
}

#[test]
fn repeated_plays_of_a_chart_grow_from_the_first_previous_best_to_the_last_value() {
    let mut first = play(1, 1);
    (first.old_clear, first.old_ex) = (Some(ClearType::Hard), Some(100));
    (first.clear, first.ex_score) = (ClearType::ExHard, 130);
    let mut second = play(1, 2);
    (second.old_clear, second.old_ex) = (Some(ClearType::ExHard), Some(130));
    (second.clear, second.ex_score) = (ClearType::Failed, 145);
    let mut third = play(1, 3);
    (third.old_clear, third.old_ex) = (Some(ClearType::ExHard), Some(145));
    (third.clear, third.ex_score) = (ClearType::Normal, 90);

    let summary = run(&[first, second, third]);

    assert_eq!(summary.charts.len(), 1);
    assert_eq!(summary.charts[0].lamp, Some((ClearType::Hard, ClearType::ExHard)));
    assert_eq!(summary.charts[0].score_gain, Some(45));
    assert!(!summary.charts[0].is_new);
    assert_eq!((summary.play_count, summary.clear_count), (3, 2));
    assert_eq!(summary.playtime_seconds, Some(180));
    assert_eq!(summary.notes, 3 * 65);
    assert_eq!(summary.most_played, Some(DailyMost { chart_sha256: [1; 32], plays: 3 }));
}

#[test]
fn a_first_play_is_new_without_a_gain_even_after_more_plays() {
    let mut first = play(1, 1);
    (first.old_clear, first.old_ex) = (None, None);
    let mut second = play(1, 2);
    (second.old_clear, second.old_ex) = (Some(ClearType::Normal), Some(100));
    second.ex_score = 180;

    let summary = run(&[first, second]);

    assert!(summary.charts[0].is_new);
    assert_eq!(summary.charts[0].score_gain, None);
    assert_eq!(summary.charts[0].lamp, Some((ClearType::NoPlay, ClearType::Normal)));
}

#[test]
fn rules_are_separate_rows_and_gains_stay_within_a_rule() {
    let mut beatoraja = play(1, 1);
    beatoraja.ex_score = 110;
    let mut lr2 = play(1, 2);
    lr2.rule = DailyRule::Builtin("LR2oraja");
    (lr2.old_ex, lr2.ex_score) = (Some(150), 155);
    let mut plugin = play(1, 3);
    plugin.rule = DailyRule::Plugin { id: "iidx".to_string(), kind: Some(2) };
    (plugin.old_ex, plugin.ex_score) = (Some(10), 40);

    let summary = run(&[beatoraja, lr2, plugin]);

    let rows: Vec<_> =
        summary.charts.iter().map(|c| (c.rule.label(), c.score_gain.unwrap())).collect();
    assert_eq!(
        rows,
        [("iidx #2".to_string(), 30), ("beatoraja".to_string(), 10), ("LR2oraja".to_string(), 5)]
    );
}

#[test]
fn lamp_updates_come_first_by_lamp_and_then_score_gains_by_size() {
    let mut gain_small = play(1, 1);
    gain_small.ex_score = 101;
    let mut gain_big = play(2, 2);
    gain_big.ex_score = 150;
    let mut easy = play(3, 3);
    (easy.old_clear, easy.clear) = (Some(ClearType::Failed), ClearType::Easy);
    let mut hard = play(4, 4);
    (hard.old_clear, hard.clear) = (Some(ClearType::Easy), ClearType::Hard);
    let mut failed_new = play(5, 5);
    (failed_new.old_clear, failed_new.old_ex, failed_new.clear) = (None, None, ClearType::Failed);
    let unchanged = play(6, 6);

    let summary = run(&[gain_small, gain_big, easy, hard, failed_new, unchanged]);

    let order: Vec<u8> = summary.charts.iter().map(|c| c.chart_sha256[0]).collect();
    assert_eq!(order, [4, 3, 2, 1, 5]);
    assert_eq!(summary.charts[4].lamp, None);
    assert!(!summary.no_updates);
}

#[test]
fn eight_rows_are_listed_and_the_rest_are_counted() {
    let plays: Vec<Play> = (1..=9)
        .map(|chart| {
            let mut play = play(chart, i64::from(chart));
            play.ex_score = 100 + u32::from(chart);
            play
        })
        .collect();
    assert_eq!((run(&plays[..8]).charts.len(), run(&plays[..8]).more), (8, 0));
    assert_eq!((run(&plays).charts.len(), run(&plays).more), (8, 1));
}

#[test]
fn a_day_without_updates_lists_the_best_score_rates() {
    let mut low = play(1, 1);
    low.ex_score = 20;
    let mut high = play(2, 2);
    high.ex_score = 90;
    high.total_notes = 50;
    (low.old_ex, high.old_ex) = (Some(20), Some(90));

    let summary = run(&[low, high]);

    assert!(summary.no_updates);
    assert_eq!(summary.charts[0].chart_sha256, [2; 32]);
    assert_eq!(summary.charts[0].rate, 90.0);
    assert_eq!(summary.best_rate.unwrap().chart_sha256, [2; 32]);
}

#[test]
fn one_play_without_a_recorded_time_makes_the_play_time_unknown() {
    let mut unknown = play(1, 1);
    unknown.playtime_seconds = None;
    assert_eq!(run(&[unknown, play(2, 2)]).playtime_seconds, None);
}

#[test]
fn a_day_without_plays_is_empty() {
    let summary = run(&[]);
    assert_eq!(summary.play_count, 0);
    assert!(summary.charts.is_empty() && !summary.no_updates);
}

#[test]
fn plugin_database_names() {
    assert_eq!(plugin_db_kind("score.db"), Some(None));
    assert_eq!(plugin_db_kind("score.kind-12.db"), Some(Some(12)));
    assert_eq!(plugin_db_kind("score.rev1.db"), Some(None));
    assert_eq!(plugin_db_kind("score.rev1.kind-3.db"), Some(Some(3)));
    assert_eq!(plugin_db_kind("score.before-kind-split.db"), None);
    assert_eq!(plugin_db_kind("score.db-wal"), None);
}

/// 区切りは朝5時。`TZ` を変えて確かめるので、時間帯ごとに自分を別プロセスで走らせる。
#[cfg(unix)]
#[test]
fn a_day_starts_at_five_in_local_time() {
    const CHILD: &str = "BMZ_DAY_WINDOW_TEST";
    if std::env::var_os(CHILD).is_none() {
        for (zone, case) in [("Asia/Tokyo", "tokyo"), ("America/New_York", "new-york")] {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "storage::daily_result::tests::a_day_starts_at_five_in_local_time",
                ])
                .env("TZ", zone)
                .env(CHILD, case)
                .status()
                .unwrap();
            assert!(status.success(), "{zone}");
        }
        return;
    }
    let conn = Connection::open_in_memory().unwrap();
    let unix = |text: &str| -> i64 {
        conn.query_row("SELECT unixepoch(?1)", [text], |row| row.get(0)).unwrap()
    };
    if std::env::var(CHILD).unwrap() == "tokyo" {
        // 04:59 は前の日、05:00 からその日。
        let before = day_window(unix("2026-12-21T19:59:59Z")).unwrap();
        let after = day_window(unix("2026-12-21T20:00:00Z")).unwrap();
        assert_eq!(before.date, "2026-12-21");
        assert_eq!(after.date, "2026-12-22");
        assert_eq!(before.end_at, after.start_at);
        assert_eq!(after.start_at, unix("2026-12-21T20:00:00Z"));
        assert_eq!(after.end_at - after.start_at, 24 * 3600);
    } else {
        // 夏時間の始まる日（2026-03-08）を含む1日は23時間。区切りは前後とも 05:00。
        let spring = day_window(unix("2026-03-07T18:00:00Z")).unwrap();
        assert_eq!(spring.date, "2026-03-07");
        assert_eq!(spring.start_at, unix("2026-03-07T10:00:00Z"));
        assert_eq!(spring.end_at, unix("2026-03-08T09:00:00Z"));
        // 終わる日（2026-11-01）は25時間。
        let autumn = day_window(unix("2026-10-31T18:00:00Z")).unwrap();
        assert_eq!(autumn.start_at, unix("2026-10-31T09:00:00Z"));
        assert_eq!(autumn.end_at, unix("2026-11-01T10:00:00Z"));
    }
}

/// 実際の DB を読む。内蔵ルールとプラグインを合わせ、オートと取り込んだ記録は数えない。
#[test]
fn reads_local_plays_from_the_profile_and_plugin_databases() {
    let dir = tempfile::tempdir().unwrap();
    let paths = ProfilePaths {
        root_dir: dir.path().to_path_buf(),
        profile_toml: dir.path().join("profile.toml"),
        collection_db: dir.path().join("collection.db"),
        score_db: dir.path().join("score.db"),
        network_db: dir.path().join("network.db"),
        replay_dir: dir.path().join("replay"),
    };
    let plugin = dir.path().join("judges/iidx");
    std::fs::create_dir_all(&plugin).unwrap();
    let insert = |path: &Path, played_at: i64, source: &str, autoplay: u8, downloaded: u8| {
        crate::storage::migration::migrate_score_db(path).unwrap();
        let conn = Connection::open(path).unwrap();
        conn.execute(
            "INSERT INTO score_history (
                    chart_sha256, played_at, clear_type, gauge_type, gauge_value, total_notes,
                    ex_score, bp, cb, max_combo,
                    fast_pgreat, slow_pgreat, fast_great, slow_great, fast_good, slow_good,
                    fast_bad, slow_bad, fast_poor, slow_poor, fast_empty_poor, slow_empty_poor,
                    gauge_option, replay_path, source_kind, autoplay
                 ) VALUES (?1, ?2, 'Hard', 'Hard', 80.0, 100, 150, 0, 0, 90,
                    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, '', '', ?3, ?4)",
            params!["ab".repeat(32), played_at, source, autoplay],
        )
        .unwrap();
        if downloaded != 0 {
            conn.execute(
                "INSERT INTO score_history_play_details (score_history_id, downloaded)
                 VALUES (last_insert_rowid(), 1)",
                [],
            )
            .unwrap();
        }
    };
    let score_db = paths.score_db.clone();
    insert(&score_db, 100, "Local", 0, 0);
    insert(&score_db, 101, "Local", 1, 0);
    insert(&score_db, 102, "Beatoraja", 0, 0);
    insert(&score_db, 103, "Local", 0, 1);
    insert(&score_db, 99, "Local", 0, 0);
    insert(&plugin.join("score.db"), 110, "Local", 0, 0);

    let window = DayWindow { start_at: 100, end_at: 200, date: "2026-12-22".to_string() };
    let summary = load_daily_summary(&paths, &window).unwrap();

    assert_eq!(summary.play_count, 2);
    assert_eq!(summary.judges, DailyJudges { pgreat: 6, great: 14, good: 22, bad: 30, poor: 84 });
    assert_eq!((summary.fast, summary.slow), (48, 56));
    // 時間を記録する前の行があるので、時間は分からない。
    assert_eq!(summary.playtime_seconds, None);
    assert_eq!(summary.charts.len(), 2);
}

/// 遊んだ記録には時間が残り、IR から取り込んだ記録は「ローカルのプレイ」にならない。
#[test]
fn plays_store_their_time_and_downloads_are_marked() {
    use crate::storage::score_db::{
        ScoreDatabase, ScoreHistorySourceKey, ScoreHistorySourceRecord, ScoreRecord,
        ScoreRecordMetadata,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("score.db");
    crate::storage::migration::migrate_score_db(&path).unwrap();
    let mut db = ScoreDatabase::open(&path).unwrap();
    let mut record = ScoreRecord::from_play_result(
        &bmz_gameplay::result::PlayResult {
            chart_sha256: [7; 32],
            clear_type: ClearType::Normal,
            gauge_type: bmz_core::clear::GaugeType::Normal,
            gauge_value: 80.0,
            total_notes: 100,
            score: Default::default(),
            autoplay: false,
        },
        ScoreRecordMetadata::new(
            crate::ln_policy::LnScorePolicy::ForceLn,
            Default::default(),
            100,
            None,
            "Normal",
            "",
            "Beatoraja",
            0,
            Default::default(),
            "",
        )
        .with_playtime_seconds(95),
    );
    db.insert_score(&record).unwrap();
    record.played_at = 101;
    let source = ScoreHistorySourceRecord {
        key: ScoreHistorySourceKey {
            source: "ir".to_string(),
            provider: "p".to_string(),
            account_id: "a".to_string(),
            remote_score_id: "1".to_string(),
        },
        verification: "unverified".to_string(),
        server_received_at: 101,
        imported_at: 102,
    };
    db.insert_score_with_source(&record, &source).unwrap();
    drop(db);

    let rows: Vec<(Option<u32>, u8)> = Connection::open(&path)
        .unwrap()
        .prepare(
            "SELECT playtime_seconds, downloaded FROM score_history_play_details
             ORDER BY score_history_id",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(rows, [(Some(95), 0), (None, 1)]);
}
