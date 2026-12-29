//! 3ルール（Beatoraja / Lr2Oraja / Dx）とナントカマニアの「同じ入力 → 同じ判定・ゲージ・スコア」金のテスト。
//!
//! 判定プラグインの下ごしらえ（Issue #67 の P0）で、`RuleMode` の分岐を
//! 整理したときに挙動が変わっていないことを確かめるために作った。
//! 期待値は `testdata/rule_golden/` に置き、仕様を変えたときだけ作り直す。
//!
//! - `matrix.txt`：判定窓・判定ランク・ゲージ定義・TOTAL・コンボ切れの表（純関数）。
//! - `session_<rule>.txt`：決めた入力列を `GameSession` に流した結果（判定・ゲージ・スコア）。
//!
//! 差分が出たら、まず挙動が変わっていないかを疑う。仕様を直した場合だけ
//! `BMZ_UPDATE_RULE_GOLDEN=1 cargo test -p bmz-gameplay rule_golden` で作り直し、
//! 変えた理由を docs/rule.md とコミットメッセージに書く。
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Mutex;

use bmz_chart::model::{JudgeRankKind, JudgeRankSpec, LongNoteMode, LongNotePair, LongNoteStyle};
use bmz_core::clear::GaugeType;
use bmz_core::key_mode::PlayKeyModes;
use bmz_core::lane::KeyMode;

use super::*;
use crate::gauge::{GaugeProperty, gauge_total_for_chart_and_rule_mode, gauge_total_for_play};
use crate::input::backend::{
    DeviceId, DeviceInputEvent, DeviceTimestamp, InputBackend, PhysicalControl,
};
use crate::input::binding::{BindingEntry, LaneBinding};
use crate::judge::model::JudgeAlgorithm;
use crate::judge::window::DxPopJudgeRevision;
use crate::judge::window::{
    JudgeWindowRates, judge_percent_at_time_for_keymode,
    judge_rank_spec_to_percent_optional_for_keymode_and_rule_mode,
    judge_rank_to_percent_for_rule_mode, judge_rank_to_percent_optional_for_rule_mode,
    judge_windows_for_keymode_and_rule_mode, note_judge_window_for_rule_mode,
    replay_judge_windows_for_keymode_and_rule_mode, scale_judge_windows_for_playback_rate,
};
use crate::score::empty_poor_breaks_combo_for_rule_mode;

/// 期待値を作ったときの 3 ルール。後から入った LR2 は `lr2_*` のテストで見る。
const RULES: [RuleMode; 3] = [RuleMode::Beatoraja, RuleMode::Lr2Oraja, RuleMode::Dx];

const KEY_MODES: [KeyMode; 8] = [
    KeyMode::K4,
    KeyMode::K5,
    KeyMode::K6,
    KeyMode::K7,
    KeyMode::K8,
    KeyMode::K9,
    KeyMode::K10,
    KeyMode::K14,
];

fn golden_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testdata/rule_golden").join(name)
}

fn check_golden(name: &str, actual: &str) {
    let path = golden_path(name);
    if std::env::var_os("BMZ_UPDATE_RULE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("missing golden file {}: {error}", path.display()));
    if expected != actual {
        let first = expected
            .lines()
            .zip(actual.lines())
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| expected.lines().count().min(actual.lines().count()));
        panic!(
            "rule golden {name} differs at line {}:\n  expected: {:?}\n  actual:   {:?}",
            first + 1,
            expected.lines().nth(first),
            actual.lines().nth(first)
        );
    }
}

// ---------------------------------------------------------------------------
// 表（純関数）
// ---------------------------------------------------------------------------

