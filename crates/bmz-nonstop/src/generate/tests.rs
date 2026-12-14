use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use bmz_chart::model::PlayableChart;
use bmz_core::lane::{KeyMode, Lane};

use super::*;
use crate::difficulty::{LevelBound, LevelRange, Scale};
use crate::genre::{GenreFamily, Match as GenreMatch};
use crate::plan::TransitionType;
use crate::song::SongSet;
use crate::testutil::{Chart, sha};

const LANES: [Lane; 7] =
    [Lane::Key1, Lane::Key2, Lane::Key3, Lane::Key4, Lane::Key5, Lane::Key6, Lane::Key7];

/// 4 分音符でノーツが並ぶ譜面。最初のノーツは小節の頭の 100ms 後、最後のノーツの後ろにも小節がある。
fn chart(n: u8, bpm: f64, bars: i64) -> Chart {
    let bar_ms = (240_000.0 / bpm).round() as i64;
    let mut c = Chart::new(n, bpm);
    for i in 0..=bars {
        c.bars.push(i * bar_ms);
    }
    c.bgms.push(0);
    for bar in 2..bars - 2 {
        for beat in 0..4 {
            let ms = bar * bar_ms + beat * bar_ms / 4 + 100;
            c = c.tap(LANES[((bar * 4 + beat) % 7) as usize], ms);
        }
    }
    c
}

#[derive(Default)]
struct Library {
    songs: Vec<PoolSong>,
    charts: HashMap<String, Arc<PlayableChart>>,
}

impl Library {
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        n: u8,
        title: &str,
        artist: &str,
        genre: &str,
        bpm: f64,
        difficulty: f64,
        bars: i64,
        folder: &str,
    ) {
        let built = chart(n, bpm, bars).build();
        let analysis = TrackAnalysis::of(&built);
        self.songs.push(PoolSong {
            sha256: sha(n),
            md5: String::new(),
            title: title.to_string(),
            subtitle: String::new(),
            artist: artist.to_string(),
            genre: genre.to_string(),
            path: Some(format!("{folder}/{n}.bms")),
            folder: String::new(),
            key_mode: KeyMode::K7,
            bpm,
            length_ms: analysis.last_note_ms - analysis.first_note_ms,
            play_level: difficulty as i32,
            difficulty,
        });
        self.charts.insert(sha(n), Arc::new(built));
    }

    fn song(&self, n: u8) -> &PoolSong {
        self.songs.iter().find(|s| s.sha256 == sha(n)).unwrap()
    }
}

impl ChartProvider for Library {
    fn chart(&self, sha256: &str) -> Option<Arc<PlayableChart>> {
        self.charts.get(sha256).cloned()
    }
}

/// 40 曲: ジャンルは 3 つ、難しさは ☆3〜☆20 あたり、8 組は同じ曲の別の譜面。
fn library() -> Library {
    let mut lib = Library::default();
    let genres = ["Trance", "Hardcore", "Classical Piano"];
    for n in 1..=40_u8 {
        // 5 の倍数の次の曲は、1 つ前と同じ曲（別の差分）
        let twin = n % 5 == 0;
        let base = if twin { n - 1 } else { n };
        lib.add(
            n,
            &format!("Song {base}{}", if twin { " [ANOTHER]" } else { "" }),
            &format!("Artist {base}"),
            genres[(base % 3) as usize],
            120.0 + f64::from(base % 4) * 10.0,
            3.0 + f64::from(n % 18),
            48,
            &format!("/lib/{base}"),
        );
    }
    lib
}

fn run(lib: &Library, base: &MixPlan, request: &Request) -> Result<Generated, GenerateError> {
    generate(base, request, &lib.songs, lib, &AtomicBool::new(false))
}

fn empty_plan() -> MixPlan {
    MixPlan::new("auto", KeyMode::K7)
}

fn shas(plan: &MixPlan) -> Vec<String> {
    plan.tracks.iter().map(|t| t.sha256.clone()).collect()
}

fn star_range(a: i32, b: i32) -> LevelRange {
    LevelRange::new(LevelBound::new(Scale::Normal, a), LevelBound::new(Scale::Normal, b))
}

