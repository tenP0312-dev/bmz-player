//! プレイの見本のテスト。

use super::*;

const TARGETS: [(KeyMode, bool); 13] = [
    (KeyMode::K4, false),
    (KeyMode::K5, false),
    (KeyMode::K6, false),
    (KeyMode::K7, false),
    (KeyMode::K8, false),
    (KeyMode::K9, false),
    (KeyMode::K10, false),
    (KeyMode::K14, false),
    (KeyMode::K24, false),
    (KeyMode::K48, false),
    (KeyMode::K5, true),
    (KeyMode::K7, true),
    (KeyMode::K24, true),
];

fn label(key_mode: KeyMode, battle: bool) -> String {
    format!("{}{}", if battle { "battle" } else { "play" }, key_mode.as_str())
}

fn dump(name: &str, size: SurfaceSize, rgba: &[u8]) {
    if let Ok(dir) = std::env::var("BMZ_PREVIEW_DUMP") {
        image::save_buffer(
            Path::new(&dir).join(format!("preview-{name}.png")),
            rgba,
            size.width,
            size.height,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
}

fn new_run(renderer: &Renderer, key_mode: KeyMode, battle: bool) -> PlayRun {
    let sample = Arc::new(PlaySample::new(key_mode, battle));
    let profile = play_preview_profile(&ProfileConfig::new_default("p", "Name", 0));
    let document = renderer.skin_preview_document().unwrap();
    let ending = PlayEnding::from_skin(document, |timer| {
        renderer.skin_preview_timer_animation_duration_ms(timer)
    });
    PlayRun::new(sample, profile, document, ending)
}

fn load_preview(
    renderer: &mut Renderer,
    manifest: &SkinManifest,
    fixture: &Fixture,
    skin: &SkinConfig,
    target: SkinPreviewTarget,
) -> (Duration, Duration) {
    let runtime = SkinPreviewRuntime::default();
    let mut profile = ProfileConfig::new_default("p", "Name", 0);
    profile.skin = skin.clone();
    let key = PreviewKey::new(target, &profile, [1280, 720], 0);
    let load = preview_skin_load(&fixture.paths, skin, target, Default::default()).unwrap();
    let started = Instant::now();
    let worker = spawn_preview_worker(
        &runtime,
        key,
        load,
        &fixture.paths,
        skin,
        renderer.gpu_uploader().unwrap(),
    )
    .unwrap();
    let uploaded = worker.results.recv().unwrap().result.unwrap();
    let loaded = started.elapsed();
    let installing = Instant::now();
    install_preview_skin(renderer, manifest.clone(), uploaded);
    (loaded, installing.elapsed())
}

/// プレイの見本を、同梱のスキンですべての鍵盤数と BATTLE について実際に描く。
#[test]
#[ignore = "requires a GPU"]
fn play_previews_render_every_bundled_slot() {
    let fixture = Fixture::new();
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 1280, height: 720 }).unwrap();
    renderer.set_default_font_search_paths(vec![fixture.paths.bundled_noto_cjk_font_root()]);
    let manifest = crate::skin_loader::load_default_skin_into_renderer_from_paths(
        &mut renderer,
        &fixture.paths,
    )
    .unwrap();
    for (key_mode, battle) in TARGETS {
        let name = label(key_mode, battle);
        let target = SkinPreviewTarget::Play { key_mode, battle };
        let (loaded, installed) =
            load_preview(&mut renderer, &manifest, &fixture, &fixture.skin, target);
        let [width, height] = renderer.skin_preview_document_size().unwrap();
        let size = preview_size(width, height);
        let mut run = new_run(&renderer, key_mode, battle);
        let scene_us = 6_000_000;
        run.advance_to(scene_us);
        let snapshot = run.snapshot(scene_us);
        assert!(snapshot.combo > 0, "{name}");
        assert!(!snapshot.visible_notes.is_empty(), "{name}");
        let scene = AppSceneSnapshot::Play(snapshot);
        assert!(renderer.render_skin_preview(scene, size).unwrap().is_some());
        let (_, rgba) = renderer.read_skin_preview_rgba().unwrap().unwrap();
        assert!(
            rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[..3] != rgba[..3]),
            "{name} is blank"
        );
        eprintln!(
            "{name}: load {loaded:?}, install {installed:?}, GPU {} bytes",
            renderer.skin_preview_gpu_bytes()
        );
        dump(&name, size, &rgba);
    }
}

