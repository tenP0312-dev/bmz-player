//! Select / Decide / Result の snapshot 作成と描画計画の CPU 時間を、GPU と音声を使わずに測る。
//! 実行には X11（Xvfb）が要る。
//! `xvfb-run -a cargo test --release -p bmz-player --lib scene_cpu_probe -- --ignored --nocapture`
//! 描画に使う時刻はフレーム番号から決める（実時間の演出の進み方に結果が左右されない）。
//! BMZ_SCENE_PROBE_SONGS（既定 100000）、BMZ_SCENE_PROBE_FRAMES（既定 3000）。
//! BMZ_SCENE_PROBE_ONLY=default|Tsubaki、BMZ_SCENE_PROBE_CASE="Tsubaki result" で絞る。
//! BMZ_SCENE_PROBE_HASH=1 は全フレームの描画計画のハッシュを出す（時間は比較に使わない）。

use std::hint::black_box;
use std::path::{Path, PathBuf};

use winit::platform::x11::EventLoopBuilderExtX11;

use super::*;
use crate::skin_loader::{
    BeatorajaSkinDecodeRequest, SkinKind, decode_beatoraja_skin_request, set_decoded_skin_context,
};
use bmz_core::judge::Judge;

fn load_skin(app: &mut WinitApp, kind: SkinKind, path: &Path) {
    let skins = path.parent().and_then(Path::parent).expect("skins root").to_path_buf();
    let decoded = decode_beatoraja_skin_request(BeatorajaSkinDecodeRequest {
        pinned_sources: None,
        skin_path: path,
        kind,
        options: &Default::default(),
        files: &Default::default(),
        runtime_state: &Default::default(),
        document_cache: None,
        source_cache: None,
        texture_cache: None,
        font_cache: None,
        installed_fonts: None,
        library_roots: &[skins],
    })
    .unwrap();
    // texture ID の割り当て順は実行ごとに変わるので、source ID の順で付け直す。
    let mut sources: Vec<_> = decoded.sources.iter().collect();
    sources.sort_by(|a, b| a.source_id.cmp(&b.source_id));
    let textures = sources
        .iter()
        .enumerate()
        .map(|(index, source)| bmz_render::skin::SkinDocumentTexture {
            source_id: source.source_id.clone(),
            texture: bmz_render::skin::SkinTextureId(1000 + index as u32),
            source_size: source.size,
        })
        .collect();
    set_decoded_skin_context(
        &mut app.renderer,
        kind,
        bmz_render::skin::default_skin_manifest(),
        decoded.document,
        decoded.lua_runtime,
        textures,
        false,
    );
}

fn song(index: usize) -> SelectItem {
    let mut row = super::tests::select_chart_row(index);
    let chart = row.chart.as_mut().unwrap();
    chart.sha256 = [0; 32];
    chart.sha256[..8].copy_from_slice(&(index as u64 + 1).to_le_bytes());
    chart.title = format!("Synthetic 合成曲 {index:06}");
    chart.subtitle = "[ANOTHER]".into();
    chart.artist = format!("Artist アーティスト {}", index % 977);
    chart.genre = "HARDCORE TECHNO".into();
    chart.folder_path = format!("/bmz-probe/songs/{:05}", index / 4);
    SelectItem::Chart(row)
}

fn measure(
    app: &mut WinitApp,
    label: &str,
    frames: usize,
    mut before: impl FnMut(&mut WinitApp, usize),
) {
    if std::env::var("BMZ_SCENE_PROBE_CASE").is_ok_and(|only| only != label) {
        return;
    }
    let mut snapshot = Vec::with_capacity(frames);
    let mut plan = Vec::with_capacity(frames);
    let mut commands = 0;
    let mut hash = std::env::var_os("BMZ_SCENE_PROBE_HASH")
        .map(|_| std::collections::hash_map::DefaultHasher::new());
    for frame in 0..frames + 300 {
        before(app, frame);
        let begin = Instant::now();
        let mut scene = app.scene_snapshot();
        let overlay = app.build_overlay_snapshot(None);
        app.apply_overlay_to_scene(&mut scene, overlay);
        let built = begin.elapsed().as_nanos() as u64;
        fix_scene_clock(&mut scene, frame);
        let begin = Instant::now();
        app.renderer.prepare_scene(black_box(scene));
        let planned = begin.elapsed().as_nanos() as u64;
        if frame >= 300 {
            snapshot.push(built);
            plan.push(planned);
            commands += app.renderer.last_plan().unwrap().commands.len();
        }
        if let Some(hash) = &mut hash {
            hash_plan(app.renderer.last_plan().unwrap(), hash);
        }
    }
    let at = |samples: &mut Vec<u64>, percent: usize| {
        samples.sort_unstable();
        samples[(samples.len() * percent).div_ceil(100) - 1] as f64 / 1000.0
    };
    println!(
        "{label:<28} snapshot p50 {:>8.1} p95 {:>8.1} | plan p50 {:>8.1} p95 {:>8.1} (us) | commands {}",
        at(&mut snapshot, 50),
        at(&mut snapshot, 95),
        at(&mut plan, 50),
        at(&mut plan, 95),
        commands / frames
    );
    if let Some(hash) = hash {
        println!("HASH {label}: {:016x}", std::hash::Hasher::finish(&hash));
    }
}

