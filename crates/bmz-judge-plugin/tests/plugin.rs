use bmz_core::{judge::Judge, judge::TimingSide, lane::Lane};
use bmz_judge_plugin::{
    Candidate, CandidateOrder, Event, EventKind, GaugeBasis, GaugeBelow, GaugeFail, GaugeScale,
    JudgePlugin, JudgeRuntime, Limits, MissTimeMode, NoteEffect, NoteKind, NoteState, PluginError,
    Response, RuleProfile, WasmiRuntime,
};

const FIXED_WINDOW: &str = include_str!("plugins/fixed_window.wat");

fn wasm(wat_text: &str) -> Vec<u8> {
    wat::parse_str(wat_text).expect("test wat is valid")
}

fn load(wat_text: &str) -> Result<Box<dyn JudgePlugin>, PluginError> {
    WasmiRuntime::default().load(&wasm(wat_text))
}

fn load_with(wat_text: &str, limits: Limits) -> Result<Box<dyn JudgePlugin>, PluginError> {
    WasmiRuntime::new(limits).load(&wasm(wat_text))
}

fn cand(note_time_us: i64, delta_us: i32) -> Candidate {
    Candidate {
        kind: NoteKind::Normal,
        state: NoteState::Unjudged,
        note_time_us,
        end_time_us: 0,
        delta_us,
    }
}

fn press(candidates: Vec<Candidate>) -> Event {
    let mut e = Event::new(EventKind::Press, Lane::Key1, 1_000_000);
    e.candidates = candidates;
    e
}

/// 必要な export だけを持つ最小のモジュール。`init` と `event` の本体と、メモリの宣言を差し替えて使う。
struct Parts<'a> {
    memory: &'a str,
    abi: i32,
    io_ptr: i32,
    io_len: i32,
    init: &'a str,
    event: &'a str,
    extra: &'a str,
}

impl Default for Parts<'_> {
    fn default() -> Self {
        Self {
            memory: "(memory (export \"memory\") 1)",
            abi: 0,
            io_ptr: 1024,
            io_len: 2048,
            // 最小の正しいプロファイル（callback_mask は全部、candidate_max = 1）。
            init: "(i32.store (i32.const 2056) (i32.const 510))
                   (i32.store (i32.const 2088) (i32.const 1))",
            event: "(memory.fill (i32.const 2048) (i32.const 0) (i32.const 64))
                    (i64.store (i32.const 2088) (i64.const -1))",
            extra: "",
        }
    }
}

impl Parts<'_> {
    fn build(&self) -> String {
        format!(
            r#"(module
  {memory}
  (func (export "bmz_abi_version") (result i32) i32.const {abi})
  (func (export "bmz_io_ptr") (result i32) i32.const {io_ptr})
  (func (export "bmz_io_len") (result i32) i32.const {io_len})
  (func (export "bmz_init") (result i32) {init}
  i32.const 0)
  (func (export "bmz_event") (result i32) {event}
  i32.const 0)
  {extra}
)"#,
            memory = self.memory,
            abi = self.abi,
            io_ptr = self.io_ptr,
            io_len = self.io_len,
            init = self.init,
            event = self.event,
            extra = self.extra,
        )
    }
}

fn err_of(parts: Parts) -> PluginError {
    match load(&parts.build()) {
        Ok(_) => panic!("expected the plugin to be rejected"),
        Err(e) => e,
    }
}

// ---- 正しいプラグイン ----

#[test]
fn fixed_window_profile_is_read() {
    let plugin = load(FIXED_WINDOW).unwrap();
    let p = plugin.profile();
    assert_eq!(p.rule_revision, 1);
    assert!(p.wants(EventKind::Press));
    assert!(p.wants(EventKind::Miss));
    assert!(!p.wants(EventKind::Tick));
    assert_eq!(p.windows[0].early_us, 20_000);
    assert_eq!(p.windows[3].late_us, 150_000);
    assert_eq!(p.gauge_delta[3], -200);
    assert_eq!(p.score_table[0], 1000);
    assert_eq!(p.combo_break_mask, 0b111000);
    assert!(p.early_bad_consumes);
}

#[test]
fn press_is_judged_by_fixed_widths() {
    let mut plugin = load(FIXED_WINDOW).unwrap();
    let cases = [
        (0, Judge::PGreat, None),
        (-19_999, Judge::PGreat, None),
        (-30_000, Judge::Great, Some(TimingSide::Fast)),
        (60_000, Judge::Good, Some(TimingSide::Slow)),
        (-149_999, Judge::Bad, Some(TimingSide::Fast)),
    ];
    for (delta, judge, timing) in cases {
        let r = plugin.call(&press(vec![cand(1_000_000, delta)])).unwrap();
        let v = r.verdict.expect("judged");
        assert_eq!((v.judge, v.timing), (judge, timing), "delta {delta}");
        assert_eq!(v.candidate, Some(0));
        assert_eq!(v.note_effect, NoteEffect::Consume);
        assert_eq!(r.next_deadline_us, None);
    }
}

