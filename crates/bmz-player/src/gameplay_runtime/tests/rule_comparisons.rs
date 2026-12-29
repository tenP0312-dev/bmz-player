use super::*;
use crate::screens::play_finish::play_result_from_session;
use crate::screens::result_model::ResultSummary;
use crate::storage::play_result::StoredPlayResult;
use bmz_gameplay::rule::RuleMode;
use bmz_gameplay::session::advance_session_frame;

#[test]
fn finishing_after_the_primary_misses_both_notes_drains_the_lr2_comparison() {
    use bmz_core::key_mode::PlayKeyModes;
    for (mode, primary) in [
        (KeyMode::K5, RuleMode::Beatoraja),
        (KeyMode::K9, RuleMode::Beatoraja),
        (KeyMode::K9, RuleMode::Dx),
    ] {
        let mut profile =
            crate::config::profile_config::ProfileConfig::new_default("test", "Test", 1);
        profile.play.rule_mode = primary;
        profile.play.additional_rules = vec![RuleMode::Lr2.into()];
        let mut chart = (*super::result_settlement::single_note_chart()).clone();
        chart.metadata.key_modes = PlayKeyModes::from_import(mode);
        let lane = &mut chart.lane_notes[Lane::Key1.index()];
        lane[0].time = TimeUs(1_000_250);
        let mut note = lane[0].clone();
        note.time = TimeUs(1_000_750);
        note.id = NoteId(2);
        note.sub_tick = 1;
        lane.push(note);
        chart.total_notes = 2;
        chart.end_time = TimeUs(1_000_750);
        let chart = Arc::new(chart);
        for finish in [false, true] {
            let mut s = prepared_for_rules(SharedInputBackend::default(), chart.clone(), &profile);
            let mut audio = AudioEngine::new(1_000_000);
            s.audio_clock.current_frame.store(1_190_000, Ordering::Relaxed);
            advance_session_frame(&mut s, &mut audio);
            assert_eq!(s.score.past_notes, 2);
            assert!(s.judge.is_exhausted(&s.chart));
            if finish {
                s.play_end.request(bmz_gameplay::session::PlayEndRequest::Finish);
            }
            s.audio_clock
                .current_frame
                .store(if finish { 1_191_000 } else { 2_500_000 }, Ordering::Relaxed);
            advance_session_frame(&mut s, &mut audio);
            let other = &s.comparisons[0].session;
            assert!(other.judge.is_exhausted(&other.chart));
            assert_eq!(
                (other.score.past_notes, other.score.bp()),
                (2, 2),
                "{mode:?} {primary:?} finish={finish}"
            );
        }
    }
}

fn summary(s: &GameSession) -> ResultSummary {
    ResultSummary::from_play_result(
        &play_result_from_session(s),
        &StoredPlayResult::default(),
        &s.chart,
        s.skin_judge_percent(),
    )
}

#[test]
fn lr2_and_other_rules_compare_in_both_directions_after_reloading_a_profile() {
    use crate::config::profile_config::ProfileConfig;
    let mut profile = ProfileConfig::new_default("test", "Test", 1);
    profile.play.additional_rules = vec![RuleMode::NantokaMania.into(), RuleMode::Lr2.into()];
    profile.play.rule_mode = RuleMode::Lr2;
    let mut loaded: ProfileConfig = toml::from_str(&toml::to_string(&profile).unwrap()).unwrap();
    assert_eq!(loaded.play.rule_mode, RuleMode::Lr2);
    assert_eq!(
        loaded.play.additional_rules,
        [RuleMode::NantokaMania, RuleMode::Lr2]
            .map(crate::config::profile_config::AdditionalRule::Builtin)
    );
    for primary in RuleMode::ALL {
        loaded.play.rule_mode = primary;
        let session = prepared_for_rules(
            SharedInputBackend::default(),
            super::result_settlement::single_note_chart(),
            &loaded,
        );
        assert_eq!(session.rule_mode, primary);
        // 比較ルールは `RuleMode::ALL` の順。
        let expected =
            [RuleMode::Lr2, RuleMode::NantokaMania].into_iter().filter(|&r| r != primary);
        assert!(session.comparisons.iter().map(|c| c.session.rule_mode).eq(expected));
    }
}