fn fix_scene_clock(scene: &mut AppSceneSnapshot, frame: usize) {
    let time = TimeUs(5_000_000 + frame as i64 * 1_000_000 / 120);
    let operating_time_ms = (time.0 / 1_000) as i32;
    match scene {
        AppSceneSnapshot::Select(snapshot) => {
            snapshot.time = time;
            snapshot.selection_time = time;
            snapshot.option_panel_time = time;
            snapshot.operating_time_ms = operating_time_ms;
            snapshot.current_fps = 120;
        }
        AppSceneSnapshot::Decide(snapshot) | AppSceneSnapshot::Play(snapshot) => {
            snapshot.play_elapsed_time = time;
            snapshot.operating_time_ms = operating_time_ms;
            snapshot.current_fps = 120;
        }
        AppSceneSnapshot::Result(snapshot) => {
            snapshot.elapsed_time = time;
            snapshot.operating_time_ms = operating_time_ms;
            snapshot.current_fps = 120;
        }
        AppSceneSnapshot::Front(_) => {}
    }
}

/// cache の識別子と batch の区切りを除いた、描く順の primitive のハッシュ。
fn hash_plan(plan: &bmz_render::plan::DrawPlan, hash: &mut impl std::hash::Hasher) {
    use bmz_render::plan::DrawCommand;
    use std::hash::Hash;
    format!("{:?}", plan.clear).hash(hash);
    for command in &plan.commands {
        if let DrawCommand::RectBatch { rects, .. } = command {
            for rect in rects.iter() {
                format!("{:?}", DrawCommand::Rect { rect: rect.rect, color: rect.color })
                    .hash(hash);
            }
        } else {
            format!("{command:?}").hash(hash);
        }
    }
}