#[test]
fn press_outside_window_is_ignored() {
    let mut plugin = load(FIXED_WINDOW).unwrap();
    let r = plugin.call(&press(vec![cand(1_000_000, 200_000)])).unwrap();
    assert_eq!(r.verdict, None);
    let r = plugin.call(&press(vec![])).unwrap();
    assert_eq!(r.verdict, None);
}

#[test]
fn press_picks_nearest_unjudged_candidate_and_older_on_tie() {
    let mut plugin = load(FIXED_WINDOW).unwrap();
    let mut judged = cand(900_000, 0);
    judged.state = NoteState::Judged;
    let r = plugin
        .call(&press(vec![judged, cand(1_050_000, -60_000), cand(1_150_000, 40_000)]))
        .unwrap();
    assert_eq!(r.verdict.unwrap().candidate, Some(2));
    // 同じ距離なら古い方（先に並んでいる方）。
    let r = plugin.call(&press(vec![cand(1, -30_000), cand(2, 30_000)])).unwrap();
    assert_eq!(r.verdict.unwrap().candidate, Some(0));
}

#[test]
fn miss_is_poor() {
    let mut plugin = load(FIXED_WINDOW).unwrap();
    let mut e = Event::new(EventKind::Miss, Lane::Key3, 2_000_000);
    e.candidates = vec![cand(1_800_000, 200_000)];
    let v = plugin.call(&e).unwrap().verdict.unwrap();
    assert_eq!(v.judge, Judge::Poor);
    assert_eq!(v.candidate, Some(0));
}

#[test]
fn same_input_gives_same_output_across_instances_and_reset() {
    let events: Vec<Event> = (0..40)
        .map(|i| {
            let d = (i * 7919) % 300_000 - 150_000;
            press(vec![cand(1_000_000 + i as i64, d), cand(1_100_000, d / 2)])
        })
        .collect();
    let run = |p: &mut Box<dyn JudgePlugin>| -> Vec<_> {
        events.iter().map(|e| (p.call(e).unwrap(), p.last_call_fuel())).collect()
    };
    let mut a = load(FIXED_WINDOW).unwrap();
    let mut b = load(FIXED_WINDOW).unwrap();
    let first = run(&mut a);
    assert_eq!(first, run(&mut b));
    a.reset().unwrap();
    assert_eq!(first, run(&mut a));
}

// ---- 上限 ----

fn looping_on_tick() -> Parts<'static> {
    Parts {
        event: "(memory.fill (i32.const 2048) (i32.const 0) (i32.const 64))
                (i64.store (i32.const 2088) (i64.const -1))
                (if (i32.eq (i32.load (i32.const 1024)) (i32.const 6)) (then
                  (loop $l (br $l))))",
        ..Parts::default()
    }
}

#[test]
fn infinite_loop_stops_and_host_survives() {
    let mut plugin = load(&looping_on_tick().build()).unwrap();
    let tick = Event::new(EventKind::Tick, Lane::Key1, 10);
    assert_eq!(plugin.call(&tick), Err(PluginError::OutOfFuel));
    assert_eq!(plugin.call(&tick), Err(PluginError::Poisoned));
    // reset すれば、ループしない出来事はまた通る。
    plugin.reset().unwrap();
    let press = Event::new(EventKind::Press, Lane::Key1, 10);
    assert!(plugin.call(&press).is_ok());
    assert_eq!(plugin.call(&tick), Err(PluginError::OutOfFuel));
}

#[test]
fn infinite_loop_in_init_is_rejected() {
    let parts = Parts { init: "(loop $l (br $l))", ..Parts::default() };
    assert_eq!(err_of(parts), PluginError::OutOfFuel);
}

#[test]
fn infinite_loop_in_start_function_is_rejected() {
    let parts = Parts { extra: "(func $s (loop $l (br $l))) (start $s)", ..Parts::default() };
    assert_eq!(err_of(parts), PluginError::OutOfFuel);
}

#[test]
fn fuel_limit_is_per_call() {
    let limits = Limits { call_fuel: 50, ..Limits::default() };
    let mut plugin = load_with(FIXED_WINDOW, limits).unwrap();
    let e = press(vec![cand(1, 0), cand(2, 0), cand(3, 0), cand(4, 0)]);
    assert_eq!(plugin.call(&e), Err(PluginError::OutOfFuel));
}

#[test]
fn initial_memory_above_limit_is_rejected() {
    // 100 ページ = 6.4MB は、既定の 4MB を超える。
    let parts = Parts { memory: "(memory (export \"memory\") 100)", ..Parts::default() };
    assert_eq!(err_of(parts), PluginError::MemoryLimit);
}