#[test]
fn every_seed_keeps_the_conditions() {
    let lib = library();
    for seed in 0..40 {
        let mut request = Request::new(Scope::Everything, KeyMode::K7, 300_000, seed);
        request.genre =
            GenreCondition { families: vec![GenreFamily::Trance], free_text: String::new() };
        request.level = Some(star_range(5, 12));
        let out = run(&lib, &empty_plan(), &request).unwrap();
        let mut seen = SongSet::new();
        for track in &out.plan.tracks {
            let song = lib.song(shas_to_n(&track.sha256));
            assert_eq!(request.genre.classify(&song.genre), GenreMatch::Same, "seed {seed}");
            assert!((5.0..=12.5).contains(&song.difficulty), "seed {seed}: {}", song.difficulty);
            assert!(seen.try_insert(&song.identity()), "seed {seed}: 同じ曲が 2 つ");
        }
        assert!(out.notices.is_empty(), "seed {seed}: {:?}", out.notices);
        assert!(out.issues.is_empty(), "seed {seed}: {:?}", out.issues);
        assert!(out.plan.tracks.len() >= 2);
        assert!(!out.makes_new_set);
        assert_eq!(out.plan.origin, "auto");
        assert_eq!(out.plan.transitions.len(), out.plan.tracks.len() - 1);
    }
}

fn shas_to_n(sha: &str) -> u8 {
    u8::from_str_radix(&sha[..2], 16).unwrap()
}

#[test]
fn the_length_reaches_the_target() {
    let lib = library();
    let request = Request::new(Scope::Everything, KeyMode::K7, 600_000, 3);
    let out = run(&lib, &empty_plan(), &request).unwrap();
    let total: i64 = out.plan.tracks.iter().map(|t| lib.song(shas_to_n(&t.sha256)).length_ms).sum();
    assert!(total >= 600_000, "{total}");
    // 目標を大きく超えない（最後の 1 曲ぶんまで）
    assert!(total < 600_000 + 100_000, "{total}");
}

#[test]
fn the_same_seed_gives_the_same_set_and_other_seeds_vary() {
    let lib = library();
    let make = |seed| {
        let request = Request::new(Scope::Everything, KeyMode::K7, 300_000, seed);
        shas(&run(&lib, &empty_plan(), &request).unwrap().plan)
    };
    assert_eq!(make(7), make(7));
    let distinct: std::collections::HashSet<Vec<String>> = (0..20).map(make).collect();
    assert!(distinct.len() >= 5, "ゆらぎが足りない: {}", distinct.len());
}

#[test]
fn a_rising_flow_makes_later_songs_harder() {
    let lib = library();
    let (mut early, mut late, mut count) = (0.0, 0.0, 0.0);
    for seed in 0..12 {
        let mut request = Request::new(Scope::Everything, KeyMode::K7, 420_000, seed);
        request.level = Some(star_range(3, 12));
        request.flow = Flow::Rising;
        request.variety = 0.2;
        let out = run(&lib, &empty_plan(), &request).unwrap();
        let n = out.difficulties.len();
        assert!(n >= 4);
        early += out.difficulties[..n / 3].iter().sum::<f64>() / (n / 3) as f64;
        late += out.difficulties[n - n / 3..].iter().sum::<f64>() / (n / 3) as f64;
        count += 1.0;
    }
    assert!(late / count > early / count + 2.0, "early {early} late {late}");
}

#[test]
fn locked_songs_ranges_and_joins_stay() {
    let lib = library();
    let mut base = empty_plan();
    for n in [1_u8, 2, 3] {
        base.tracks.push(lib.song(n).to_track());
    }
    base.normalize_transitions();
    base.tracks[0].lock_song = true;
    base.tracks[1].lock_song = true;
    base.tracks[1].lock_range = true;
    base.tracks[1].in_ms = 5_000;
    base.tracks[1].out_ms = Some(40_000);
    base.tracks[1].gain_db = -3.0;
    base.transitions[0] = MixTransition {
        kind: TransitionType::Cut,
        gap_ms: 700,
        locked: true,
        ..MixTransition::default()
    };
    for seed in 0..10 {
        let request = Request::new(Scope::Everything, KeyMode::K7, 400_000, seed);
        let out = run(&lib, &base, &request).unwrap();
        assert_eq!(out.plan.tracks[0], base.tracks[0], "seed {seed}");
        assert_eq!(out.plan.tracks[1], base.tracks[1], "seed {seed}");
        assert_eq!(out.plan.transitions[0], base.transitions[0], "seed {seed}");
        assert!(out.plan.tracks.len() > 3);
        assert!(out.makes_new_set);
    }
}