fn matrix_dump(rules: &[RuleMode]) -> String {
    let mut out = String::new();
    let specs: [(&str, Option<JudgeRankSpec>); 9] = [
        ("none", None),
        ("rank-1", Some(JudgeRankSpec { value: -1, kind: JudgeRankKind::BmsRank })),
        ("rank0", Some(JudgeRankSpec { value: 0, kind: JudgeRankKind::BmsRank })),
        ("rank2", Some(JudgeRankSpec { value: 2, kind: JudgeRankKind::BmsRank })),
        ("rank4", Some(JudgeRankSpec { value: 4, kind: JudgeRankKind::BmsRank })),
        ("rank5", Some(JudgeRankSpec { value: 5, kind: JudgeRankKind::BmsRank })),
        ("defex100", Some(JudgeRankSpec { value: 100, kind: JudgeRankKind::DefExRank })),
        ("defex0", Some(JudgeRankSpec { value: 0, kind: JudgeRankKind::DefExRank })),
        ("bmson0", Some(JudgeRankSpec { value: 0, kind: JudgeRankKind::BmsonJudgeRank })),
    ];
    for &rule in rules {
        let _ = writeln!(out, "## rule {rule:?}");
        for rank in -1..=5 {
            let _ = writeln!(
                out,
                "rank {rank}: percent={} optional={}",
                judge_rank_to_percent_for_rule_mode(rank, rule),
                judge_rank_to_percent_optional_for_rule_mode(Some(rank), rule),
            );
        }
        let _ = writeln!(
            out,
            "rank none: {}",
            judge_rank_to_percent_optional_for_rule_mode(None, rule)
        );
        for key_mode in KEY_MODES {
            let rule_keys = PlayKeyModes::from_import(key_mode).rule();
            for (name, spec) in &specs {
                let _ = writeln!(
                    out,
                    "spec {key_mode:?} {name}: {}",
                    judge_rank_spec_to_percent_optional_for_keymode_and_rule_mode(
                        *spec, rule_keys, rule
                    )
                );
            }
        }
        for key_mode in KEY_MODES {
            let rule_keys = PlayKeyModes::from_import(key_mode).rule();
            let _ = writeln!(
                out,
                "empty_poor_breaks_combo {key_mode:?}: {}",
                empty_poor_breaks_combo_for_rule_mode(rule_keys, rule)
            );
            let _ = writeln!(
                out,
                "note_window {key_mode:?}: {:?}",
                note_judge_window_for_rule_mode(rule_keys, rule)
            );
            let base = judge_windows_for_keymode_and_rule_mode(rule_keys, rule);
            let _ = writeln!(out, "windows {key_mode:?}: {base:?}");
            for legacy in [false, true] {
                let revision =
                    if legacy { DxPopJudgeRevision::Legacy } else { DxPopJudgeRevision::Current };
                let _ = writeln!(
                    out,
                    "replay_windows {key_mode:?} legacy={legacy}: {:?}",
                    replay_judge_windows_for_keymode_and_rule_mode(rule_keys, rule, revision)
                );
            }
            for percent in [25, 33, 50, 70, 75, 100, 125] {
                let ranked = JudgeWindowRates::default().for_rank(base, percent, rule, rule_keys);
                let _ = writeln!(out, "ranked {key_mode:?} {percent}%: {ranked:?}");
            }
            let _ = writeln!(
                out,
                "scaled {key_mode:?}: {:?}",
                scale_judge_windows_for_playback_rate(base, 150)
            );
            let events = [
                bmz_chart::model::JudgeRankEvent {
                    tick: ChartTick(0),
                    time: TimeUs(1_000_000),
                    rank_percent: 50,
                },
                bmz_chart::model::JudgeRankEvent {
                    tick: ChartTick(0),
                    time: TimeUs(2_000_000),
                    rank_percent: 125,
                },
            ];
            for now in [0, 1_500_000, 3_000_000] {
                let _ = writeln!(
                    out,
                    "percent_at {key_mode:?} t={now}: {}",
                    judge_percent_at_time_for_keymode(
                        Some(JudgeRankSpec { value: 3, kind: JudgeRankKind::BmsRank }),
                        &events,
                        TimeUs(now),
                        rule_keys,
                        rule,
                    )
                );
            }
        }
        for total_notes in [0, 1, 100, 400, 700, 1600, 3500] {
            let _ = writeln!(
                out,
                "total n={total_notes}: default={} meta={}",
                gauge_total_for_chart_and_rule_mode(None, total_notes, rule),
                gauge_total_for_chart_and_rule_mode(Some(300.0), total_notes, rule),
            );
            let mut metadata = ChartMetadata::default();
            let _ = writeln!(
                out,
                "total_for_play n={total_notes}: {}",
                gauge_total_for_play(&metadata, total_notes, rule)
            );
            metadata.bmson_total_percent = Some(150.0);
            let _ = writeln!(
                out,
                "total_for_play bmson150 n={total_notes}: {}",
                gauge_total_for_play(&metadata, total_notes, rule)
            );
        }
        for key_mode in [KeyMode::K5, KeyMode::K7, KeyMode::K9] {
            let rule_keys = PlayKeyModes::from_import(key_mode).rule();
            for property in [
                GaugeProperty::FiveKeys,
                GaugeProperty::SevenKeys,
                GaugeProperty::Pms,
                GaugeProperty::Keyboard,
                GaugeProperty::Lr2,
            ] {
                for total_notes in [100, 1600] {
                    let gauge = GaugeState::new_with_property_and_rule_mode_and_keymode(
                        GaugeType::Normal,
                        260.0,
                        total_notes,
                        property,
                        rule,
                        rule_keys,
                    );
                    for single in &gauge.gauges {
                        // `legacy` は LR2 だけの欄。3 ルールでは空のままであることを確かめる。
                        assert!(single.definition.legacy.is_none());
                        let definition = format!("{:?}", single.definition);
                        let _ = writeln!(
                            out,
                            "gauge {key_mode:?} {property:?} n={total_notes} {:?}: {}",
                            single.definition.gauge_type,
                            definition.replace(", legacy: None", "").replace(", units: None", "")
                        );
                    }
                }
            }
        }
        for key_mode in KEY_MODES {
            let rule_keys = PlayKeyModes::from_import(key_mode).rule();
            let _ = writeln!(
                out,
                "property_default {key_mode:?}: {:?} explicit_pms={:?}",
                GaugeProperty::for_rule_mode(rule_keys, rule, None),
                GaugeProperty::for_rule_mode(rule_keys, rule, Some(GaugeProperty::Pms)),
            );
        }
    }
    out
}