#[test]
fn memory_growth_above_limit_fails_without_crashing_host() {
    // memory.grow が -1 を返したら、状態 7 を返す。
    let parts = Parts {
        event: "(memory.fill (i32.const 2048) (i32.const 0) (i32.const 64))
                (i64.store (i32.const 2088) (i64.const -1))
                (if (i32.eq (memory.grow (i32.const 200)) (i32.const -1))
                  (then (return (i32.const 7))))",
        ..Parts::default()
    };
    let mut plugin = load(&parts.build()).unwrap();
    let e = Event::new(EventKind::Press, Lane::Key1, 0);
    assert_eq!(plugin.call(&e), Err(PluginError::PluginStatus(7)));
}

#[test]
fn trap_is_reported_and_poisons_until_reset() {
    let parts = Parts { event: "unreachable", ..Parts::default() };
    let mut plugin = load(&parts.build()).unwrap();
    let e = Event::new(EventKind::Press, Lane::Key1, 0);
    assert!(matches!(plugin.call(&e), Err(PluginError::Trap(_))));
    assert_eq!(plugin.call(&e), Err(PluginError::Poisoned));
    plugin.reset().unwrap();
    assert!(matches!(plugin.call(&e), Err(PluginError::Trap(_))));
}

// ---- 不正な module ----

#[test]
fn rejects_garbage_bytes() {
    let rt = WasmiRuntime::default();
    for bytes in [&b""[..], b"not wasm", b"\0asm\x02\0\0\0", FIXED_WINDOW.as_bytes()] {
        assert!(matches!(rt.load(bytes), Err(PluginError::InvalidModule(_))), "{bytes:?}");
    }
}

#[test]
fn rejects_truncated_module() {
    let bytes = wasm(FIXED_WINDOW);
    let rt = WasmiRuntime::default();
    assert!(matches!(rt.load(&bytes[..bytes.len() / 2]), Err(PluginError::InvalidModule(_))));
}

#[test]
fn rejects_oversized_module() {
    let limits = Limits { max_module_bytes: 100, ..Limits::default() };
    let r = WasmiRuntime::new(limits).load(&wasm(FIXED_WINDOW));
    assert!(matches!(r, Err(PluginError::ModuleTooLarge { limit: 100, .. })));
}

#[test]
fn rejects_any_import() {
    let parts = Parts {
        extra: r#"(import "wasi_snapshot_preview1" "clock_time_get"
                    (func (param i32 i64 i32) (result i32)))"#,
        ..Parts::default()
    };
    // import は export より前に置く必要があるので、組み立てを直接書く。
    let text = parts.build().replacen(
        "(module",
        "(module (import \"wasi_snapshot_preview1\" \"clock_time_get\" (func (param i32 i64 i32) (result i32)))",
        1,
    );
    let text = text.replace(parts.extra, "");
    assert_eq!(
        load(&text).err(),
        Some(PluginError::ImportNotAllowed {
            module: "wasi_snapshot_preview1".into(),
            name: "clock_time_get".into()
        })
    );
}

#[test]
fn rejects_missing_and_wrong_exports() {
    let no_event = Parts::default().build().replace("\"bmz_event\"", "\"other\"");
    assert_eq!(load(&no_event).err(), Some(PluginError::MissingExport("bmz_event")));
    let no_memory = Parts::default().build().replace("(export \"memory\")", "");
    assert_eq!(load(&no_memory).err(), Some(PluginError::MissingExport("memory")));
    let wrong = Parts::default().build().replace(
        "(func (export \"bmz_io_len\") (result i32) i32.const 2048)",
        "(global (export \"bmz_io_len\") i32 (i32.const 2048))",
    );
    assert_eq!(load(&wrong).err(), Some(PluginError::WrongExportType("bmz_io_len")));
    let wrong_sig = Parts::default().build().replace(
        "(func (export \"bmz_event\") (result i32)",
        "(func (export \"bmz_event\") (param i32) (result i32)",
    );
    assert_eq!(load(&wrong_sig).err(), Some(PluginError::WrongExportType("bmz_event")));
}

#[test]
fn rejects_abi_version_mismatch() {
    for abi in [1, -1, 2] {
        assert_eq!(
            err_of(Parts { abi, ..Parts::default() }),
            PluginError::AbiVersionMismatch { host: 0, plugin: abi }
        );
    }
}

#[test]
fn rejects_bad_io_buffer() {
    for (io_ptr, io_len) in [(1024, 100), (1024, 1 << 20), (65000, 2048), (-8, 2048), (0, -1)] {
        assert!(
            matches!(
                err_of(Parts { io_ptr, io_len, ..Parts::default() }),
                PluginError::BadIoBuffer(_)
            ),
            "{io_ptr} {io_len}"
        );
    }
}

#[test]
fn init_status_is_reported() {
    let parts = Parts { init: "(return (i32.const 3))", ..Parts::default() };
    assert_eq!(err_of(parts), PluginError::PluginStatus(3));
}