#[test]
fn finish_after_last_note_settles_comparisons_instead_of_interrupting_them() {
    use super::result_settlement::{key, single_note_chart};
    let mut profile = crate::config::profile_config::ProfileConfig::new_default("test", "Test", 1);
    profile.play.additional_rules =
        vec![RuleMode::Lr2Oraja.into(), RuleMode::NantokaMania.into(), RuleMode::Lr2.into()];
    let input = SharedInputBackend::default();
    let mut session = prepared_for_rules(input.clone(), single_note_chart(), &profile);
    // Leave the final note pending on both the DX and LR2 clocks at the stop.
    let pending = session.comparisons.split_off(1);
    let mut audio = AudioEngine::new(1_000_000);
    session.audio_clock.current_frame.store(1_000_000, Ordering::Relaxed);
    input.push_shared_event(key(InputKind::Press, 1000));
    advance_session_frame(&mut session, &mut audio);
    assert_eq!(session.score.ex_score(), 2);
    session.comparisons.extend(pending);
    assert!(session.request_finish());
    session.audio_clock.current_frame.store(1_100_000, Ordering::Relaxed);
    advance_session_frame(&mut session, &mut audio);
    let comparison = &session.comparisons[0];
    assert!(!comparison.interrupted);
    assert_eq!(summary(&comparison.session).clear_type, bmz_core::clear::ClearType::Max);
    assert!(comparison.session.scoring_closed_at.is_some());
    assert_eq!(session.comparisons.len(), 3);
    for pending in &session.comparisons[1..] {
        assert!(!pending.interrupted);
        assert_eq!(pending.session.score.past_notes, 1);
        assert_eq!(pending.session.score.bp(), 1);
        assert!(pending.session.scoring_closed_at.is_some());
    }
}

#[test]
fn independent_settlement_and_interruption_use_the_primary_stop_boundary() {
    let input = SharedInputBackend::default();
    let mut profile = crate::config::profile_config::ProfileConfig::new_default("test", "Test", 1);
    profile.play.additional_rules = vec![RuleMode::NantokaMania.into(), RuleMode::Lr2Oraja.into()];
    let mut session =
        prepared_for_rules(input.clone(), super::result_settlement::single_note_chart(), &profile);
    let mut audio = AudioEngine::new(1_000_000);
    let advance = |s: &mut GameSession, audio: &mut AudioEngine, time: u64| {
        s.audio_clock.current_frame.store(time, Ordering::Relaxed);
        advance_session_frame(s, audio);
    };
    advance(&mut session, &mut audio, 1);
    // A secondary HARD failure freezes that result while the others keep playing.
    let other = &mut session.comparisons[0].session;
    other.gauge = bmz_gameplay::gauge::GaugeState::new(bmz_core::clear::GaugeType::Hard, 160.0, 1);
    other.gauge.set_initial_value(0.0);
    advance(&mut session, &mut audio, 500_000);
    let early = &session.comparisons[0];
    assert_eq!(early.session.state, PlayState::Failed);
    assert!(!early.interrupted);
    assert_eq!(early.session.scoring_closed_at, Some(TimeUs(500_000)));
    assert_eq!(session.scoring_closed_at, None);
    assert!(session.request_manual_stop());
    advance(&mut session, &mut audio, 510_000);
    let remaining = &session.comparisons[1];
    assert!(remaining.interrupted);
    assert_eq!(remaining.session.scoring_closed_at, session.scoring_closed_at);
    assert_eq!(session.comparisons[0].session.scoring_closed_at, Some(TimeUs(500_000)));
}