#[test]
fn a_locked_song_in_the_middle_keeps_its_position() {
    let lib = library();
    let mut base = empty_plan();
    for n in [1_u8, 2, 3, 4] {
        base.tracks.push(lib.song(n).to_track());
    }
    base.normalize_transitions();
    base.tracks[2].lock_song = true;
    let request = Request::new(Scope::Everything, KeyMode::K7, 400_000, 1);
    let out = run(&lib, &base, &request).unwrap();
    assert_eq!(out.plan.tracks[2].sha256, base.tracks[2].sha256);
    // 固定した曲と同じ曲は他に入らない
    let locked = lib.song(3).identity();
    for (i, t) in out.plan.tracks.iter().enumerate() {
        if i != 2 {
            assert!(!lib.song(shas_to_n(&t.sha256)).identity().is_same_song(&locked));
        }
    }
}

#[test]
fn close_tempos_blend_and_far_tempos_cut_at_the_bars_around_the_notes() {
    let mut lib = Library::default();
    lib.add(1, "A", "x", "Trance", 150.0, 8.0, 48, "/l/a");
    lib.add(2, "B", "y", "Trance", 152.0, 8.0, 48, "/l/b");
    lib.add(3, "C", "z", "Trance", 90.0, 8.0, 48, "/l/c");
    let mut base = empty_plan();
    for n in [1_u8, 2, 3] {
        base.tracks.push(lib.song(n).to_track());
    }
    base.normalize_transitions();
    let request = Request::new(Scope::JoinsOnly, KeyMode::K7, 0, 1);
    let out = run(&lib, &base, &request).unwrap();
    assert!(out.issues.is_empty(), "{:?}", out.issues);
    assert!(out.notices.is_empty(), "{:?}", out.notices);
    let t = &out.plan.transitions;
    assert_eq!(t[0].kind, TransitionType::Blend, "150 と 152 は混ぜる");
    assert_eq!(t[1].kind, TransitionType::Cut, "152 と 90 はカット");
    // カット: 前の曲は最後のノーツの次の小節線で止め、次の曲は最初のノーツの小節頭から
    let b = TrackAnalysis::of(&lib.charts[&sha(2)]);
    let c = TrackAnalysis::of(&lib.charts[&sha(3)]);
    let stop = out.plan.tracks[1].resolved_out_ms(b.length_ms);
    assert!(stop >= b.last_note_ms);
    if let Some(bar) = b.bar_after(b.last_note_ms) {
        assert!(stop <= bar, "{stop} > {bar}");
        assert!(out.plan.tracks[1].out_ms.is_none_or(|o| o == bar));
    }
    assert_eq!(out.plan.tracks[2].in_ms, b_bar_before(&c));
}

fn b_bar_before(a: &TrackAnalysis) -> i64 {
    a.bar_at_or_before(a.first_note_ms).unwrap()
}

