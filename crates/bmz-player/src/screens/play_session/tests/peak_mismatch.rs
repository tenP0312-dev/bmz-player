//! 正規化の解析で見込む peak と、実際の mixer の peak を比べる測定専用テスト（Issue #269）。
//! `cargo test -p bmz-player --locked peak_mismatch -- --ignored --nocapture`
//!
//! 音源と譜面はすべて合成。実際の読み込み・解析・予約・mixer を通す。

use std::path::{Path, PathBuf};

use bmz_audio::clock::AudioClock;
use bmz_audio::engine::AudioEngine;
use bmz_audio::queue::{AudioScheduler, ScheduledSound};
use bmz_gameplay::session::{AutoKeysoundScheduler, BgmScheduler, PlayEndSignal};

use super::*;

const RATE: u32 = 48_000;

struct Rng(u64);

impl Rng {
    /// `[-1, 1)` の疑似乱数。
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (self.0 >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }
}

fn write_wav(path: &Path, seconds: f64, mut wave: impl FnMut(f64) -> f64) {
    let pcm = (0..(seconds * f64::from(RATE)) as usize)
        .flat_map(|i| {
            let value = wave(i as f64 / f64::from(RATE)).clamp(-1.0, 1.0);
            ((value * 32_767.0) as i16).to_le_bytes()
        })
        .collect::<Vec<_>>();
    let header = wav_header(1, 1, RATE, 16, pcm.len() as u32);
    std::fs::write(path, [header, pcm].concat()).unwrap();
}

fn sine(t: f64, hz: f64) -> f64 {
    (t * std::f64::consts::TAU * hz).sin()
}

fn decay(hz: f64, rate: f64) -> impl FnMut(f64) -> f64 {
    move |t| 0.9 * (-t * rate).exp() * sine(t, hz)
}

/// 打音 4 種と持続音 1 種を鳴らす BMS。
fn drum_bms(dir: &Path) -> PathBuf {
    write_wav(&dir.join("kick.wav"), 0.4, decay(55.0, 8.0));
    let mut noise = Rng(7);
    write_wav(&dir.join("snare.wav"), 0.3, move |t| 0.8 * (-t * 12.0).exp() * noise.unit());
    write_wav(&dir.join("lead.wav"), 0.5, decay(440.0, 3.0));
    write_wav(&dir.join("bass.wav"), 0.5, decay(82.4, 4.0));
    write_wav(&dir.join("pad.wav"), 2.0, |t| 0.4 * sine(t, 220.0));
    let mut text = String::from(
        "#PLAYER 1\n#BPM 160\n#RANK 2\n#TOTAL 200\n#WAV01 kick.wav\n#WAV02 snare.wav\n\
         #WAV03 lead.wav\n#WAV04 bass.wav\n#WAV05 pad.wav\n",
    );
    for measure in 1..=12 {
        text += &format!("#{measure:03}01:05\n#{measure:03}01:0101010101010101\n");
        text += &format!("#{measure:03}11:0100000001000000\n#{measure:03}12:0000020000000200\n");
        text += &format!("#{measure:03}13:0303030303030303\n#{measure:03}14:0400040004000400\n");
    }
    let path = dir.join("drum.bms");
    std::fs::write(&path, text).unwrap();
    path
}

/// 16 分間隔の音を BGM とキーへ置く BMSON。`continues` なら持続音を `c` でつないで切り、
/// そうでなければ 2 秒の余韻を持つ打音を毎回頭から鳴らす（`c=false`）。
fn sliced_bmson(dir: &Path, sources: usize, continues: bool) -> PathBuf {
    const PIECES: u64 = 400;
    let mut channels = Vec::new();
    for source in 0..sources {
        let name = format!("stem{source}.wav");
        // 200 BPM の 16 分は 75 ms。
        let hz = 110.0 * (source as f64 * 0.37 + 1.0);
        // 正弦波だけだと周期がそろって打ち消し合うので、雑音を混ぜる。
        let mut noise = Rng(source as u64 + 11);
        let seconds = if continues { PIECES as f64 * 0.075 } else { 2.0 };
        write_wav(&dir.join(&name), seconds, move |t| {
            let fade = if continues { 1.0 } else { (-t * 2.0).exp() };
            fade * (0.2 * sine(t, hz) + 0.1 * noise.unit())
        });
        let notes = (0..PIECES)
            .map(|i| {
                let x = if (i + source as u64).is_multiple_of(4) { source % 7 + 1 } else { 0 };
                let c = continues && i > 0;
                format!(r#"{{"x":{x},"y":{},"l":0,"c":{c}}}"#, 240 + i * 60)
            })
            .collect::<Vec<_>>()
            .join(",");
        channels.push(format!(r#"{{"name":"{name}","notes":[{notes}]}}"#));
    }
    let text = format!(
        r#"{{"version":"1.0.0","info":{{"title":"slices","artist":"","genre":"","level":1,
        "init_bpm":200,"judge_rank":100,"total":100,"resolution":240,"mode_hint":"beat-7k"}},
        "sound_channels":[{}]}}"#,
        channels.join(",")
    );
    let path = dir.join(format!("slices-{sources}-{continues}.bmson"));
    std::fs::write(&path, text).unwrap();
    path
}

#[derive(Default)]
struct Collect(Vec<ScheduledSound>);