#[test]
fn later_rule_keeps_receiving_inputs_after_primary_settlement() {
    use super::result_settlement::{key, single_note_chart};
    let chart = single_note_chart();
    let mut profile = crate::config::profile_config::ProfileConfig::new_default("test", "Test", 1);
    let mut margins = RuleMode::ALL.map(|rule| {
        profile.play.rule_mode = rule;
        let session = prepared_for_rules(SharedInputBackend::default(), chart.clone(), &profile);
        (session.judge.core.window_set.result_settle_margin_us(), rule)
    });
    margins.sort_by_key(|(margin, _)| *margin);
    let [(short, primary), .., (long, secondary)] = margins;
    assert!(short < long);
    let make_run = |rule, additional_rules| {
        let mut profile = profile.clone();
        profile.play.rule_mode = rule;
        profile.play.additional_rules = additional_rules;
        let input = SharedInputBackend::default();
        let mut s = prepared_for_rules(input.clone(), chart.clone(), &profile);
        s.offsets.input_offset_us = -10_000;
        let mut audio = AudioEngine::new(1_000_000);
        let mut saw_primary_closed = false;
        for ms in 0..2000 {
            let at = ms * 1000;
            s.audio_clock.current_frame.store(at as u64, Ordering::Relaxed);
            if ms == 1010 || ms == 1020 {
                input.push_shared_event(key(
                    if ms == 1010 { InputKind::Press } else { InputKind::Release },
                    ms,
                ));
            }
            let between = 1_000_000 + short + 15_000;
            if at >= between && at < between + 1000 {
                if !s.comparisons.is_empty() {
                    assert!(s.scoring_closed_at.is_some());
                    assert!(s.comparisons[0].session.scoring_closed_at.is_none());
                    saw_primary_closed = true;
                }
                input.push_shared_event(key(InputKind::Press, ms));
            }
            advance_session_frame(&mut s, &mut audio);
        }
        assert!(s.comparisons.is_empty() || saw_primary_closed);
        s
    };
    let single = make_run(secondary, vec![]);
    let multi = make_run(primary, vec![secondary.into()]);
    let comparison = &multi.comparisons[0].session;
    assert_eq!(summary(comparison), summary(&single));
    assert_eq!(comparison.gauge, single.gauge);
    assert_eq!(comparison.scoring_closed_at, single.scoring_closed_at);
    assert!(multi.scoring_closed_at < comparison.scoring_closed_at);
    assert_eq!(multi.replay_recorder.events.len(), 2);
}

fn run_rules(
    chart: Arc<PlayableChart>,
    primary: RuleMode,
    additional: &[RuleMode],
) -> (GameSession, Vec<bmz_render::snapshot::ResultGraphSnapshot>) {
    let input = SharedInputBackend::default();
    let mut profile = crate::config::profile_config::ProfileConfig::new_default("test", "Test", 1);
    profile.play.rule_mode = primary;
    profile.play.additional_rules = additional.iter().map(|rule| (*rule).into()).collect();
    let mut session = prepared_for_rules(input.clone(), chart.clone(), &profile);
    let mut audio = AudioEngine::new(1_000_000);
    let mut graphs = vec![ResultGraphCollector::for_runtime(&chart); 1 + session.comparisons.len()];
    for tick in (0..=2500).step_by(10) {
        session.audio_clock.current_frame.store(tick as u64 * 1000, Ordering::Relaxed);
        for event in events(tick) {
            input.push_shared_event(event);
        }
        let frame = advance_session_frame(&mut session, &mut audio);
        graphs[0].record_runtime_frame(&session, &frame);
        if let Some(end) = session.scoring_closed_at {
            graphs[0].record_terminal_gauges(&session.gauge, end);
        }
        for (graph, rule) in graphs[1..].iter_mut().zip(&session.comparisons) {
            graph.record_scoring_frame(
                &rule.session,
                frame.times.audio_now,
                &rule.frame_judgements,
            );
            if let Some(end) = rule.session.scoring_closed_at {
                graph.record_terminal_gauges(&rule.session.gauge, end);
            }
        }
    }
    let graphs = graphs
        .into_iter()
        .zip(std::iter::once(&session).chain(session.comparisons.iter().map(|c| &c.session)))
        .map(|(g, s)| g.snapshot_for_session(s))
        .collect();
    (session, graphs)
}