#[test]
fn rejects_invalid_profiles() {
    // (word 番号, 値) を最小のプロファイルに足して、断られることを確かめる。
    let cases: &[(usize, i32)] = &[
        (0, 1),           // abi_version
        (2, 1),           // callback_mask: 未定義のビット
        (2, 1 << 9),      // callback_mask: 未定義のビット
        (3, 2),           // time_mode
        (3, 1),           // frame なのに fps = 0
        (6, 3),           // rounding
        (10, 0),          // candidate_max
        (10, 17),         // candidate_max
        (12, 2),          // flag
        (15, 3),          // miss_time_mode
        (15, 2),          // miss_time_mode = 2 なのに miss_after_us = 0
        (47, 5),          // miss_after_us は miss_time_mode = 2 のときだけ
        (62, 2),          // candidate_order
        (16, -1),         // 負の窓
        (42, 5),          // gauge_initial > gauge_max(=0)
        (54, 64),         // combo_break_mask
        (58, 20_000_000), // tick_interval
        (63, 20_000_000), // tick_phase_us
        (59, 2),          // tick_origin = 2 は time_mode = 1 のときだけ
    ];
    for &(idx, value) in cases {
        let init = format!(
            "(i32.store (i32.const 2056) (i32.const 510))
             (i32.store (i32.const 2088) (i32.const 1))
             (i32.store (i32.const {}) (i32.const {value}))",
            2048 + idx * 4
        );
        let r = load(&Parts { init: &init, ..Parts::default() }.build());
        assert!(
            matches!(r, Err(PluginError::InvalidProfile(_))),
            "word {idx} = {value}: {:?}",
            r.err()
        );
    }
}

#[test]
fn rejects_shrinking_windows() {
    let init = "(i32.store (i32.const 2056) (i32.const 510))
                (i32.store (i32.const 2088) (i32.const 1))
                (i32.store (i32.const 2112) (i32.const 50000)) (i32.store (i32.const 2116) (i32.const 50000))
                (i32.store (i32.const 2120) (i32.const 20000)) (i32.store (i32.const 2124) (i32.const 20000))";
    let r = load(&Parts { init, ..Parts::default() }.build());
    assert!(matches!(r, Err(PluginError::InvalidProfile(_))), "{:?}", r.err());
}

// ---- 答えの検査 ----

fn replying(body: &str) -> Box<dyn JudgePlugin> {
    let event = format!(
        "(memory.fill (i32.const 2048) (i32.const 0) (i32.const 192))
         (i64.store (i32.const 2088) (i64.const -1))
         {body}"
    );
    load(&Parts { event: &event, ..Parts::default() }.build()).unwrap()
}

fn one_candidate_press() -> Event {
    press(vec![cand(1_000_000, 0)])
}

#[test]
fn rejects_invalid_responses() {
    let bad = [
        // 未定義の action
        "(i32.store (i32.const 2048) (i32.const 2))",
        // 候補の添字が範囲外
        "(i32.store (i32.const 2048) (i32.const 1)) (i32.store (i32.const 2052) (i32.const 5))",
        // 未定義の判定
        "(i32.store (i32.const 2048) (i32.const 1)) (i32.store (i32.const 2056) (i32.const 6))",
        // 候補なしでノーツを消す
        "(i32.store (i32.const 2048) (i32.const 1)) (i32.store (i32.const 2052) (i32.const -1)) (i32.store (i32.const 2064) (i32.const 1))",
        // 予約領域が 0 でない
        "(i32.store (i32.const 2100) (i32.const 1))",
        // 過去の締め切り
        "(i64.store (i32.const 2088) (i64.const 5))",
        // 辺が多すぎる
        "(i32.store (i32.const 2096) (i32.const 9))",
    ];
    for body in bad {
        let mut p = replying(body);
        let r = p.call(&one_candidate_press());
        assert!(matches!(r, Err(PluginError::InvalidResponse(_))), "{body}: {r:?}");
    }
}

#[test]
fn decodes_overrides_deadline_and_input_edges() {
    let mut p = replying(
        "(i32.store (i32.const 2048) (i32.const 1))
         (i32.store (i32.const 2056) (i32.const 5))   ;; EPR, 候補なし
         (i32.store (i32.const 2052) (i32.const -1))
         (i32.store (i32.const 2068) (i32.const 3))   ;; combo = Break
         (i32.store (i32.const 2072) (i32.const -777)) ;; gauge_delta
         (i32.store (i32.const 2076) (i32.const 3))   ;; override flags
         (i64.store (i32.const 2080) (i64.const 4242)) ;; score_delta
         (i64.store (i32.const 2088) (i64.const 2000000)) ;; next deadline
         (i32.store (i32.const 2096) (i32.const 2))   ;; 2 edges
         (i32.store (i32.const 2112) (i32.const 0))   ;; edge0: lane 0 press
         (i32.store (i32.const 2116) (i32.const 0))
         (i64.store (i32.const 2120) (i64.const 1000500))
         (i32.store (i32.const 2128) (i32.const 15))  ;; edge1: lane 15 release
         (i32.store (i32.const 2132) (i32.const 1))
         (i64.store (i32.const 2136) (i64.const 1000900))",
    );
    let r = p.call(&one_candidate_press()).unwrap();
    let v = r.verdict.unwrap();
    assert_eq!((v.judge, v.candidate), (Judge::EmptyPoor, None));
    assert_eq!(r.combo_op, bmz_judge_plugin::ComboOp::Break);
    assert_eq!(r.gauge_delta, Some(-777));
    assert_eq!(r.score_delta, Some(4242));
    assert_eq!(r.next_deadline_us, Some(2_000_000));
    assert_eq!(r.edges.len(), 2);
    assert_eq!(
        (r.edges[0].lane, r.edges[0].press, r.edges[0].time_us),
        (Lane::Scratch, true, 1_000_500)
    );
    assert_eq!(
        (r.edges[1].lane, r.edges[1].press, r.edges[1].time_us),
        (Lane::Scratch2, false, 1_000_900)
    );
}