impl AudioScheduler for Collect {
    fn schedule(&mut self, sound: ScheduledSound) {
        self.0.push(sound);
    }
}

/// 本体の予約処理で、譜面どおりの時刻の発音一覧を作る（音量はすべて 1.0）。
fn scheduled(chart: &PlayableChart) -> Vec<ScheduledSound> {
    let clock = AudioClock::stopped(RATE);
    let until = TimeUs(i64::MAX);
    let mut sounds = Collect::default();
    BgmScheduler::default().schedule_until(chart, &clock, until, 1.0, &mut sounds);
    AutoKeysoundScheduler::default().schedule_until(
        chart,
        &[false; bmz_core::lane::LANE_COUNT],
        &clock,
        until,
        1.0,
        &mut sounds,
        &PlayEndSignal::default(),
    );
    sounds.0
}

fn render_peak(loaded: &AudioEngine, mut sounds: Vec<ScheduledSound>) -> f32 {
    let mut engine = loaded.clone_loaded_samples();
    sounds.sort_by_key(|sound| sound.start_frame);
    engine.schedule_all(sounds);
    let mut block = vec![0.0; 1024];
    let mut frame = 0;
    let mut peak = 0.0f32;
    while !engine.is_idle() {
        engine.render_stereo(frame, &mut block);
        peak = block.iter().fold(peak, |peak, v| peak.max(v.abs()));
        frame += 512;
    }
    peak
}

/// キー音だけを打鍵のずれ `±jitter_ms` で動かす。
fn jittered(sounds: &[ScheduledSound], jitter_ms: f64, seed: u64) -> Vec<ScheduledSound> {
    let mut rng = Rng(seed);
    sounds
        .iter()
        .map(|&sound| {
            let mut sound = sound;
            if sound.note_id.is_some() {
                let offset = (rng.unit() * jitter_ms * f64::from(RATE) / 1_000.0) as i64;
                sound.start_frame = sound.start_frame.saturating_add_signed(offset);
            }
            sound
        })
        .collect()
}

/// 譜面どおりの演奏に、空打ちで鳴るキー音を 8 打に 1 回足す。
fn with_empty_presses(sounds: &[ScheduledSound], seed: u64) -> Vec<ScheduledSound> {
    let mut rng = Rng(seed);
    let keys = sounds.iter().filter(|s| s.note_id.is_some()).copied().collect::<Vec<_>>();
    let mut all = sounds.to_vec();
    for key in keys.iter().step_by(8) {
        let mut extra = *key;
        extra.note_id = None;
        extra.start_frame += ((rng.unit() + 1.0) * 0.1 * f64::from(RATE)) as u64;
        all.push(extra);
    }
    all
}

fn measure(label: &str, path: &Path) {
    let imported = bmz_chart::import::import_chart(path, Some(0), false).unwrap().chart;
    let mut conn = Connection::open_in_memory().unwrap();
    configure_connection(&conn).unwrap();
    run_migrations(&mut conn, LIBRARY_MIGRATIONS).unwrap();
    let mut db = LibraryDatabase::from_connection(conn);
    let id = db
        .upsert_chart_import(&ChartImportRecord {
            root_id: None,
            file_path: path,
            file_size: 1,
            modified_at: 1,
            scanned_at: 1,
            chart: &imported,
        })
        .unwrap();
    let loaded = preload_play_session_for_chart_with_callbacks(
        &db,
        id,
        PlaySessionOptions::default(),
        1.0,
        |_| {},
        |_, _| {},
    )
    .unwrap();
    let analysis = db.chart_normalization_analysis_by_chart_id(id).unwrap().unwrap();
    let gain = loaded.chart_normalization_gain;
    let sounds = scheduled(&loaded.chart);
    println!(
        "\n## {label}: regions={} voices={} analysis_peak={:.3} gain={gain:.3} expected={:.3}",
        loaded.audio.samples.region_count(),
        sounds.len(),
        analysis.sample_peak,
        analysis.sample_peak * gain,
    );
    let report = |case: &str, peak: f32| {
        println!(
            "{case}: on={:.3} off={peak:.3} ratio={:.2}",
            peak * gain,
            peak / analysis.sample_peak
        );
    };
    report("chart timing", render_peak(&loaded.audio, sounds.clone()));
    for jitter in [5.0, 20.0, 80.0] {
        // 3 通りのうち最大の peak。
        let worst = (1..=3)
            .map(|seed| render_peak(&loaded.audio, jittered(&sounds, jitter, seed)))
            .fold(0.0, f32::max);
        report(&format!("jitter ±{jitter} ms"), worst);
    }
    report("empty presses", render_peak(&loaded.audio, with_empty_presses(&sounds, 1)));
}

#[test]
#[ignore = "measurement only"]
fn peak_mismatch_measurement() {
    let dir = std::env::temp_dir().join(format!("bmz-peak-mismatch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    measure("drum bms", &drum_bms(&dir));
    measure("bmson continue x4", &sliced_bmson(&dir, 4, true));
    measure("bmson continue x8", &sliced_bmson(&dir, 8, true));
    measure("bmson restart x4", &sliced_bmson(&dir, 4, false));
    measure(
        "bundled sample-playable",
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/songs/sample-playable/sample-playable.bms"),
    );
    std::fs::remove_dir_all(dir).unwrap();
}