#[test]
#[ignore = "manual CPU measurement; run alone with --ignored --nocapture"]
fn measure_dense_chart_rule_scoring() {
    let mut chart = super::result_settlement::single_note_chart();
    let dense = Arc::make_mut(&mut chart);
    let tap = dense.lane_notes[Lane::Key1.index()][0].clone();
    dense.lane_notes = std::array::from_fn(|_| Vec::new());
    dense.total_notes = 1600;
    dense.end_time = TimeUs(10_000_000);
    for chord in 0..400 {
        for (index, lane) in
            [Lane::Key1, Lane::Key2, Lane::Key3, Lane::Key4].into_iter().enumerate()
        {
            let time = (chord + 1) * 25_000;
            dense.lane_notes[lane.index()].push(NoteEvent {
                lane,
                time: TimeUs(time),
                tick: ChartTick(bmz_chart::timing::us_to_ticks(time, 120.0)),
                id: NoteId((chord * 4 + index as i64) as u32),
                ..tap.clone()
            });
        }
    }
    let mut frames = RuleMode::ALL.map(|_| Vec::new());
    let mut input_frames = frames.clone();
    for pass in 0..=frames.len() {
        for step in 0..frames.len() {
            let count = (step + pass) % frames.len();
            let mut profile =
                crate::config::profile_config::ProfileConfig::new_default("test", "Test", 1);
            profile.play.additional_rules =
                RuleMode::ALL[1..=count].iter().map(|rule| (*rule).into()).collect();
            let input = SharedInputBackend::default();
            let mut session = prepared_for_rules(input.clone(), chart.clone(), &profile);
            let mut audio = bmz_audio::queue::ScheduledSoundQueue::new();
            for ms in 1..=10_020 {
                session.audio_clock.current_frame.store(ms * 1000, Ordering::Relaxed);
                let edge = match ms % 25 {
                    0 if ms <= 10_000 => Some(InputKind::Press),
                    10 if ms >= 25 => Some(InputKind::Release),
                    _ => None,
                };
                if let Some(kind) = edge {
                    for control in ["Z", "S", "X", "D"] {
                        let mut event = super::result_settlement::key(kind, ms as i64);
                        event.control = keyboard_control(control);
                        input.push_shared_event(event);
                    }
                }
                let start = Instant::now();
                advance_session_frame(&mut session, &mut audio);
                let nanos = start.elapsed().as_nanos();
                if pass > 0 {
                    frames[count].push(nanos);
                    if edge.is_some() {
                        input_frames[count].push(nanos);
                    }
                }
            }
            assert_eq!(session.score.past_notes, 1600);
        }
    }
    for (i, (all, input)) in frames.iter_mut().zip(&mut input_frames).enumerate() {
        let stats = |values: &mut Vec<u128>| {
            values.sort_unstable();
            [50, 95, 99].map(|p| values[values.len() * p / 100] as f64 / 1000.0)
        };
        println!(
            "{} rules, update us p50/p95/p99 {:?}, updates with input {:?}",
            i + 1,
            stats(all),
            stats(input)
        );
    }
}