#[test]
fn request_is_visible_to_plugin() {
    // lane・time・candidate 数・combo・gauge・score をそのまま答えに写して確かめる。
    let mut p = replying(
        "(i32.store (i32.const 2072) (i32.load (i32.const 1060)))  ;; gauge_delta = gauge
         (i32.store (i32.const 2076) (i32.const 3))
         (i64.store (i32.const 2080) (i64.load (i32.const 1064)))  ;; score_delta = score
         (i64.store (i32.const 2088) (i64.load (i32.const 1032)))  ;; next_deadline = time",
    );
    let mut e = one_candidate_press();
    e.time_us = 123_456;
    e.gauge = 4321;
    e.score = 99_000;
    let r = p.call(&e).unwrap();
    assert_eq!(r.gauge_delta, Some(4321));
    assert_eq!(r.score_delta, Some(99_000));
    assert_eq!(r.next_deadline_us, Some(123_456));
}

#[test]
fn too_many_candidates_is_refused_by_host() {
    let mut p = load(FIXED_WINDOW).unwrap();
    let e = press((0..17).map(|i| cand(i, 0)).collect());
    assert_eq!(p.call(&e), Err(PluginError::TooManyCandidates(17)));
}

// ---- Issue #120：v0 に後ろ足しした項目（0 = 今までの動き）----

fn profile_bytes(words: &[(usize, i32)]) -> Vec<u8> {
    let mut w = [0i32; 64];
    w[2] = 510; // callback_mask
    w[10] = 1; // candidate_max
    for &(i, v) in words {
        w[i] = v;
    }
    w.iter().flat_map(|v| v.to_le_bytes()).collect()
}

#[test]
fn new_profile_words_default_to_the_old_behaviour() {
    let p = RuleProfile::decode(&profile_bytes(&[])).unwrap();
    assert_eq!(p.miss_time_mode, MissTimeMode::AfterBadWindow);
    assert_eq!(p.candidate_order, CandidateOrder::Oldest);
}

#[test]
fn new_profile_words_are_read() {
    let p = RuleProfile::decode(&profile_bytes(&[(15, 1), (62, 1)])).unwrap();
    assert_eq!(p.miss_time_mode, MissTimeMode::InputClosed);
    assert_eq!(p.candidate_order, CandidateOrder::Nearest);
    let p = RuleProfile::decode(&profile_bytes(&[(15, 2), (47, 250_000)])).unwrap();
    assert_eq!(p.miss_time_mode, MissTimeMode::Fixed(250_000));
}