#[test]
fn a_blend_puts_the_last_and_first_notes_next_to_the_hand_off() {
    let mut lib = Library::default();
    lib.add(1, "A", "x", "Trance", 150.0, 8.0, 48, "/l/a");
    lib.add(2, "B", "y", "Trance", 150.0, 8.0, 48, "/l/b");
    let mut base = empty_plan();
    for n in [1_u8, 2] {
        base.tracks.push(lib.song(n).to_track());
    }
    base.normalize_transitions();
    let out = run(&lib, &base, &Request::new(Scope::JoinsOnly, KeyMode::K7, 0, 1)).unwrap();
    assert!(out.issues.is_empty(), "{:?}", out.issues);
    let tr = &out.plan.transitions[0];
    assert_eq!(tr.kind, TransitionType::Blend);
    let (a, b) = (TrackAnalysis::of(&lib.charts[&sha(1)]), TrackAnalysis::of(&lib.charts[&sha(2)]));
    let t0 = &out.plan.tracks[0];
    let t1 = &out.plan.tracks[1];
    // 前の曲の譜面交代位置（前の曲の時刻）は最後のノーツの後
    let handoff_in_prev =
        t0.resolved_out_ms(a.length_ms) - tr.overlap_ms + tr.effective_handoff_ms();
    assert!(handoff_in_prev > a.last_note_ms);
    // 次の曲の譜面交代位置は最初のノーツの前
    assert!(t1.in_ms + tr.effective_handoff_ms() <= b.first_note_ms);
}

#[test]
fn cut_and_fade_do_not_leave_long_silences() {
    let mut lib = Library::default();
    lib.add(1, "A", "x", "Trance", 150.0, 8.0, 48, "/l/a");
    lib.add(2, "B", "y", "Trance", 120.0, 8.0, 48, "/l/b");
    let mut base = empty_plan();
    for n in [1_u8, 2] {
        base.tracks.push(lib.song(n).to_track());
    }
    base.normalize_transitions();
    let out = run(&lib, &base, &Request::new(Scope::JoinsOnly, KeyMode::K7, 0, 1)).unwrap();
    assert_eq!(out.plan.transitions[0].kind, TransitionType::Cut);
    let (a, b) = (TrackAnalysis::of(&lib.charts[&sha(1)]), TrackAnalysis::of(&lib.charts[&sha(2)]));
    let prev_out = out.plan.tracks[0].resolved_out_ms(a.length_ms);
    let silent_tail = prev_out - a.last_note_ms;
    let silent_head = b.first_note_ms - out.plan.tracks[1].in_ms;
    // 150BPM の 1 小節 1600ms + 120BPM の 1 小節 2000ms ぶんまで（おおむね 2 小節以内）
    assert!(silent_tail <= 1600 + 100, "{silent_tail}");
    assert!(silent_head <= 2000 + 100, "{silent_head}");
}

#[test]
fn a_range_replaces_only_the_chosen_songs() {
    let lib = library();
    let mut base = empty_plan();
    for n in [1_u8, 2, 3, 4, 6] {
        base.tracks.push(lib.song(n).to_track());
    }
    base.normalize_transitions();
    for seed in 0..10 {
        let request = Request::new(Scope::Everything, KeyMode::K7, 0, seed);
        let mut request = request;
        request.scope = Scope::Range { from: 1, to: 2 };
        let out = run(&lib, &base, &request).unwrap();
        let after = shas(&out.plan);
        assert_eq!(after.len(), 5);
        assert_eq!([&after[0], &after[3], &after[4]], [&sha(1), &sha(4), &sha(6)], "seed {seed}");
        assert!(!after[1..=2].contains(&sha(2)) && !after[1..=2].contains(&sha(3)), "seed {seed}");
        let mut seen = SongSet::new();
        for t in &out.plan.tracks {
            assert!(seen.try_insert(&lib.song(shas_to_n(&t.sha256)).identity()), "seed {seed}");
        }
        assert!(!out.makes_new_set);
        assert!(out.issues.is_empty(), "{:?}", out.issues);
    }
}

#[test]
fn a_range_keeps_locked_songs_and_untouched_joins() {
    let lib = library();
    let mut base = empty_plan();
    for n in [1_u8, 2, 3, 4] {
        base.tracks.push(lib.song(n).to_track());
    }
    base.normalize_transitions();
    base.tracks[1].lock_song = true;
    base.transitions[2] = MixTransition {
        kind: TransitionType::FadeOut,
        overlap_ms: 2500,
        ..MixTransition::default()
    };
    let mut request = Request::new(Scope::Range { from: 0, to: 1 }, KeyMode::K7, 0, 5);
    request.variety = 0.3;
    let out = run(&lib, &base, &request).unwrap();
    // 固定した曲は同じ（区間はつなぎに合わせて整えることがある）
    assert_eq!(out.plan.tracks[1].sha256, base.tracks[1].sha256);
    assert!(out.plan.tracks[1].lock_song);
    assert_eq!(out.plan.tracks[3].sha256, base.tracks[3].sha256);
    // 入れ替えた曲に触れないつなぎ（曲 2 と 3 の間）はそのまま
    assert_eq!(out.plan.transitions[2], base.transitions[2]);
}