#[test]
#[ignore = "release CPU probe; needs X11"]
fn scene_cpu_probe() {
    let env = |name: &str, default: usize| {
        std::env::var(name).ok().and_then(|value| value.parse().ok()).unwrap_or(default)
    };
    let songs = env("BMZ_SCENE_PROBE_SONGS", 100_000);
    let frames = env("BMZ_SCENE_PROBE_FRAMES", 3000);
    let only = std::env::var("BMZ_SCENE_PROBE_ONLY").unwrap_or_default();
    let skins = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/skins");
    let skins = skins.canonicalize().unwrap();

    let event_loop =
        EventLoop::<AppUserEvent>::with_user_event().with_any_thread(true).build().unwrap();
    let data = crate::bootstrap::profile_tests::ProfileTestDir::new();
    let mut boot = data.boot();
    boot.app_config.input.gamepad_enabled = false;
    let (maintenance_tx, _) = tokio::sync::watch::channel(false);
    let mut app = WinitApp::new(
        boot,
        AppOptions { viewer_play: true, ..Default::default() },
        Instant::now(),
        None,
        None,
        Arc::new(AtomicBool::new(false)),
        event_loop.create_proxy(),
        LogBuffer::default(),
        maintenance_tx,
        None,
    )
    .unwrap();
    app.viewer_mode = false;
    app.viewer_waiting = false;
    app.ui.focused = true;
    app.select.select_items = (0..songs).map(song).collect();
    app.select.selected_index = songs / 2;

    for (name, select, decide, result) in [
        ("default", "default/select.json", "default/decide.json", "default/result.json"),
        ("Tsubaki", "Tsubaki/select.luaskin", "Tsubaki/decide.luaskin", "Tsubaki/result.luaskin"),
    ] {
        if !only.is_empty() && !only.split(',').any(|value| value == name) {
            continue;
        }
        load_skin(&mut app, SkinKind::Select, &skins.join(select));
        load_skin(&mut app, SkinKind::Decide, &skins.join(decide));
        load_skin(&mut app, SkinKind::Result, &skins.join(result));

        app.play.pending_decide = None;
        app.result.finished_play = None;
        // 開始演出の後の状態を測る。
        let settled = Instant::now() - Duration::from_secs(5);
        app.select.select_scene_timer_armed = true;
        app.select.select_scene_started_at = settled;
        assert!(app.view_state() == AppViewState::Select);
        measure(&mut app, &format!("{name} select idle"), frames, |_, _| {});
        measure(&mut app, &format!("{name} select moving"), frames, |app, frame| {
            if frame % 24 == 0 {
                app.select.selected_index = songs / 2 + frame / 24;
            }
        });

        let mut snapshot = RenderSnapshot {
            title: "Synthetic 合成曲".into(),
            subtitle: "[ANOTHER]".into(),
            artist: "Artist アーティスト".into(),
            genre: "HARDCORE TECHNO".into(),
            play_level: "12".into(),
            total_notes: 2000,
            player_stats: Some(Arc::clone(&app.select.player_stats)),
            ..Default::default()
        };
        snapshot.min_bpm = 120.0;
        snapshot.max_bpm = 180.0;
        app.play.pending_decide = Some(Box::new(DecideTransition {
            chart_id: 1,
            options: Default::default(),
            launch: DecideLaunch::Play,
            started_at: settled,
            fadeout_started_at: None,
            cancel: false,
            exit: DecideExit::Fadeout,
            snapshot,
            title_override: None,
            one_bass_checked: false,
        }));
        assert!(app.view_state() == AppViewState::Decide);
        measure(&mut app, &format!("{name} decide"), frames, |_, _| {});
        app.play.pending_decide = None;

        let mut finished = super::result_runtime::debug_boot_finished_play_session();
        finished.summary.graph = Arc::new(probe_graph());
        app.result.finished_play = Some(finished);
        app.result.result_scene_started_at = settled;
        assert!(app.view_state() == AppViewState::Result);
        measure(&mut app, &format!("{name} result"), frames, |_, _| {});
        measure(&mut app, &format!("{name} result panel 2"), frames, |app, _| {
            app.result.result_panel = 2;
        });
        app.result.result_panel = 0;
        app.result.finished_play = None;
    }
}

fn probe_graph() -> bmz_render::snapshot::ResultGraphSnapshot {
    use bmz_render::snapshot::{
        ResultEarlyLateGraphBucket, ResultGaugeGraphPoint, ResultJudgeGraphBucket,
        ResultNoteGraphBucket, ResultTimingPoint,
    };
    let mut graph = bmz_render::snapshot::ResultGraphSnapshot::default();
    for second in 0..180 {
        graph.judge_graph_buckets.push(ResultJudgeGraphBucket { values: [0, 20, 5, 0, 0, 0] });
        graph.note_graph_buckets.push(ResultNoteGraphBucket { values: [0, 1, 2, 0, 0, 22, 0] });
        graph
            .early_late_graph_buckets
            .push(ResultEarlyLateGraphBucket { values: [0, 20, 3, 0, 0, 0, 2, 0, 0, 0] });
        graph.judge_graph_density.push(25);
        for half in 0..2 {
            for gauge_type in 0..6 {
                graph.gauge_points.push(ResultGaugeGraphPoint {
                    time_ms: second * 1000 + half * 500,
                    value: 60.0 + (second % 40) as f32,
                    max: 100.0,
                    border: 80.0,
                    gauge_type,
                    course_section_start: false,
                });
            }
        }
        for note in 0..25 {
            let delta_ms = i64::from((second * 17 + note * 7) % 81) - 40;
            graph.timing_points.push(ResultTimingPoint {
                time_ms: second * 1000 + note * 40,
                delta_us: delta_ms * 1000,
                judge: if note < 20 { Judge::PGreat } else { Judge::Great },
            });
            graph.timing_distribution.add(delta_ms as i32);
        }
    }
    graph.refresh_timing_metrics();
    graph
}