#[test]
fn rule_golden_matrix() {
    check_golden("matrix.txt", &matrix_dump(&RULES));
}

#[test]
fn rule_golden_matrix_nantoka_mania() {
    check_golden("matrix_nantoka_mania.txt", &matrix_dump(&[RuleMode::NantokaMania]));
}

// ---------------------------------------------------------------------------
// 決めた入力列を GameSession に流す
// ---------------------------------------------------------------------------

const KEYS: [(&str, Lane); 7] = [
    ("Q", Lane::Scratch),
    ("A", Lane::Key1),
    ("B", Lane::Key2),
    ("C", Lane::Key3),
    ("D", Lane::Key4),
    ("E", Lane::Key5),
    ("F", Lane::Key6),
];

#[derive(Clone, Default)]
pub(super) struct KeysBackend(Arc<Mutex<Vec<DeviceInputEvent>>>);

impl KeysBackend {
    pub(super) fn push(&self, key: &str, kind: InputKind) {
        self.0.lock().unwrap().push(DeviceInputEvent {
            device: DeviceId(1),
            control: PhysicalControl::KeyboardKey(key.to_string()),
            kind,
            timestamp: DeviceTimestamp::Unknown,
            bounce_policy: Default::default(),
        });
    }
}

impl InputBackend for KeysBackend {
    fn drain_events(&mut self) -> Vec<DeviceInputEvent> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

pub(super) fn note(
    id: u32,
    lane: Lane,
    kind: NoteKind,
    time: i64,
    damage: Option<f64>,
) -> NoteEvent {
    NoteEvent {
        id: NoteId(id),
        lane,
        kind,
        tick: ChartTick(0),
        sub_tick: 0,
        time: TimeUs(time),
        sound: Some(SoundId(7)),
        layered_sounds: Vec::new(),
        damage,
    }
}

pub(super) fn long_pair(
    lane: Lane,
    mode: LongNoteMode,
    start: u32,
    end: u32,
    from: i64,
    to: i64,
) -> LongNotePair {
    LongNotePair {
        lane,
        style: LongNoteStyle::ChannelPair,
        mode: Some(mode),
        start_note_id: NoteId(start),
        end_note_id: NoteId(end),
        start_tick: ChartTick(0),
        start_sub_tick: 0,
        end_tick: ChartTick(0),
        end_sub_tick: 0,
        start_time: TimeUs(from),
        end_time: TimeUs(to),
        sound: Some(SoundId(7)),
    }
}

pub(super) fn advance_at(
    session: &mut GameSession,
    audio: &mut TestAudio,
    now: i64,
) -> SessionFrame {
    session.audio_clock.pause_at(TimeUs(now));
    advance_session_frame(session, audio)
}

pub(super) fn scenario_chart(key_mode: KeyMode, rank: Option<JudgeRankSpec>) -> PlayableChart {
    let mut chart = chart_with_keysound();
    chart.lane_notes = std::array::from_fn(|_| Vec::new());
    chart.metadata.key_modes = PlayKeyModes::from_import(key_mode);
    chart.metadata.judge_rank_spec = rank;
    let has_scratch = !matches!(key_mode, KeyMode::K9);
    let mut push = |note: NoteEvent| chart.lane_notes[note.lane.index()].push(note);
    // Key1: 通常ノート。PG / 遅いGR / 早いGD / 遅いBAD / 見逃し / 空POOR後の押し直し。
    for (id, time) in [
        (1, 1_000_000),
        (2, 2_000_000),
        (3, 3_000_000),
        (4, 4_000_000),
        (5, 5_000_000),
        (6, 5_500_000),
    ] {
        push(note(id, Lane::Key1, NoteKind::Tap, time, None));
    }
    // Key2: LN（遅い離し）と CN（早離し）。
    push(note(10, Lane::Key2, NoteKind::LongStart, 6_000_000, None));
    push(note(11, Lane::Key2, NoteKind::LongEnd, 7_000_000, None));
    push(note(12, Lane::Key2, NoteKind::LongStart, 8_000_000, None));
    push(note(13, Lane::Key2, NoteKind::LongEnd, 9_000_000, None));
    // Key3: HCN（早離し → 掴み直し → 終端で離す）。
    push(note(20, Lane::Key3, NoteKind::LongStart, 10_000_000, None));
    push(note(21, Lane::Key3, NoteKind::LongEnd, 11_000_000, None));
    // Key4: 空POOR のあとの通常ノート。
    push(note(30, Lane::Key4, NoteKind::Tap, 12_000_000, None));
    // Key5: 地雷。
    push(note(40, Lane::Key5, NoteKind::Mine, 12_500_000, Some(10.0)));
    // Key6: 押さずに見逃すノート。
    push(note(50, Lane::Key6, NoteKind::Tap, 12_800_000, None));
    if has_scratch {
        push(note(60, Lane::Scratch, NoteKind::Tap, 13_000_000, None));
    }
    chart.long_notes = vec![
        long_pair(Lane::Key2, LongNoteMode::Ln, 10, 11, 6_000_000, 7_000_000),
        long_pair(Lane::Key2, LongNoteMode::Cn, 12, 13, 8_000_000, 9_000_000),
        long_pair(Lane::Key3, LongNoteMode::Hcn, 20, 21, 10_000_000, 11_000_000),
    ];
    chart.end_time = TimeUs(14_000_000);
    // `total_notes` は採点対象の先頭ノート数（CN / HCN の終端は採点側で足される）。
    chart.total_notes =
        chart.lane_notes.iter().flatten().filter(|note| note.kind.is_scored_head()).count() as u32;
    chart
}

/// (時刻 µs, キー, 押す=true)
const INPUTS: [(i64, &str, bool); 24] = [
    (1_000_000, "A", true),
    (1_050_000, "A", false),
    (2_035_000, "A", true),
    (2_100_000, "A", false),
    (2_910_000, "A", true),
    (3_000_000, "A", false),
    (4_150_000, "A", true),
    (4_300_000, "A", false),
    (5_200_000, "A", true),
    (5_300_000, "A", false),
    (5_510_000, "A", true),
    (5_600_000, "A", false),
    (6_020_000, "B", true),
    (7_080_000, "B", false),
    (8_000_000, "B", true),
    (8_600_000, "B", false),
    (10_000_000, "C", true),
    (10_300_000, "C", false),
    (10_550_000, "C", true),
    (11_000_000, "C", false),
    (11_400_000, "D", true),
    (11_500_000, "D", false),
    (12_000_000, "D", true),
    (12_100_000, "D", false),
];

/// 上の表のあとに続く入力（地雷の押下・スクラッチ）。
const INPUTS_TAIL: [(i64, &str, bool); 5] = [
    (12_400_000, "E", true),
    (12_600_000, "E", false),
    (12_950_000, "Q", true),
    (13_100_000, "Q", false),
    (13_200_000, "A", true),
];

fn scenario_session(
    rule: RuleMode,
    key_mode: KeyMode,
    rank: Option<JudgeRankSpec>,
) -> (GameSession, KeysBackend) {
    session_with_chart(rule, key_mode, scenario_chart(key_mode, rank))
}

pub(super) fn session_with_chart(
    rule: RuleMode,
    key_mode: KeyMode,
    chart: PlayableChart,
) -> (GameSession, KeysBackend) {
    let chart = Arc::new(chart);
    let mut session = session_with_autoplay_chart(Arc::clone(&chart));
    let key_mode = PlayKeyModes::from_import(key_mode).rule();
    let scored = scored_note_count(&chart);
    let base = judge_windows_for_keymode_and_rule_mode(key_mode, rule);
    let rates = JudgeWindowRates::default();
    session.rule_mode = rule;
    session.scored_total_notes = scored;
    session.base_judge_windows = base;
    session.base_judge_window = base.note;
    session.judge = JudgeEngine::new_with_window_set_algorithm_and_keymode(
        scale_judge_windows_for_playback_rate(
            rates.for_rank(
                base,
                judge_percent_at_time_for_keymode(
                    chart.metadata.judge_rank_spec,
                    &chart.judge_rank_events,
                    TimeUs(0),
                    key_mode,
                    rule,
                ),
                rule,
                key_mode,
            ),
            100,
        ),
        rule,
        JudgeAlgorithm::Combo,
        key_mode,
    )
    .with_chart_index(Arc::clone(&chart));
    session.score = ScoreState::for_rule_mode(key_mode, rule);
    session.gauge = GaugeState::new_with_property_and_rule_mode_and_keymode(
        GaugeType::Normal,
        gauge_total_for_play(&chart.metadata, scored, rule),
        scored,
        GaugeProperty::for_rule_mode(key_mode, rule, None),
        rule,
        key_mode,
    );
    session.autoplay = None;
    let backend = KeysBackend::default();
    session.input_system = InputSystem {
        backend: Box::new(backend.clone()),
        translator: Box::new(DefaultInputTranslator {
            binding: LaneBinding {
                entries: KEYS
                    .iter()
                    .map(|(key, lane)| BindingEntry {
                        device: None,
                        control: PhysicalControl::KeyboardKey((*key).to_string()),
                        lane: *lane,
                        scratch_direction: None,
                    })
                    .collect(),
            },
        }),
        bounce_filter: Default::default(),
    };
    (session, backend)
}

fn session_dump(
    rule: RuleMode,
    key_mode: KeyMode,
    rank_name: &str,
    rank: Option<JudgeRankSpec>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "## {rule:?} {key_mode:?} rank={rank_name}");
    let (mut session, backend) = scenario_session(rule, key_mode, rank);
    let _ = writeln!(
        out,
        "windows: {:?}\ntotal_notes={} scored={}",
        session.judge.core.window_set, session.chart.total_notes, session.scored_total_notes
    );
    let mut audio = TestAudio::default();
    let mut steps: Vec<(i64, Option<(&str, bool)>)> = INPUTS
        .iter()
        .chain(INPUTS_TAIL.iter())
        .map(|(time, key, press)| (*time, Some((*key, *press))))
        .collect();
    // 入力のない区間（HCN の維持・見逃し）も確かめる。
    for time in [
        10_150_000, 10_450_000, 10_800_000, 12_300_000, 12_900_000, 13_500_000, 14_000_000,
        15_000_000,
    ] {
        steps.push((time, None));
    }
    steps.sort_by_key(|(time, _)| *time);
    for (time, input) in steps {
        if key_mode == KeyMode::K9 && matches!(input, Some(("Q", _))) {
            continue;
        }
        if let Some((key, press)) = input {
            backend.push(key, if press { InputKind::Press } else { InputKind::Release });
        }
        let frame = advance_at(&mut session, &mut audio, time);
        let _ = writeln!(
            out,
            "t={time} input={input:?} state={:?} gauge={:?} combo={} ex={}",
            frame.state,
            session.gauge.current().value,
            session.score.combo,
            session.score.ex_score(),
        );
        for event in &frame.judgements {
            let _ = writeln!(
                out,
                "  judge note={:?} lane={:?} {:?} {:?} delta={} time={} score={} advance={}",
                event.note_id.map(|id| id.0),
                event.lane,
                event.judge,
                event.side,
                event.delta.0,
                event.time.0,
                event.affects_score,
                event.advances_score,
            );
        }
        for mine in &frame.mine_hits {
            let _ = writeln!(
                out,
                "  mine note={} damage={} time={}",
                mine.note_id.0, mine.damage, mine.time.0
            );
        }
    }
    let _ = writeln!(out, "judges={:?}", session.score.judges);
    let _ = writeln!(
        out,
        "combo={} max_combo={} past_notes={} ex={} bp={} ghost={:?}",
        session.score.combo,
        session.score.max_combo,
        session.score.past_notes,
        session.score.ex_score(),
        session.score.bp(),
        session.score.ghost,
    );
    for single in &session.gauge.gauges {
        let _ = writeln!(out, "gauge {:?} = {:?}", single.definition.gauge_type, single.value);
    }
    let _ = writeln!(out, "judged={}", {
        let mut judged: Vec<_> =
            session.judge.core.judged_notes.iter().map(|(id, judge)| (id.0, *judge)).collect();
        judged.sort_by_key(|(id, _)| *id);
        format!("{judged:?}")
    });
    out
}

fn session_golden(rule: RuleMode) -> String {
    let ranks: [(&str, Option<JudgeRankSpec>); 3] = [
        ("none", None),
        ("rank0", Some(JudgeRankSpec { value: 0, kind: JudgeRankKind::BmsRank })),
        ("rank4", Some(JudgeRankSpec { value: 4, kind: JudgeRankKind::BmsRank })),
    ];
    let mut out = String::new();
    for key_mode in [KeyMode::K5, KeyMode::K7, KeyMode::K9] {
        for (name, rank) in ranks {
            out.push_str(&session_dump(rule, key_mode, name, rank));
        }
    }
    out
}

#[test]
fn rule_golden_session_beatoraja() {
    check_golden("session_beatoraja.txt", &session_golden(RuleMode::Beatoraja));
}

#[test]
fn rule_golden_session_lr2oraja() {
    check_golden("session_lr2oraja.txt", &session_golden(RuleMode::Lr2Oraja));
}

#[test]
fn rule_golden_session_dx() {
    check_golden("session_dx.txt", &session_golden(RuleMode::Dx));
}

#[test]
fn rule_golden_session_nantoka_mania() {
    check_golden("session_nantoka_mania.txt", &session_golden(RuleMode::NantokaMania));
}