#[test]
fn order_and_joins_keeps_the_songs_and_the_locked_position() {
    let lib = library();
    let mut base = empty_plan();
    for n in [1_u8, 2, 3, 4, 6, 7] {
        base.tracks.push(lib.song(n).to_track());
    }
    base.normalize_transitions();
    base.tracks[3].lock_song = true;
    for seed in 0..10 {
        let mut request = Request::new(Scope::OrderAndJoins, KeyMode::K7, 0, seed);
        request.flow = Flow::Rising;
        let out = run(&lib, &base, &request).unwrap();
        let mut before = shas(&base);
        let mut after = shas(&out.plan);
        assert_eq!(out.plan.tracks[3].sha256, base.tracks[3].sha256, "seed {seed}");
        before.sort();
        after.sort();
        assert_eq!(before, after, "seed {seed}");
        assert!(out.issues.is_empty(), "{:?}", out.issues);
    }
}

#[test]
fn joins_only_keeps_songs_order_and_locked_joins() {
    let lib = library();
    let mut base = empty_plan();
    for n in [1_u8, 2, 3] {
        base.tracks.push(lib.song(n).to_track());
    }
    base.normalize_transitions();
    base.transitions[1] = MixTransition {
        kind: TransitionType::FadeIn,
        overlap_ms: 1800,
        locked: true,
        ..MixTransition::default()
    };
    let out = run(&lib, &base, &Request::new(Scope::JoinsOnly, KeyMode::K7, 0, 1)).unwrap();
    assert_eq!(shas(&out.plan), shas(&base));
    assert_eq!(out.plan.transitions[1], base.transitions[1]);
}

#[test]
fn locked_ranges_are_never_touched_by_the_join_planner() {
    let lib = library();
    let mut base = empty_plan();
    for n in [1_u8, 2, 3] {
        base.tracks.push(lib.song(n).to_track());
    }
    base.normalize_transitions();
    base.tracks[1].lock_range = true;
    base.tracks[1].in_ms = 3_200;
    base.tracks[1].out_ms = Some(51_200);
    let out = run(&lib, &base, &Request::new(Scope::JoinsOnly, KeyMode::K7, 0, 2)).unwrap();
    assert_eq!((out.plan.tracks[1].in_ms, out.plan.tracks[1].out_ms), (3_200, Some(51_200)));
}

#[test]
fn too_few_songs_widen_the_genre_in_steps_and_say_so() {
    let mut lib = Library::default();
    // Trance は 2 曲だけ。ほかに近い（Hardcore）曲と、無関係な曲
    lib.add(1, "T1", "a", "Trance", 150.0, 8.0, 48, "/l/1");
    lib.add(2, "T2", "b", "Trance", 150.0, 8.0, 48, "/l/2");
    lib.add(3, "H1", "c", "Hardcore", 150.0, 8.0, 48, "/l/3");
    lib.add(4, "H2", "d", "Hardstyle", 150.0, 8.0, 48, "/l/4");
    lib.add(5, "P1", "e", "Classical Piano", 150.0, 8.0, 48, "/l/5");
    let mut request = Request::new(Scope::Everything, KeyMode::K7, 280_000, 1);
    request.genre =
        GenreCondition { families: vec![GenreFamily::Trance], free_text: String::new() };
    let out = run(&lib, &empty_plan(), &request).unwrap();
    assert!(out.notices.contains(&Notice::GenreWidenedToNear), "{:?}", out.notices);
    assert!(out.plan.tracks.len() >= 4);
    // 近いジャンルまでで足りるので、無関係な曲は入らない
    assert!(!shas(&out.plan).contains(&sha(5)));
    // 同じジャンルの曲は先に使われる
    assert!(shas(&out.plan)[..2].contains(&sha(1)) || shas(&out.plan)[..2].contains(&sha(2)));
}