/// ノーツ・キービーム・ボム・長押し・READY・終了を出す、確認用の小さいプレイスキンを
/// JSON / Lua / LR2 で書く。
fn write_play_skins(directory: &Path) {
    super::write_digits(&directory.join("digits.png"));
    image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 255, 255, 255]))
        .save(directory.join("white.png"))
        .unwrap();
    // 鍵盤1〜7と皿の順。タイマーの番号は鍵盤が 1〜7、皿が 0。
    let lanes: Vec<(i32, u32)> =
        (1..=7).map(|key| (key, 220 + key as u32 * 60)).chain([(0, 200)]).collect();
    let repeat =
        |id: &str| lanes.iter().map(|_| format!(r#""{id}""#)).collect::<Vec<_>>().join(",");
    let note_dst = lanes
        .iter()
        .map(|(_, x)| format!(r#"{{"x":{x},"y":100,"w":56,"h":560}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let rect = |timer: Option<i32>,
                op: Option<i32>,
                x: u32,
                y: u32,
                w: u32,
                h: u32,
                color: [u32; 4]| {
        let timer = timer.map_or(String::new(), |timer| format!(r#""timer":{timer},"#));
        let op = op.map_or(String::new(), |op| format!(r#""op":[{op}],"#));
        let [r, g, b, a] = color;
        format!(
            r#"{{"id":"white",{timer}{op}"dst":[{{"x":{x},"y":{y},"w":{w},"h":{h},"r":{r},"g":{g},"b":{b},"a":{a}}}]}}"#
        )
    };
    // 出てから消える演出。
    let flash = |timer: i32, x: u32, y: u32, w: u32, h: u32, color: [u32; 3], ms: u32| {
        let [r, g, b] = color;
        format!(
            r#"{{"id":"white","timer":{timer},"loop":-1,"dst":[{{"time":0,"x":{x},"y":{y},"w":{w},"h":{h},"r":{r},"g":{g},"b":{b},"a":255}},{{"time":{ms},"a":0}}]}}"#
        )
    };
    let mut destinations = vec![rect(None, None, 196, 96, 540, 568, [24, 24, 40, 255])];
    for &(key, x) in &lanes {
        destinations.push(rect(Some(100 + key), None, x, 100, 56, 560, [40, 90, 200, 160]));
        // 長押し中。
        destinations.push(rect(Some(70 + key), None, x, 60, 56, 16, [60, 220, 90, 255]));
    }
    destinations.push(r#"{"id":"notes"}"#.to_string());
    destinations.push(rect(None, None, 196, 96, 540, 5, [255, 210, 120, 255]));
    for &(key, x) in &lanes {
        destinations.push(flash(50 + key, x, 90, 56, 40, [255, 200, 60], 250));
    }
    // READY、フルコンボ、読み込み中、終わりの暗転。
    destinations.push(flash(40, 330, 380, 270, 70, [80, 200, 255], 900));
    destinations.push(flash(48, 196, 300, 540, 40, [255, 90, 200], 1200));
    destinations.push(rect(None, Some(80), 330, 340, 270, 24, [220, 80, 80, 255]));
    destinations.push(
        r#"{"id":"white","timer":2,"loop":500,"dst":[{"time":0,"x":0,"y":0,"w":1280,"h":720,"r":0,"g":0,"b":0,"a":0},{"time":500,"a":255}]}"#
            .to_string(),
    );
    let mut values = Vec::new();
    // EX・コンボ・ゲージ・ベストとの差・目標との差。
    for (row, number) in [71, 104, 107, 152, 153].into_iter().enumerate() {
        values.push(format!(
            r#"{{"id":"n{row}","src":"digits","x":0,"y":0,"w":200,"h":32,"divx":10,"digit":5,"ref":{number}}}"#
        ));
        destinations.push(format!(
            r#"{{"id":"n{row}","dst":[{{"x":820,"y":{},"w":36,"h":54}}]}}"#,
            560 - row * 80
        ));
    }
    destinations.push(r#"{"id":"title","dst":[{"x":40,"y":672,"w":900,"h":36}]}"#.to_string());
    let header = r#""type":0,"w":1280,"h":720,"loadstart":300,"loadend":900,"playstart":1200,"finishmargin":600,"fadeout":500"#;
    let note = format!(
        r#"{{"id":"notes","note":[{note}],"lnstart":[{note}],"lnend":[{note}],"lnbody":[{body}],"mine":[{note}],"size":[14,14,14,14,14,14,14,14],"dst":[{note_dst}]}}"#,
        note = repeat("white"),
        body = repeat("body"),
    );
    let json = format!(
        r#"{{{header},
            "source":[{{"id":"white","path":"white.png"}},{{"id":"digits","path":"digits.png"}}],
            "image":[{{"id":"white","src":"white","x":0,"y":0,"w":8,"h":8}},
                {{"id":"body","src":"digits","x":0,"y":0,"w":200,"h":32}}],
            "text":[{{"id":"title","size":32,"ref":12}}],
            "value":[{}],
            "note":{note},
            "destination":[{}]}}"#,
        values.join(","),
        destinations.join(",")
    );
    std::fs::write(directory.join("play.json"), json).unwrap();

    std::fs::write(
        directory.join("play.lua"),
        r#"
            local s = require('main_state')
            local lanes = {}
            for key = 1, 7 do lanes[#lanes + 1] = {key, 220 + key * 60} end
            lanes[#lanes + 1] = {0, 200}
            local function all(id) local t = {} for i = 1, 8 do t[i] = id end return t end
            local note_dst = {}
            for i, lane in ipairs(lanes) do note_dst[i] = {x=lane[2], y=100, w=56, h=560} end
            local destination = {{id='notes'}}
            -- 判定ラインから押している鍵盤を、Lua の実行時の条件で出す。
            for _, lane in ipairs(lanes) do
                local timer = 100 + lane[1]
                destination[#destination + 1] = {id='white',
                    draw=function() return s.timer(timer) ~= s.timer_off_value end,
                    dst={{x=lane[2], y=40, w=56, h=50, r=80, g=160, b=255}}}
                destination[#destination + 1] = {id='white', timer=50 + lane[1], loop=-1,
                    dst={{time=0, x=lane[2], y=90, w=56, h=40, r=255, g=200, b=60},
                        {time=250, a=0}}}
            end
            local lines = {
                function() return 'Lua: ' .. s.text(12) .. ' / ' .. s.text(2) end,
                function() return 'EX ' .. s.number(71) .. '  COMBO ' .. s.number(104) end,
                function() return 'GAUGE ' .. s.number(107) .. '  NOTES ' .. s.number(74) end,
                function() return 'BEST ' .. s.number(150) .. '  TARGET ' .. s.number(151) end,
                function() return 'BPM ' .. s.number(160) .. '  READY ' .. tostring(s.timer(40) ~= s.timer_off_value) end,
            }
            local text = {}
            for i, value in ipairs(lines) do
                text[i] = {id='t'..i, size=34, value=value}
                destination[#destination + 1] =
                    {id='t'..i, dst={{x=780, y=640 - i * 70, w=460, h=38}}}
            end
            return {
                type=0, w=1280, h=720, loadstart=300, loadend=900, playstart=1200,
                finishmargin=600, fadeout=500,
                source={{id='white', path='white.png'}},
                image={{id='white', src='white', x=0, y=0, w=8, h=8}},
                text=text,
                note={id='notes', note=all('white'), lnstart=all('white'), lnend=all('white'),
                    lnbody=all('white'), mine=all('white'), size={14,14,14,14,14,14,14,14},
                    dst=note_dst},
                destination=destination,
            }
        "#,
    )
    .unwrap();

    let mut lr2 = String::from(
        "#INFORMATION,0,preview,test\n#RESOLUTION,1\n#LOADSTART,300\n#LOADEND,900\n\
         #PLAYSTART,1200\n#FINISHMARGIN,600\n#FADEOUT,500\n#IMAGE,white.png\n#IMAGE,digits.png\n",
    );
    let lanes_lr2: Vec<(i32, u32)> =
        std::iter::once((0, 200)).chain((1..=7).map(|key| (key, 220 + key as u32 * 60))).collect();
    for &(key, x) in &lanes_lr2 {
        let y = 720 - 100;
        for command in ["SRC_NOTE", "SRC_LN_START", "SRC_LN_END", "SRC_LN_BODY", "SRC_MINE"] {
            lr2.push_str(&format!("#{command},{key},0,0,0,8,8,1,1,0,0\n"));
        }
        lr2.push_str(&format!(
            "#DST_NOTE,{key},0,{x},{y},56,14,0,255,255,255,255,0,0,0,0,0,0,0,0,0\n"
        ));
        // キービーム。
        lr2.push_str(&format!(
            "#SRC_IMAGE,0,0,0,0,8,8,1,1,0,0\n\
             #DST_IMAGE,0,0,{x},60,56,560,0,160,40,90,200,1,0,0,0,0,{},0,0,0\n",
            100 + key
        ));
        // ボム。
        lr2.push_str(&format!(
            "#SRC_IMAGE,0,0,0,0,8,8,1,1,0,0\n\
             #DST_IMAGE,0,0,{x},590,56,40,0,255,255,200,60,1,0,0,0,-1,{timer},0,0,0\n\
             #DST_IMAGE,0,250,{x},590,56,40,0,0,255,200,60,1,0,0,0,-1,{timer},0,0,0\n",
            timer = 50 + key
        ));
    }
    for (row, number) in [71, 104, 107, 152].into_iter().enumerate() {
        lr2.push_str(&format!(
            "#SRC_NUMBER,0,1,0,0,200,32,10,1,0,0,{number},0,5\n\
             #DST_NUMBER,0,0,820,{},36,54,0,255,255,255,255,0,0,0,0,0,0,0,0,0\n",
            100 + row * 90
        ));
    }
    std::fs::write(directory.join("play.lr2skin"), lr2).unwrap();
}

/// 1周を30fpsで流し、本体と同じタイマー・判定が出ることと、本物のプレイのスキンが
/// 変わらないことを確かめる。組み立てと描画の時間も出す。
#[test]
#[ignore = "requires a GPU"]
fn play_preview_loops_and_leaves_the_real_play_untouched() {
    let fixture = Fixture::new();
    write_play_skins(&fixture.root.as_ref().join("data/skins/Test"));
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 1280, height: 720 }).unwrap();
    renderer.set_default_font_search_paths(vec![fixture.paths.bundled_noto_cjk_font_root()]);
    let manifest = crate::skin_loader::load_default_skin_into_renderer_from_paths(
        &mut renderer,
        &fixture.paths,
    )
    .unwrap();
    // 本物のプレイ画面。
    crate::skin_loader::install_decoded_skin(
        &mut renderer,
        crate::skin_loader::decode_beatoraja_skin(
            &fixture.paths.default_skin_root().join("play7.json"),
            SkinKind::Play,
        )
        .unwrap(),
        manifest.clone(),
    )
    .unwrap();
    let real_textures = renderer.active_skin_texture_ids();
    renderer.prepare_scene(AppSceneSnapshot::Play(RenderSnapshot {
        title: "REAL".to_string(),
        ..RenderSnapshot::default()
    }));
    let real_frame = read_real_frame(&mut renderer);

    for (skin_name, key_mode, battle) in [
        ("", KeyMode::K7, false),
        ("", KeyMode::K14, false),
        ("", KeyMode::K9, false),
        ("", KeyMode::K5, false),
        ("", KeyMode::K7, true),
        ("play.json", KeyMode::K7, false),
        ("play.lua", KeyMode::K7, false),
        ("play.lr2skin", KeyMode::K7, false),
    ] {
        let name = format!(
            "{}-{}",
            if skin_name.is_empty() { "default" } else { skin_name },
            label(key_mode, battle)
        );
        let mut skin = fixture.skin.clone();
        if !skin_name.is_empty() {
            skin.play7 = format!("data:skins/Test/{skin_name}");
        }
        let target = SkinPreviewTarget::Play { key_mode, battle };
        load_preview(&mut renderer, &manifest, &fixture, &skin, target);
        let [width, height] = renderer.skin_preview_document_size().unwrap();
        let size = preview_size(width, height);

        let creating = Instant::now();
        let sample = Arc::new(PlaySample::new(key_mode, battle));
        let sampled = creating.elapsed();
        drop(sample);
        let creating = Instant::now();
        let mut run = new_run(&renderer, key_mode, battle);
        let created = creating.elapsed();

        let (mut building, mut drawing) = (Vec::new(), Vec::new());
        let mut seen = [false; 8];
        let mut frame = 0_i64;
        loop {
            let scene_us = frame * 33_333;
            if run.exit_us().is_some_and(|exit| scene_us >= exit) {
                break;
            }
            assert!(frame < 30 * 40, "{name} never finishes");
            let started = Instant::now();
            run.advance_to(scene_us);
            let snapshot = run.snapshot(scene_us);
            building.push(started.elapsed());
            for (flag, value) in seen.iter_mut().zip([
                !snapshot.resources_loaded,
                snapshot.ready_elapsed_time.is_some(),
                snapshot.keyon_ms[Lane::Key1.index()].is_some(),
                snapshot.keyoff_ms[Lane::Key1.index()].is_some(),
                !snapshot.recent_judgements.is_empty(),
                !snapshot.visible_long_notes.is_empty(),
                snapshot.full_combo_elapsed_ms.is_some(),
                snapshot.fadeout_elapsed_ms.is_some(),
            ]) {
                *flag |= value;
            }
            let started = Instant::now();
            let scene = AppSceneSnapshot::Play(snapshot);
            assert!(renderer.render_skin_preview(scene, size).unwrap().is_some());
            drawing.push(started.elapsed());
            // 読み込み中、READY、演奏中、終わりの前後を残す。
            if matches!(frame, 15 | 50 | 190 | 200 | 390) {
                let (_, rgba) = renderer.read_skin_preview_rgba().unwrap().unwrap();
                dump(&format!("{name}-{frame:03}"), size, &rgba);
            }
            frame += 1;
        }
        let exit = run.exit_us().unwrap();
        // 読み込みの時間が無いスキンは、読み込み中の表示が出ない。
        let has_loading = !skin_name.is_empty();
        assert_eq!(seen[0], has_loading, "{name}");
        assert!(seen[1..].iter().all(|seen| *seen), "{name} {seen:?}");
        assert!((13_000_000..22_000_000).contains(&exit), "{name} {exit}");
        building.sort();
        drawing.sort();
        let median_and_max =
            |values: &[Duration]| (values[values.len() / 2], values[values.len() - 1]);
        eprintln!(
            "{name}: loop {:.1}s, frames {frame}, sample {sampled:?}, run {created:?}, \
             advance+snapshot {:?}, render {:?}, GPU {} bytes",
            exit as f64 / 1e6,
            median_and_max(&building),
            median_and_max(&drawing),
            renderer.skin_preview_gpu_bytes(),
        );
        assert!(renderer.active_skin_texture_ids().iter().all(|id| real_textures.contains(id)
            || is_skin_preview_texture(bmz_render::plan::TextureId(id.0))));
        assert_eq!(read_real_frame(&mut renderer), real_frame, "{name}");
    }

    renderer.release_skin_preview();
    assert_eq!(renderer.skin_preview_gpu_bytes(), 0);
    assert_eq!(renderer.active_skin_texture_ids(), real_textures);
    assert_eq!(read_real_frame(&mut renderer), real_frame);
}

#[test]
fn sample_values_agree_for_every_slot() {
    for (key_mode, battle) in TARGETS {
        let name = label(key_mode, battle);
        let sample = Arc::new(PlaySample::new(key_mode, battle));
        let profile = play_preview_profile(&ProfileConfig::new_default("p", "Name", 0));
        let session = sample.session(&profile);
        let notes = session.scored_total_notes;
        // BATTLE の総ノーツ数とベストは1人分。
        assert_eq!(sample.ghost.len(), notes as usize, "{name}");
        assert!(sample.best_ex_score() < notes * 2, "{name}");
        assert!(sample.target(notes).unwrap().ex_score < notes * 2, "{name}");
        let doubled = if battle { sample.chart.total_notes / 2 } else { sample.chart.total_notes };
        assert_eq!(doubled, notes, "{name}");
        // すべての鍵盤と皿にノーツがある。
        for &lane in sample.chart.metadata.key_modes.layout().raw().active_lanes() {
            assert!(!sample.chart.notes_for_lane(lane).is_empty(), "{name} {lane:?}");
        }
        for long in &sample.chart.long_notes {
            let overlapping = sample
                .chart
                .notes_for_lane(long.lane)
                .iter()
                .any(|note| note.time > long.start_time && note.time < long.end_time);
            assert!(!overlapping, "{name} {:?}", long.lane);
        }

        // 見逃しなく最後まで弾けて、値どうしが揃う。
        let document: bmz_render::skin::SkinDocument =
            serde_json::from_str(r#"{"type":0,"w":1280,"h":720}"#).unwrap();
        let ending = PlayEnding::from_skin(&document, |_| 0);
        let mut run = PlayRun::new(sample.clone(), profile, &document, ending);
        run.advance_to(30_000_000);
        let exit = run.exit_us().unwrap_or_else(|| panic!("{name} never finishes"));
        assert!((12_000_000..20_000_000).contains(&exit), "{name} {exit}");
        let snapshot = run.snapshot(exit);
        assert_eq!(snapshot.past_notes, notes, "{name}");
        assert_eq!(snapshot.combo, notes, "{name}");
        assert_eq!(snapshot.best_ex_score, Some(sample.best_ex_score()), "{name}");
        assert_eq!(snapshot.projected_best_ex_score, Some(sample.best_ex_score()), "{name}");
        assert!(snapshot.ex_score > notes && snapshot.ex_score <= notes * 2, "{name}");
        assert!(!snapshot.autoplay && !snapshot.replay_playback, "{name}");
        let mode = play_preview_session_mode(battle);
        assert_eq!(
            snapshot.skin_attempt.session_mode_index,
            Some(crate::skin_extension::session_mode_index(mode)),
            "{name}"
        );
        assert_eq!(snapshot.skin_attempt.keys.double_option_index(), Some(0), "{name}");
        assert_eq!(snapshot.skin_attempt.has_bga, Some(false), "{name}");
        assert_eq!(
            snapshot.skin_attempt.keys.source_key_mode().map(|mode| mode.raw()),
            Some(key_mode),
            "{name}"
        );
    }
}

fn play_target(key_mode: KeyMode, battle: bool) -> SkinPreviewTarget {
    SkinPreviewTarget::Play { key_mode, battle }
}

#[test]
fn play_preview_keys_follow_the_slot_the_play_uses() {
    let mut profile = ProfileConfig::new_default("default", "Name", 0);
    let key = |profile: &ProfileConfig, key_mode, battle| {
        PreviewKey::new(play_target(key_mode, battle), profile, [1280, 720], 0)
    };
    let (play7, play5, battle7) =
        (key(&profile, KeyMode::K7, false), key(&profile, KeyMode::K5, false), {
            key(&profile, KeyMode::K7, true)
        });
    assert_ne!(play7, play5);
    assert_ne!(play7, battle7);
    // BATTLE の指定が無ければ、本体と同じくプレイの枠の変更が反映される。
    profile.skin.play7_options.insert("A".into(), "B".into());
    assert_ne!(key(&profile, KeyMode::K7, false), play7);
    assert_ne!(key(&profile, KeyMode::K7, true), battle7);
    assert_eq!(key(&profile, KeyMode::K5, false), play5);
    // 指定があれば BATTLE の枠だけに従う。
    profile.skin.battle7 = "battle.json".into();
    let battle7 = key(&profile, KeyMode::K7, true);
    profile.skin.play7_offsets.push(crate::config::profile_config::SkinOffsetConfig {
        name: Some("offset".into()),
        x: 1,
        ..Default::default()
    });
    assert_eq!(key(&profile, KeyMode::K7, true), battle7);
}

#[test]
fn a_play_preview_load_uses_bundled_skins_and_writes_nothing() {
    let mut fixture = Fixture::new();
    let load = |fixture: &Fixture, key_mode, battle| {
        preview_skin_load(
            &fixture.paths,
            &fixture.skin,
            play_target(key_mode, battle),
            Default::default(),
        )
    };
    let files = |fixture: &Fixture| {
        let mut pending = vec![fixture.root.as_ref().to_path_buf()];
        let mut found = Vec::new();
        while let Some(directory) = pending.pop() {
            for entry in std::fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    found.push(path);
                }
            }
        }
        found.sort();
        found
    };
    let before = files(&fixture);
    for (key_mode, battle) in TARGETS {
        let load = load(&fixture, key_mode, battle).unwrap();
        assert!(load.path.is_file(), "{}", load.path.display());
        // Lua には架空の譜面の値だけを渡す。
        assert_eq!(load.runtime_state.text_values.get(&2).unwrap(), PREVIEW_PLAYER_NAME);
        assert_eq!(load.runtime_state.number_values.get(&90), Some(&150));
    }
    // 曲 DB・スコア DB・記録のファイルを作らない。
    assert_eq!(files(&fixture), before);
    assert!(load(&fixture, KeyMode::K24, true).unwrap().path.ends_with("battle24.json"));

    fixture.skin.play5 = "data:skins/Test/not-a-skin.txt".to_string();
    assert!(load(&fixture, KeyMode::K5, false).is_none());
    assert!(load(&fixture, KeyMode::K5, true).is_none());
    assert!(load(&fixture, KeyMode::K7, false).is_some());

    let skins = fixture.root.as_ref().join("data/skins/Test");
    std::fs::write(skins.join("broken.json"), "{").unwrap();
    fixture.skin.play7 = "data:skins/Test/broken.json".to_string();
    let broken = load(&fixture, KeyMode::K7, false).unwrap();
    let context = fixture.paths.skin_path_context(&fixture.skin, &broken.path).unwrap();
    let roots = context.policy().root_paths();
    let result = decode_skin_request_scoped(
        BeatorajaSkinDecodeRequest {
            pinned_sources: None,
            skin_path: context.entry_file(),
            kind: SkinKind::Play,
            options: &broken.options,
            files: &broken.files,
            runtime_state: &broken.runtime_state,
            library_roots: &roots,
            document_cache: None,
            source_cache: None,
            texture_cache: None,
            font_cache: None,
            installed_fonts: None,
        },
        SkinDecodeScope::Preview,
        &|| false,
    );
    assert!(result.is_err());
}

#[test]
fn the_play_sample_is_reused_until_the_key_count_changes_or_the_preview_closes() {
    let mut runtime = SkinPreviewRuntime::default();
    let first = runtime.play_sample(KeyMode::K7, false);
    assert!(Arc::ptr_eq(&first, &runtime.play_sample(KeyMode::K7, false)));
    let battle = runtime.play_sample(KeyMode::K7, true);
    assert_eq!(battle.chart.metadata.key_modes.layout().raw(), KeyMode::K14);
    assert_eq!(
        runtime.play_sample(KeyMode::K5, false).chart.metadata.key_modes.layout().raw(),
        KeyMode::K5
    );
    runtime.forget();
    assert!(runtime.play_sample.is_none());
    assert!(runtime.play_run.is_none());
}