fn response_bytes(words: &[(usize, u32)]) -> Vec<u8> {
    let mut b = vec![0u8; 64];
    b[40..48].copy_from_slice(&(-1i64).to_le_bytes());
    for &(o, v) in words {
        b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    b
}

#[test]
fn consume_without_hold_and_skip_tail_are_read() {
    let mut event = Event::new(EventKind::Press, Lane::Key1, 1_000_000);
    event.candidates = vec![cand(0, 0)];
    // action = 判定、候補 0、BAD、作用 = 4（保持しない）。
    let r = Response::decode(&response_bytes(&[(0, 1), (8, 3), (16, 4)]), &event).unwrap();
    assert_eq!(r.verdict.unwrap().note_effect, NoteEffect::ConsumeNoHold);
    assert!(!r.skip_tail);
    // flags の bit2 = 終端の判定を出さない。
    let r = Response::decode(&response_bytes(&[(0, 1), (8, 4), (28, 4)]), &event).unwrap();
    assert!(r.skip_tail);
    // ほかの bit は今までどおり断る。
    assert!(Response::decode(&response_bytes(&[(28, 8)]), &event).is_err());
    assert!(Response::decode(&response_bytes(&[(0, 1), (8, 3), (16, 6)]), &event).is_err());
}

// ---- Issue #120（2/2）：Tick の位相・ゲージの読み方・総ノーツ数 ----

#[test]
fn tick_phase_and_frame_grid_are_read() {
    let p = RuleProfile::decode(&profile_bytes(&[(58, 100_000), (63, -25_000)])).unwrap();
    assert_eq!(p.tick_phase_us, -25_000);
    assert!(!p.tick_origin_absolute && !p.tick_frame_grid);
    let p = RuleProfile::decode(&profile_bytes(&[(59, 2), (3, 1), (4, 60), (5, 1)])).unwrap();
    assert!(p.tick_origin_absolute && p.tick_frame_grid);
}

#[test]
fn gauge_basis_is_read_from_the_flags() {
    let mut event = Event::new(EventKind::Tick, Lane::Key1, 1_000_000);
    event.candidates = vec![cand(0, 0)];
    let r = Response::decode(&response_bytes(&[(28, 1)]), &event).unwrap();
    assert_eq!(r.gauge_basis, GaugeBasis::new(GaugeScale::Absolute));
    let r = Response::decode(&response_bytes(&[(28, 1 | (1 << 3))]), &event).unwrap();
    assert_eq!(r.gauge_basis, GaugeBasis::new(GaugeScale::OfCurrent));
    let r = Response::decode(&response_bytes(&[(28, 1 | (2 << 3))]), &event).unwrap();
    assert_eq!(r.gauge_basis, GaugeBasis::new(GaugeScale::OfRemaining));
    // 3 は未定義。ゲージの bit0 が無いのに読み方だけあるのも断る。
    assert!(Response::decode(&response_bytes(&[(28, 1 | (3 << 3))]), &event).is_err());
    assert!(Response::decode(&response_bytes(&[(28, 1 << 3)]), &event).is_err());
    // bit5 = 条件つき。ゲージの bit0 が無いと断る。
    assert!(Response::decode(&response_bytes(&[(28, 1 << 5)]), &event).is_err());
}

// ---- Issue #123：条件つきのゲージ量・保持しないが Tick は続ける作用 ----

#[test]
fn a_conditional_gauge_amount_is_read_from_the_answer() {
    let mut event = Event::new(EventKind::Press, Lane::Key1, 1_000_000);
    event.candidates = vec![cand(0, 0)];
    // しきい値 3000（30%）、下のときの量 -50、上のときの量 -100（位置 24）。
    let words = [
        (0, 1),
        (8, 3),
        (24, (-100i32) as u32),
        (28, 1 | (1 << 5)),
        (52, 3_000),
        (56, (-50i32) as u32),
    ];
    let r = Response::decode(&response_bytes(&words), &event).unwrap();
    assert_eq!(r.gauge_delta, Some(-100));
    let basis = r.gauge_basis;
    assert_eq!(basis.below, Some(GaugeBelow { threshold: 3_000, delta: -50 }));
    // ホストが適用するときの値で決める。しきい値より下だけ、量が変わる（整数）。
    assert_eq!(basis.resolve(-100, 2_999, 10_000), -50);
    assert_eq!(basis.resolve(-100, 3_000, 10_000), -100);
    assert_eq!(basis.resolve(-100, 9_000, 10_000), -100);
    // 読み方（残りへの割合）も、上・下どちらの量にもかかる。
    let words = [(28, 1 | (2 << 3) | (1 << 5)), (24, 1_000), (52, 5_000), (56, 2_000)];
    let r = Response::decode(&response_bytes(&words), &event).unwrap();
    assert_eq!(r.gauge_basis.resolve(1_000, 2_000, 10_000), 1_600); // 下：残り 8000 × 0.2
    assert_eq!(r.gauge_basis.resolve(1_000, 6_000, 10_000), 400); // 上：残り 4000 × 0.1
    // 条件が無いとき（今まで）は何も変わらない。
    assert_eq!(GaugeBasis::default().resolve(-100, 0, 10_000), -100);
}

#[test]
fn a_bad_conditional_gauge_answer_is_refused() {
    let mut event = Event::new(EventKind::Press, Lane::Key1, 1_000_000);
    event.candidates = vec![cand(0, 0)];
    let flags = 1 | (1 << 5);
    // しきい値が範囲外（負・100% 超）。
    assert!(
        Response::decode(&response_bytes(&[(28, flags), (52, (-1i32) as u32)]), &event).is_err()
    );
    assert!(Response::decode(&response_bytes(&[(28, flags), (52, 10_001)]), &event).is_err());
    // 条件を立てないのに 52〜59 が 0 でない / 60〜63 が 0 でない。
    assert!(Response::decode(&response_bytes(&[(28, 1), (52, 100)]), &event).is_err());
    assert!(Response::decode(&response_bytes(&[(28, 1), (56, 100)]), &event).is_err());
    assert!(Response::decode(&response_bytes(&[(28, flags), (60, 1)]), &event).is_err());
}

#[test]
fn consume_unheld_is_read_as_action_five() {
    let mut event = Event::new(EventKind::Press, Lane::Key1, 1_000_000);
    event.candidates = vec![cand(0, 0)];
    let r = Response::decode(&response_bytes(&[(0, 1), (8, 3), (16, 5)]), &event).unwrap();
    assert_eq!(r.verdict.unwrap().note_effect, NoteEffect::ConsumeUnheld);
    assert!(Response::decode(&response_bytes(&[(0, 1), (8, 3), (16, 6)]), &event).is_err());
}

#[test]
fn total_notes_is_written_into_the_request() {
    let mut event = Event::new(EventKind::Press, Lane::Key1, 1_000_000);
    event.total_notes = 1234;
    let bytes = event.encode().unwrap();
    assert_eq!(u32::from_le_bytes(bytes[56..60].try_into().unwrap()), 1234);
    assert_eq!(&bytes[60..64], &[0, 0, 0, 0]);
    assert_eq!(&bytes[32..36], &[0, 0, 0, 0]);
}

// ---- ゲージの種類の宣言（Issue #145）----

/// 答えの先頭（`bmz_init` のプロファイル）の語 `index` を書く WAT。io_ptr = 1024 なので、答えは 2048 から。
fn put_word(index: usize, value: i32) -> String {
    format!("(i32.store (i32.const {}) (i32.const {value}))", 2048 + index * 4)
}

/// 一覧の領域（答えの先頭から 256 バイト後）の語 `index`。
fn put_kind_word(index: usize, value: i32) -> String {
    put_word(64 + index, value)
}

/// 種類 `i`（0 始まり）の語 `j`。
fn put_kind_field(i: usize, j: usize, value: i32) -> String {
    put_kind_word(8 + i * 22 + j, value)
}

/// 名前（NUL で埋める 24 バイト）を data で書く。
fn put_kind_name(i: usize, name: &str) -> String {
    let at = 2048 + 256 + (8 + i * 22) * 4;
    format!("(data (i32.const {at}) \"{name}\")")
}

/// 標準の 2 種類（回復型と生存型）。基本の語は既定（添字 0）に合わせる。
fn kinds_parts(edit: impl Fn(&mut Vec<String>)) -> (String, String) {
    let mut init = vec![
        put_word(2, 510),
        put_word(10, 1),
        // 基本のゲージ = 既定の種類（回復型）：初期 2000、下限 200、最大 10000、クリア 8000、delta は 36〜41。
        put_word(42, 2000),
        put_word(43, 200),
        put_word(44, 10000),
        put_word(45, 8000),
        put_word(36 + 3, -400),
        put_word(36 + 4, -800),
        put_word(36 + 5, -300),
        put_word(36, 100),
        put_kind_word(0, 2),
        put_kind_word(1, 0),
    ];
    // 種類 0：回復型（Normal 系）。
    for (j, v) in [
        (6, 11),
        (7, 2),
        (8, 2000),
        (9, 200),
        (10, 10000),
        (11, 8000),
        (12, 0),
        (13, 0),
        (14, 100),
        (15, 100),
        (18, -400),
        (19, -800),
        (20, -300),
    ] {
        init.push(put_kind_field(0, j, v));
    }
    // 種類 1：生存型（2% 未満で失敗）。
    for (j, v) in [
        (6, 12),
        (7, 3),
        (8, 10000),
        (9, 0),
        (10, 10000),
        (11, 0),
        (12, 2),
        (13, 200),
        (14, 0),
        (18, -500),
        (19, -1000),
        (20, -500),
    ] {
        init.push(put_kind_field(1, j, v));
    }
    edit(&mut init);
    (init.join("\n"), format!("{}\n{}", put_kind_name(0, "Recover"), put_kind_name(1, "Survive")))
}

fn kinds_plugin(edit: impl Fn(&mut Vec<String>)) -> Result<Box<dyn JudgePlugin>, PluginError> {
    let (init, data) = kinds_parts(edit);
    let parts = Parts { init: &init, extra: &data, ..Parts::default() };
    load(&parts.build())
}

#[test]
fn plugin_without_gauge_kinds_has_an_empty_list() {
    let plugin = load(FIXED_WINDOW).unwrap();
    assert!(plugin.profile().gauge_kinds.is_empty());
    assert_eq!(plugin.profile().default_gauge_kind(), None);
}

#[test]
fn gauge_kinds_are_read() {
    let plugin = kinds_plugin(|_| {}).unwrap();
    let p = plugin.profile();
    assert_eq!(p.gauge_kinds.len(), 2);
    assert_eq!(p.default_gauge_kind, 0);
    let (a, b) = (&p.gauge_kinds[0], &p.gauge_kinds[1]);
    assert_eq!((a.id, a.name.as_str(), a.display), (11, "Recover", 2));
    assert_eq!((a.initial, a.min, a.max, a.border), (2000, 200, 10000, 8000));
    assert_eq!(a.fail, GaugeFail::Never);
    assert_eq!(a.display_step, 100);
    assert_eq!(a.gauge_delta, [100, 0, 0, -400, -800, -300]);
    assert_eq!((b.id, b.name.as_str(), b.display), (12, "Survive", 3));
    assert_eq!(b.fail, GaugeFail::Below(200));
    assert_eq!(p.gauge_kind(12), Some(b));
    assert_eq!(p.gauge_kind(13), None);
}

#[test]
fn broken_gauge_kind_lists_are_load_errors() {
    type Edit = Box<dyn Fn(&mut Vec<String>)>;
    let cases: Vec<(&str, Edit)> = vec![
        ("count over the limit", Box::new(|v| v.push(put_kind_word(0, 9)))),
        ("negative count", Box::new(|v| v.push(put_kind_word(0, -1)))),
        ("default out of range", Box::new(|v| v.push(put_kind_word(1, 2)))),
        ("id 0", Box::new(|v| v.push(put_kind_field(0, 6, 0)))),
        ("id too large", Box::new(|v| v.push(put_kind_field(1, 6, 65_536)))),
        ("duplicate id", Box::new(|v| v.push(put_kind_field(1, 6, 11)))),
        ("display 5", Box::new(|v| v.push(put_kind_field(0, 7, 5)))),
        ("initial below min", Box::new(|v| v.push(put_kind_field(0, 8, 100)))),
        ("border above max", Box::new(|v| v.push(put_kind_field(0, 11, 10001)))),
        ("unknown fail mode", Box::new(|v| v.push(put_kind_field(1, 12, 3)))),
        ("fail_below without mode 2", Box::new(|v| v.push(put_kind_field(0, 13, 100)))),
        ("fail_below zero in mode 2", Box::new(|v| v.push(put_kind_field(1, 13, 0)))),
        ("fail_below above initial", Box::new(|v| v.push(put_kind_field(1, 13, 10001)))),
        ("failing kind with a floor", Box::new(|v| v.push(put_kind_field(1, 9, 100)))),
        ("display_step over 100%", Box::new(|v| v.push(put_kind_field(0, 14, 10001)))),
        ("reserved word in a kind", Box::new(|v| v.push(put_kind_field(0, 21, 1)))),
        ("junk after the used area", Box::new(|v| v.push(put_kind_word(8 + 2 * 22, 1)))),
        ("header reserved word", Box::new(|v| v.push(put_kind_word(2, 1)))),
        ("base gauge differs from the default kind", Box::new(|v| v.push(put_word(42, 2100)))),
        ("base gauge_death differs", Box::new(|v| v.push(put_word(46, 1)))),
        ("base delta differs", Box::new(|v| v.push(put_word(36 + 3, -401)))),
    ];
    for (what, edit) in cases {
        match kinds_plugin(|v| edit(v)) {
            Err(PluginError::InvalidProfile(_)) => {}
            Err(e) => panic!("{what}: wrong error {e:?}"),
            Ok(_) => panic!("{what}: was accepted"),
        }
    }
}

#[test]
fn gauge_kind_names_are_checked() {
    let with_name = |name: &str| {
        let (init, _) = kinds_parts(|_| {});
        let data = format!("{}\n{}", put_kind_name(0, name), put_kind_name(1, "Survive"));
        load(&Parts { init: &init, extra: &data, ..Parts::default() }.build())
    };
    assert!(with_name("Recover").is_ok());
    assert!(with_name("").is_err(), "empty name");
    assert!(with_name("Survive").is_err(), "duplicate name");
    assert!(with_name("a\\01b").is_err(), "control character");
    assert!(with_name("\\ff\\fe").is_err(), "not UTF-8");
    // 24 バイトちょうどは通り、NUL のあとに文字が残るものは断る。
    assert!(with_name("abcdefghijklmnopqrstuvwx").is_ok());
    assert!(with_name("ab\\00cd").is_err(), "bytes after the end");
}

#[test]
fn kinds_default_can_be_the_second_entry() {
    // 既定を 1 にすると、基本の語は 2 つ目の種類に合わせる必要がある。
    let plugin = kinds_plugin(|v| {
        v.push(put_kind_word(1, 1));
        for (i, x) in [(42, 10000), (43, 0), (44, 10000), (45, 0), (46, 1)] {
            v.push(put_word(i, x));
        }
        v.push(put_word(36 + 3, -500));
        v.push(put_word(36 + 4, -1000));
        v.push(put_word(36 + 5, -500));
        v.push(put_word(36, 0));
    })
    .unwrap();
    assert_eq!(plugin.profile().default_gauge_kind().map(|k| k.id), Some(12));
}

#[test]
fn gauge_kind_and_total_judgments_are_written_into_the_request() {
    let mut event = Event::new(EventKind::Press, Lane::Key1, 1_000_000);
    event.total_notes = 10;
    event.total_judgments = 14;
    event.gauge_kind = 12;
    let bytes = event.encode().unwrap();
    assert_eq!(u32::from_le_bytes(bytes[32..36].try_into().unwrap()), 14);
    assert_eq!(u32::from_le_bytes(bytes[56..60].try_into().unwrap()), 10);
    assert_eq!(u32::from_le_bytes(bytes[60..64].try_into().unwrap()), 12);
    // 付けないときは今までどおり 0。
    let bytes = Event::new(EventKind::Press, Lane::Key1, 0).encode().unwrap();
    assert_eq!(&bytes[32..36], &[0; 4]);
    assert_eq!(&bytes[60..64], &[0; 4]);
}