#[test]
fn an_impossible_level_range_widens_and_a_hopeless_one_fails() {
    let lib = library();
    let mut request = Request::new(Scope::Everything, KeyMode::K7, 200_000, 1);
    request.level =
        Some(LevelRange::new(LevelBound::new(Scale::Insane, 9), LevelBound::new(Scale::Insane, 9)));
    let out = run(&lib, &empty_plan(), &request).unwrap();
    assert!(
        out.notices.iter().any(|n| matches!(n, Notice::LevelWidened { .. })),
        "{:?}",
        out.notices
    );

    let empty = Library::default();
    assert_eq!(
        generate(&empty_plan(), &request, &empty.songs, &empty, &AtomicBool::new(false))
            .unwrap_err(),
        GenerateError::NoSongs
    );
}

#[test]
fn songs_from_recent_and_saved_sets_are_chosen_less_often() {
    let mut lib = Library::default();
    for n in 1..=10_u8 {
        lib.add(
            n,
            &format!("S{n}"),
            &format!("a{n}"),
            "Trance",
            150.0,
            8.0,
            48,
            &format!("/l/{n}"),
        );
    }
    let (mut recent_hits, mut saved_hits, mut other_hits) = (0, 0, 0);
    for seed in 0..200 {
        let mut request = Request::new(Scope::Everything, KeyMode::K7, 60_000, seed);
        request.recent = (1..=3).map(sha).collect();
        request.saved = (4..=6).map(sha).collect();
        let out = run(&lib, &empty_plan(), &request).unwrap();
        for t in &out.plan.tracks {
            match shas_to_n(&t.sha256) {
                1..=3 => recent_hits += 1,
                4..=6 => saved_hits += 1,
                _ => other_hits += 1,
            }
        }
    }
    // 3 曲ずつの比べ（他は 4 曲）
    assert!(recent_hits * 4 < other_hits * 3, "recent {recent_hits} other {other_hits}");
    assert!(recent_hits < saved_hits, "recent {recent_hits} saved {saved_hits}");
    assert!(saved_hits * 4 < other_hits * 3 * 2, "saved {saved_hits} other {other_hits}");
}

#[test]
fn the_reference_song_comes_first_and_is_not_repeated() {
    let lib = library();
    for seed in 0..10 {
        let mut request = Request::new(Scope::Everything, KeyMode::K7, 300_000, seed);
        request.reference = Some(lib.song(7).clone());
        let out = run(&lib, &empty_plan(), &request).unwrap();
        assert_eq!(out.plan.tracks[0].sha256, sha(7));
        let count = shas(&out.plan).iter().filter(|s| **s == sha(7)).count();
        assert_eq!(count, 1);
    }
}

#[test]
fn a_reference_of_another_key_mode_is_ignored_with_a_notice() {
    let lib = library();
    let mut reference = lib.song(7).clone();
    reference.key_mode = KeyMode::K14;
    let mut request = Request::new(Scope::Everything, KeyMode::K7, 100_000, 1);
    request.reference = Some(reference);
    let out = run(&lib, &empty_plan(), &request).unwrap();
    assert!(out.notices.contains(&Notice::ReferenceUnusable));
    assert!(out.plan.tracks.iter().all(|t| lib.song(shas_to_n(&t.sha256)).key_mode == KeyMode::K7));
}

#[test]
fn songs_of_another_key_mode_are_never_chosen() {
    let mut lib = library();
    for song in &mut lib.songs {
        if song.sha256 < sha(20) {
            song.key_mode = KeyMode::K14;
        }
    }
    for seed in 0..10 {
        let request = Request::new(Scope::Everything, KeyMode::K7, 300_000, seed);
        let out = run(&lib, &empty_plan(), &request).unwrap();
        for t in &out.plan.tracks {
            assert!(t.sha256 >= sha(20));
        }
    }
}