#[test]
fn simultaneous_rules_match_single_runs_including_ln_cn_hcn_mines_and_all_gauges() {
    for mode in [KeyMode::K7, KeyMode::K9] {
        let mut chart = chart();
        Arc::make_mut(&mut chart).metadata.key_modes =
            bmz_core::key_mode::PlayKeyModes::from_import(mode);
        let singles = RuleMode::ALL.map(|rule| run_rules(chart.clone(), rule, &[]));
        for primary in RuleMode::ALL {
            let (multi, graphs) = run_rules(chart.clone(), primary, &RuleMode::ALL);
            assert_eq!(multi.comparisons.len(), RuleMode::ALL.len() - 1);
            for (i, s) in std::iter::once(&multi)
                .chain(multi.comparisons.iter().map(|c| &c.session))
                .enumerate()
            {
                let (single, baseline) =
                    singles.iter().find(|(b, _)| b.rule_mode == s.rule_mode).unwrap();
                assert_eq!(summary(s), summary(single), "{mode:?} {primary:?} {:?}", s.rule_mode);
                assert_eq!(s.score.ghost, single.score.ghost);
                assert_eq!(s.gauge, single.gauge);
                assert_eq!(s.scoring_closed_at, single.scoring_closed_at);
                assert_eq!(graphs[i], baseline[0]);
                if i == 0 {
                    assert_eq!(s.replay_recorder.events, single.replay_recorder.events);
                } else {
                    assert!(s.replay_recorder.events.is_empty());
                    assert!(Arc::ptr_eq(&s.chart, &multi.chart));
                    assert!(Arc::ptr_eq(
                        s.judge.chart_index().unwrap(),
                        multi.judge.chart_index().unwrap()
                    ));
                }
            }
        }
    }
}

fn plugin_slot(
    id: &str,
    rule: Result<Arc<bmz_gameplay::plugin_rule::PluginRule>, String>,
) -> crate::screens::play_session::AdditionalPluginSlot {
    crate::screens::play_session::AdditionalPluginSlot { id: id.to_owned(), rule }
}

/// `run_rules` と同じ進め方で、追加ルールに判定プラグインも入れて走らせる。
fn run_with_plugins(
    primary: RuleMode,
    additional: &[RuleMode],
    plugins: Vec<crate::screens::play_session::AdditionalPluginSlot>,
) -> GameSession {
    let chart = chart();
    let input = SharedInputBackend::default();
    let mut profile = crate::config::profile_config::ProfileConfig::new_default("test", "Test", 1);
    profile.play.rule_mode = primary;
    profile.play.additional_rules = additional.iter().map(|rule| (*rule).into()).collect();
    let mut session = prepared_for_rules_with_plugins(input.clone(), chart, &profile, plugins);
    let mut audio = AudioEngine::new(1_000_000);
    for tick in (0..=2500).step_by(10) {
        session.audio_clock.current_frame.store(tick as u64 * 1000, Ordering::Relaxed);
        for event in events(tick) {
            input.push_shared_event(event);
        }
        advance_session_frame(&mut session, &mut audio);
    }
    session
}

fn named_rule(id: &str) -> Arc<bmz_gameplay::plugin_rule::PluginRule> {
    crate::judge_plugins::test_support::plugin_rule_from_wat(
        id,
        crate::judge_plugins::test_support::FIXED_WINDOW_WAT,
    )
}

#[test]
fn plugin_additional_rules_do_not_change_the_primary_result() {
    let baseline = run_with_plugins(RuleMode::Beatoraja, &[RuleMode::Dx], Vec::new());
    let with_plugins = run_with_plugins(
        RuleMode::Beatoraja,
        &[RuleMode::Dx],
        vec![
            plugin_slot("first", Ok(named_rule("first"))),
            plugin_slot("second", Ok(named_rule("second"))),
        ],
    );
    assert_eq!(with_plugins.comparisons.len(), 3);
    assert_eq!(summary(&with_plugins), summary(&baseline));
    assert_eq!(with_plugins.gauge, baseline.gauge);
    assert_eq!(with_plugins.score.ghost, baseline.score.ghost);
    assert_eq!(with_plugins.scoring_closed_at, baseline.scoring_closed_at);
    assert_eq!(with_plugins.replay_recorder.events, baseline.replay_recorder.events);
    // 内蔵の追加ルールの結果も同じ。主ルールは内蔵のまま（IR に送れる判定のまま）。
    assert_eq!(
        summary(&with_plugins.comparisons[0].session),
        summary(&baseline.comparisons[0].session)
    );
    assert!(with_plugins.judge.plugin().is_none());
    // プラグインの追加ルールは、プラグインの規則で別に採点され、記録しない入力を持たない。
    for (comparison, id) in with_plugins.comparisons[1..].iter().zip(["first", "second"]) {
        assert_eq!(comparison.plugin_id.as_deref(), Some(id));
        assert_eq!(comparison.session.judge.plugin().map(|rule| rule.id()), Some(id));
        assert!(comparison.plugin_failure.is_none());
        assert!(comparison.session.replay_recorder.events.is_empty());
        assert!(comparison.session.score.past_notes > 0);
    }
}