#[test]
fn a_cancelled_generation_stops() {
    let lib = library();
    let cancel = AtomicBool::new(true);
    let request = Request::new(Scope::Everything, KeyMode::K7, 100_000, 1);
    assert_eq!(
        generate(&empty_plan(), &request, &lib.songs, &lib, &cancel).unwrap_err(),
        GenerateError::Cancelled
    );
}

#[test]
fn unreadable_songs_are_dropped_unless_they_are_fixed() {
    let mut lib = library();
    lib.charts.remove(&sha(2));
    let mut base = empty_plan();
    for n in [1_u8, 2, 3] {
        base.tracks.push(lib.song(n).to_track());
    }
    base.normalize_transitions();
    // つなぎだけのおまかせは、読めない曲を黙って外さない
    let err = run(&lib, &base, &Request::new(Scope::JoinsOnly, KeyMode::K7, 0, 1)).unwrap_err();
    assert!(matches!(err, GenerateError::FixedSongUnavailable(_)));
    // 曲順のおまかせは、固定していない読めない曲を外して知らせる
    let out = run(&lib, &base, &Request::new(Scope::OrderAndJoins, KeyMode::K7, 0, 1)).unwrap();
    assert_eq!(out.plan.tracks.len(), 2);
    assert!(out.notices.iter().any(|n| matches!(n, Notice::SongDropped { .. })));
    assert_eq!(out.plan.transitions.len(), 1);
    // 固定した曲が読めないときは断る
    base.tracks[1].lock_song = true;
    let err = run(&lib, &base, &Request::new(Scope::OrderAndJoins, KeyMode::K7, 0, 1)).unwrap_err();
    assert!(matches!(err, GenerateError::FixedSongUnavailable(_)));
}

#[test]
fn a_short_usage_cuts_each_song_to_a_window_between_bars() {
    let mut lib = Library::default();
    for n in 1..=4_u8 {
        lib.add(
            n,
            &format!("L{n}"),
            &format!("a{n}"),
            "Trance",
            150.0,
            8.0,
            160,
            &format!("/l/{n}"),
        );
    }
    let mut request = Request::new(Scope::Everything, KeyMode::K7, 240_000, 2);
    request.join.usage = Usage::Short;
    let out = run(&lib, &empty_plan(), &request).unwrap();
    assert!(out.issues.is_empty(), "{:?}", out.issues);
    assert!(out.plan.tracks.len() >= 3);
    for t in &out.plan.tracks {
        let a = TrackAnalysis::of(&lib.charts[&t.sha256]);
        if let Some(out_ms) = t.out_ms {
            let len = out_ms - t.in_ms;
            assert!((75_000..=75_000 + 1600).contains(&len), "{len}");
            assert!(a.bars.contains(&t.in_ms) && a.bars.contains(&out_ms));
        }
    }
}

#[test]
fn generated_sets_compile_for_every_usage_and_join_policy() {
    let mut lib = library();
    // 長めの曲を足して、使い方ごとの区間も確かめる
    for n in 41..=46_u8 {
        lib.add(
            n,
            &format!("Long {n}"),
            &format!("L{n}"),
            "Trance",
            140.0 + f64::from(n % 3) * 20.0,
            9.0,
            140,
            &format!("/long/{n}"),
        );
    }
    for usage in [Usage::Full, Usage::Long, Usage::Short] {
        for (blend, fade, cut) in
            [(true, true, true), (false, true, true), (false, false, true), (true, false, false)]
        {
            let mut request = Request::new(Scope::Everything, KeyMode::K7, 300_000, 9);
            request.join.usage = usage;
            request.join.allow_blend = blend;
            request.join.allow_fade = fade;
            request.join.allow_cut = cut;
            let out = run(&lib, &empty_plan(), &request).unwrap();
            assert!(out.issues.is_empty(), "{usage:?} {blend}{fade}{cut}: {:?}", out.issues);
            for t in out.plan.effective_transitions() {
                if !blend {
                    assert_ne!(t.kind, TransitionType::Blend);
                }
                if !fade && !blend {
                    assert_eq!(t.kind, TransitionType::Cut);
                }
            }
        }
    }
}