#[test]
fn a_failing_or_missing_plugin_stops_only_its_own_additional_rule() {
    use crate::judge_plugins::test_support::looping_press_rule;
    let baseline = run_with_plugins(RuleMode::Beatoraja, &[], Vec::new());
    let run = run_with_plugins(
        RuleMode::Beatoraja,
        &[],
        vec![
            plugin_slot("looping", Ok(looping_press_rule("looping"))),
            plugin_slot("gone", Err("gone: missing".to_owned())),
            plugin_slot("fine", Ok(named_rule("fine"))),
        ],
    );
    assert_eq!(run.comparisons.len(), 3);
    // 主ルールは、プラグインが失敗しても最後まで同じ結果で続く。
    assert_ne!(run.state, PlayState::Failed);
    assert!(!run.manually_stopped);
    assert_eq!(summary(&run), summary(&baseline));
    assert_eq!(run.gauge, baseline.gauge);
    assert_eq!(run.scoring_closed_at, baseline.scoring_closed_at);
    assert_eq!(run.replay_recorder.events, baseline.replay_recorder.events);
    let [looping, gone, fine] = &run.comparisons[..] else { unreachable!() };
    // 実行の失敗（fuel 切れ）：その追加ルールだけ止まり、理由が残る。
    assert!(looping.plugin_failure.is_some());
    assert!(looping.interrupted);
    assert_eq!(looping.session.state, PlayState::Failed);
    assert!(looping.session.scoring_closed_at.is_some());
    // 読み込みの失敗：最初から止まっていて、理由が残る。
    assert_eq!(gone.plugin_failure.as_deref(), Some("gone: missing"));
    assert_eq!(gone.plugin_id.as_deref(), Some("gone"));
    assert_eq!(gone.session.state, PlayState::Failed);
    assert_eq!(gone.session.score.past_notes, 0);
    // ほかのプラグインは、失敗した追加ルールに引きずられず最後まで採点する。
    assert!(fine.plugin_failure.is_none());
    assert!(!fine.interrupted);
    assert!(fine.session.score.past_notes > 0);
}

/// 追加ルールの判定プラグインが、主ルールの 1 フレームの処理時間にどれだけ足されるかを測る。
/// `burn` は 1 回の呼び出しで回す繰り返しの数（0 = 軽いプラグイン。20000 で fuel の上限の近く）。
#[test]
#[ignore = "manual CPU measurement; run alone with --ignored --nocapture"]
fn measure_dense_chart_plugin_rule_scoring() {
    let mut chart = super::result_settlement::single_note_chart();
    let dense = Arc::make_mut(&mut chart);
    let tap = dense.lane_notes[Lane::Key1.index()][0].clone();
    dense.lane_notes = std::array::from_fn(|_| Vec::new());
    dense.total_notes = 1600;
    dense.end_time = TimeUs(10_000_000);
    for chord in 0..400 {
        for (index, lane) in
            [Lane::Key1, Lane::Key2, Lane::Key3, Lane::Key4].into_iter().enumerate()
        {
            let time = (chord + 1) * 25_000;
            dense.lane_notes[lane.index()].push(NoteEvent {
                lane,
                time: TimeUs(time),
                tick: ChartTick(bmz_chart::timing::us_to_ticks(time, 120.0)),
                id: NoteId((chord * 4 + index as i64) as u32),
                ..tap.clone()
            });
        }
    }
    let burns: [Option<u32>; 4] = [None, Some(0), Some(2_000), Some(20_000)];
    let mut frames: Vec<Vec<u128>> = vec![Vec::new(); burns.len() * 2];
    for pass in 0..4 {
        for (slot, burn) in burns.iter().enumerate() {
            for plugin_count in [1usize, 2] {
                let Some(burn) = burn else {
                    if plugin_count == 2 {
                        continue;
                    }
                    // 追加ルールなし（基準）。
                    let profile = crate::config::profile_config::ProfileConfig::new_default(
                        "test", "Test", 1,
                    );
                    let nanos = run_dense(&chart, &profile, Vec::new());
                    if pass > 0 {
                        frames[slot * 2].extend(nanos);
                    }
                    continue;
                };
                let profile =
                    crate::config::profile_config::ProfileConfig::new_default("test", "Test", 1);
                let plugins = (0..plugin_count)
                    .map(|i| {
                        let id = format!("p{i}");
                        plugin_slot(
                            &id,
                            Ok(crate::judge_plugins::test_support::burning_rule(&id, *burn)),
                        )
                    })
                    .collect();
                let nanos = run_dense(&chart, &profile, plugins);
                if pass > 0 {
                    frames[slot * 2 + plugin_count - 1].extend(nanos);
                }
            }
        }
    }
    for (index, values) in frames.iter_mut().enumerate() {
        if values.is_empty() {
            continue;
        }
        values.sort_unstable();
        let [p50, p95, p99] = [50, 95, 99].map(|p| values[values.len() * p / 100] as f64 / 1000.0);
        let max = *values.last().unwrap() as f64 / 1000.0;
        let (burn, count) = (burns[index / 2], index % 2 + 1);
        match burn {
            None => println!(
                "no additional plugin: update us p50/p95/p99/max {p50:.1} {p95:.1} {p99:.1} {max:.1}"
            ),
            Some(burn) => println!(
                "{count} plugin(s), burn {burn}: update us p50/p95/p99/max {p50:.1} {p95:.1} {p99:.1} {max:.1}"
            ),
        }
    }
}

fn run_dense(
    chart: &Arc<PlayableChart>,
    profile: &crate::config::profile_config::ProfileConfig,
    plugins: Vec<crate::screens::play_session::AdditionalPluginSlot>,
) -> Vec<u128> {
    let input = SharedInputBackend::default();
    let mut session =
        prepared_for_rules_with_plugins(input.clone(), chart.clone(), profile, plugins);
    let mut audio = bmz_audio::queue::ScheduledSoundQueue::new();
    let mut nanos = Vec::new();
    for ms in 1..=10_020 {
        session.audio_clock.current_frame.store(ms * 1000, Ordering::Relaxed);
        let edge = match ms % 25 {
            0 if ms <= 10_000 => Some(InputKind::Press),
            10 if ms >= 25 => Some(InputKind::Release),
            _ => None,
        };
        if let Some(kind) = edge {
            for control in ["Z", "S", "X", "D"] {
                let mut event = super::result_settlement::key(kind, ms as i64);
                event.control = keyboard_control(control);
                input.push_shared_event(event);
            }
        }
        let start = Instant::now();
        advance_session_frame(&mut session, &mut audio);
        nanos.push(start.elapsed().as_nanos());
    }
    assert_eq!(session.score.past_notes, 1600);
    for comparison in &session.comparisons {
        assert!(comparison.plugin_failure.is_none(), "{:?}", comparison.plugin_failure);
    }
    nanos
}
