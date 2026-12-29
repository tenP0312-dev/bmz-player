//! ノンストップミックスの読み込み。
//!
//! セットの各曲をライブラリから読み、`bmz-nonstop` で1本の譜面へ合成し、通常のプレイと同じ
//! `PreloadedPlaySession` → `PreparedPlaySession` の経路へ渡す。
//! 判定プラグインは使わず（主ルールのみ）、通常の `score.db`・IR へは保存しない
//! （`score_save_disabled` を常に立てる）。結果の記録は `bmz_nonstop::record` が受け持つ。

use std::sync::Arc;

use bmz_chart::import::{BmsRandomSource, ImportResult};
use bmz_nonstop::{CompiledMix, Issue, MixPlan};

use super::preload::{
    LegacySource, TransformedPlayChart, build_audio_engine_for_chart_with_progress,
    load_source_chart_import_with_random, prepare_preloaded_play_audio, transform_chart_for_play,
};
use super::*;

/// セットを遊べない理由。
#[derive(Debug)]
pub enum NonstopLoadError {
    /// ライブラリに入っていない曲（`track` は0始まり）。
    MissingChart { track: usize, sha256: String },
    /// 譜面を読めなかった曲。
    ChartLoad { track: usize, message: String },
    /// セットの検査・合成で見つかった問題（エラーと警告）。
    Unplayable(Vec<Issue>),
    /// ミックスでは使えないオプション。
    UnsupportedOptions(Vec<&'static str>),
    /// 音源の読み込みに失敗した。
    Audio(String),
}

impl std::fmt::Display for NonstopLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingChart { track, sha256 } => {
                write!(f, "song {} is not in the library ({sha256})", track + 1)
            }
            Self::ChartLoad { track, message } => {
                write!(f, "song {} could not be loaded: {message}", track + 1)
            }
            Self::Unplayable(issues) => {
                let text: Vec<String> = issues.iter().map(ToString::to_string).collect();
                write!(f, "the set cannot be played: {}", text.join("; "))
            }
            Self::UnsupportedOptions(names) => {
                write!(f, "options not available in a nonstop mix: {}", names.join(", "))
            }
            Self::Audio(message) => write!(f, "audio could not be loaded: {message}"),
        }
    }
}

impl std::error::Error for NonstopLoadError {}

/// 遊んでいるミックス。セッションの設定（`PlaySessionOptions::nonstop`）に載せて、
/// 曲ごとの音量・結果の内訳・記録へ持ち回る。
#[derive(Debug, Clone)]
pub struct NonstopPlay {
    pub plan: Arc<MixPlan>,
    pub compiled: Arc<CompiledMix>,
    /// 書庫の曲の資源。再生が終わるまで持つ（`PreloadedPlaySession::archive_resources` は1つしか持てない）。
    pub archive_resources: Vec<Arc<bmz_song_resource::SongResourceSet>>,
}

/// 遊んでいる（読み込み済みの）ミックスの登録簿。結果を保存する側が、合成した譜面の識別
/// （`MixPlan::identity_hash` と同じ値）から、セットと曲の内訳を引くのに使う。
/// 新しいものから数件だけ持つ。
static REGISTRY: std::sync::Mutex<Vec<Arc<NonstopPlay>>> = std::sync::Mutex::new(Vec::new());
const REGISTRY_LIMIT: usize = 4;

pub(crate) fn register_nonstop_play(play: &Arc<NonstopPlay>) {
    let mut registry = REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    registry.retain(|known| known.compiled.chart.identity != play.compiled.chart.identity);
    registry.push(Arc::clone(play));
    if registry.len() > REGISTRY_LIMIT {
        registry.remove(0);
    }
}

/// 合成した譜面の識別から、遊んだミックスを引く。ミックスでなければ `None`。
pub(crate) fn nonstop_play_for_chart(
    identity: &bmz_core::chart::ChartIdentity,
) -> Option<Arc<NonstopPlay>> {
    let registry = REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    registry.iter().rev().find(|play| &play.compiled.chart.identity == identity).cloned()
}

pub struct LoadedNonstopMix {
    pub preloaded: PreloadedPlaySession,
    pub play: Arc<NonstopPlay>,
}

/// ミックスでは使えないオプションの名前。空なら遊べる。
///
/// 再生速度（FREQ）・鍵盤数の変換・練習・対戦・リプレイは、セット全体の時間軸と音量の
/// つなぎを崩すので使わない。配置オプション（RANDOM など）はセット全体にかかる。
pub fn nonstop_option_problems(options: &PlaySessionOptions) -> Vec<&'static str> {
    let mut problems = Vec::new();
    if options.playback_rate_percent != 100 || options.freq_semitones != 0 {
        problems.push("FREQ");
    }
    if options.key_mode_conversion != KeyModeConversionConfig::Off {
        problems.push("KEY MODE CONVERSION");
    }
    if options.session_mode != SessionMode::Normal {
        problems.push("PRACTICE / BATTLE");
    }
    if options.replay_player.is_some() || options.battle_opponent.is_some() {
        problems.push("REPLAY / BATTLE OPPONENT");
    }
    problems
}

fn parse_sha256(text: &str) -> Option<[u8; 32]> {
    crate::storage::common::hex_to_hash::<32>(text).ok()
}

/// セットを読み込み、合成して、音源まで準備する。
pub fn load_nonstop_mix(
    library_db: &LibraryDatabase,
    plan: &MixPlan,
    options: &PlaySessionOptions,
    on_progress: impl FnMut(usize, usize),
    cancelled: impl Fn() -> bool + Sync,
) -> Result<LoadedNonstopMix, NonstopLoadError> {
    let problems = nonstop_option_problems(options);
    if !problems.is_empty() {
        return Err(NonstopLoadError::UnsupportedOptions(problems));
    }
    let mut options = options.clone();
    options.judge_plugin = None;
    options.compare_rules = false;
    options.score_save_disabled = true;
    options.read_archive_assets = true;

    let mut charts = Vec::with_capacity(plan.tracks.len());
    let mut archive_resources = Vec::new();
    for (track, entry) in plan.tracks.iter().enumerate() {
        let missing = || NonstopLoadError::MissingChart { track, sha256: entry.sha256.clone() };
        let sha256 = parse_sha256(&entry.sha256).ok_or_else(missing)?;
        let chart_id = library_db
            .chart_id_by_sha256(sha256)
            .map_err(|e| NonstopLoadError::ChartLoad { track, message: e.to_string() })?
            .ok_or_else(missing)?;
        let random = match &entry.random {
            Some(choices) => {
                BmsRandomSource::Choices { random: choices.clone(), switches: Vec::new() }
            }
            None => BmsRandomSource::Seed(options.bms_random_seed),
        };
        let loaded = load_source_chart_import_with_random(
            library_db, chart_id, random, &options, true, None,
        )
        .map_err(|e| NonstopLoadError::ChartLoad { track, message: format!("{e:#}") })?;
        archive_resources.extend(loaded.archive_resources);
        charts.push(loaded.import.chart);
    }

    let compiled =
        Arc::new(bmz_nonstop::compile(plan, &charts).map_err(NonstopLoadError::Unplayable)?);
    // 時間軸をずらさないよう、開始の余白は足さない（セット側が助走を持つ）。
    let TransformedPlayChart {
        chart,
        source_ln_profile,
        applied_arrange,
        score_key,
        assist_runtime,
        ..
    } = transform_chart_for_play(
        ImportResult {
            chart: compiled.chart.clone(),
            warnings: Vec::new(),
            bms_random_choices: Vec::new(),
            bms_switch_choices: Vec::new(),
            lr2_random_state: None,
        },
        &options,
        false,
        LegacySource::NotLegacy,
    );

    let (mut audio, sample_report) = build_audio_engine_for_chart_with_progress(
        &chart,
        options.sample_rate,
        on_progress,
        cancelled,
    )
    .map_err(|e| NonstopLoadError::Audio(format!("{e:#}")))?;
    audio.set_mix_tracks(compiled.sound_ranges());

    let skin_attempt = bmz_render::snapshot::SkinAttemptState {
        has_bga: Some(chart.metadata.has_bga),
        ..bmz_render::snapshot::SkinAttemptState::resolved(chart.metadata.key_modes)
    };
    let chart_length_ms = u64::try_from(compiled.layout.total_ms()).unwrap_or_default();
    let chart = Arc::new(chart);
    let mut preloaded = PreloadedPlaySession {
        render_snapshot_cache: crate::screens::play_snapshot::PlayRenderSnapshotCache::from_chart(
            &chart,
        ),
        chart,
        skin_attempt,
        source_ln_profile,
        chart_length_ms,
        audio,
        sample_report,
        // 曲ごとの音量の解析は使わない（曲の音量は `gain_db` と `#VOLWAV` で決める）
        chart_normalization_gain: 1.0,
        applied_arrange,
        score_key,
        assist_runtime,
        score_save_disabled: true,
        opponent_chart: None,
        archive_resources: archive_resources.first().cloned(),
        // ノンストップミックスは IR に送らない。
        ir_source: None,
    };
    prepare_preloaded_play_audio(&mut preloaded, &options, || false)
        .map_err(|e| NonstopLoadError::Audio(format!("{e:#}")))?;
    let play = Arc::new(NonstopPlay { plan: Arc::new(plan.clone()), compiled, archive_resources });
    register_nonstop_play(&play);
    Ok(LoadedNonstopMix { preloaded, play })
}

/// 読み込んだミックスから、遊べるセッションを作る。曲ごとの音量のつなぎも付く
/// （`build_game_session` が `options.nonstop` から付ける）。
pub fn build_nonstop_play_session(
    loaded: LoadedNonstopMix,
    profile: &ProfileConfig,
    mut options: PlaySessionOptions,
    input_backend: Box<dyn InputBackend>,
) -> PreparedPlaySession {
    options.judge_plugin = None;
    options.compare_rules = false;
    options.score_save_disabled = true;
    options.nonstop = Some(loaded.play);
    let mut prepared = build_prepared_play_session_from_preloaded(
        loaded.preloaded,
        profile,
        options,
        input_backend,
    );
    prepared.score_save_disabled = true;
    prepared
}

/// 終わったプレイから、ノンストップミックス専用の記録を作る。
///
/// 曲ごとの内訳は、点数に数えた判定を、そのノーツの時刻で鍵盤を持っていた曲へ振り分けて数える。
/// 通常の `score.db`・IR には何も書かない（保存は `bmz_nonstop::record::append_record` が行う）。
pub fn nonstop_record(
    plan: &MixPlan,
    compiled: &CompiledMix,
    result: &bmz_gameplay::result::PlayResult,
    chart: &PlayableChart,
    judgements: &std::collections::HashMap<NoteId, bmz_gameplay::session::ResultJudgementDetail>,
    played_at: i64,
    options: &str,
) -> bmz_nonstop::MixRecord {
    let note_times: std::collections::HashMap<NoteId, i64> = chart
        .lane_notes
        .iter()
        .flatten()
        .map(|note| (note.id, note.time.0.div_euclid(1000)))
        .collect();
    let tracks = bmz_nonstop::tally_by_track(
        &compiled.layout,
        judgements
            .iter()
            .filter_map(|(id, detail)| note_times.get(id).map(|time| (*time, detail.judge))),
    );
    let mut total = bmz_nonstop::sum_tallies(&tracks);
    total.max_combo = result.score.max_combo;
    bmz_nonstop::MixRecord {
        format_version: bmz_nonstop::record::RECORD_FORMAT_VERSION,
        identity: compiled.identity.clone(),
        set_id: plan.id.clone(),
        set_name: plan.name.clone(),
        played_at,
        ex_score: result.score.ex_score(),
        max_ex_score: result.total_notes * 2,
        max_combo: result.score.max_combo,
        clear: result.clear_type.as_str().to_string(),
        clear_rank: result.clear_type as u8,
        gauge: result.gauge_type.as_str().to_string(),
        gauge_value: result.gauge_value,
        options: options.to_string(),
        total,
        tracks,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use bmz_audio::clock::AudioClock;
    use bmz_audio::queue::{AudioScheduler, ScheduledSound};
    use bmz_chart::import::{BmsRandomSource, import_bms_chart_with_random_source};
    use bmz_core::lane::KeyMode;
    use bmz_gameplay::input::backend::NullInputBackend;
    use bmz_gameplay::session::{PlayState, advance_offline_session_frame};
    use bmz_nonstop::{MixTrack, TransitionType, tally_by_track};

    use super::*;
    use crate::storage::library_db::ChartImportRecord;

    fn open_library(dir: &std::path::Path) -> LibraryDatabase {
        let mut db = LibraryDatabase::open(&dir.join("library.db")).unwrap();
        crate::storage::migration::run_migrations(
            db.conn_mut(),
            crate::storage::migration::LIBRARY_MIGRATIONS,
        )
        .unwrap();
        db
    }

    #[derive(Default)]
    struct Recorder {
        sounds: Vec<ScheduledSound>,
        gains: Vec<(usize, f32)>,
    }

    impl AudioScheduler for Recorder {
        fn schedule(&mut self, sound: ScheduledSound) {
            self.sounds.push(sound);
        }

        fn set_track_gain(&mut self, track: usize, gain: f32) {
            self.gains.push((track, gain));
        }
    }

    /// 120 BPM で 4 小節（8 秒）。`lanes` の鍵盤に 1 小節あたり 2 ノーツずつ置く。
    fn song(title: &str, bpm: u32, lanes: [&str; 2]) -> String {
        let mut text = format!("#PLAYER 1\n#TITLE {title}\n#BPM {bpm}\n#RANK 2\n#WAV01 key.wav\n");
        // 7鍵として読まれるよう、6・7鍵のチャンネルも使う
        text.push_str("#00018:01000000\n#00019:00000100\n");
        for measure in 0..4 {
            for lane in lanes {
                text.push_str(&format!("#{measure:03}{lane}:01000100\n"));
            }
        }
        text
    }

    #[test]
    fn a_nonstop_mix_plays_through_with_the_set_wide_result_and_track_gains() {
        let dir = tempfile::tempdir().unwrap();
        let wav = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/songs/sample-playable/key.wav");
        let mut db = open_library(dir.path());
        let mut shas = Vec::new();
        for (name, bpm, lanes) in
            [("a", 120, ["11", "12"]), ("b", 150, ["13", "14"]), ("c", 100, ["15", "11"])]
        {
            let folder = dir.path().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::copy(&wav, folder.join("key.wav")).unwrap();
            let bms = song(name, bpm, lanes);
            let path = folder.join(format!("{name}.bms"));
            std::fs::write(&path, &bms).unwrap();
            let imported = import_bms_chart_with_random_source(
                &path,
                BmsRandomSource::Choices { random: vec![], switches: vec![] },
                true,
            )
            .unwrap();
            db.upsert_chart_import(&ChartImportRecord {
                root_id: None,
                file_path: &path,
                file_size: bms.len() as u64,
                modified_at: 1,
                scanned_at: 1,
                chart: &imported.chart,
            })
            .unwrap();
            shas.push(
                imported
                    .chart
                    .identity
                    .file_sha256
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>(),
            );
        }

        let mut plan = MixPlan::new("headless", KeyMode::K7);
        for sha in &shas {
            let mut track = MixTrack::new(sha.clone());
            track.out_ms = Some(6_000);
            plan.tracks.push(track);
        }
        plan.normalize_transitions();
        plan.transitions[0].overlap_ms = 2_000;
        plan.transitions[0].handoff_ms = 1_000;
        plan.transitions[1].kind = TransitionType::Cut;

        let options =
            PlaySessionOptions { autoplay: true, sample_rate: 48_000, ..Default::default() };
        let loaded = load_nonstop_mix(&db, &plan, &options, |_, _| {}, || false).unwrap();
        assert!(loaded.preloaded.score_save_disabled);
        assert!(loaded.play.compiled.warnings.is_empty());
        let profile = ProfileConfig::new_default("default", "Default", 1);
        let compiled = loaded.play.compiled.clone();
        let mut prepared =
            build_nonstop_play_session(loaded, &profile, options, Box::new(NullInputBackend));
        let prepared_arrange = prepared.applied_arrange.clone();
        let prepared_ln_profile = prepared.source_ln_profile;
        let prepared_score_key = prepared.score_key;
        assert!(prepared.session.mix_gains.is_some());
        assert!(prepared.score_save_disabled);
        let total_notes = prepared.session.scored_total_notes;
        assert_eq!(total_notes, compiled.chart.total_notes);

        let session = &mut prepared.session;
        session.audio_clock =
            AudioClock::with_position(48_000, 0, -1_000_000, Arc::new(AtomicU64::new(0)), true);
        let mut audio = Recorder::default();
        let mut judged = Vec::new();
        let mut frame = 0_u64;
        loop {
            session.audio_clock.current_frame.store(frame, Ordering::Relaxed);
            let result = advance_offline_session_frame(session, &mut audio);
            for judgement in &result.judgements {
                judged.push(judgement.clone());
            }
            if matches!(result.state, PlayState::Finished | PlayState::Failed) {
                assert_eq!(result.state, PlayState::Finished);
                break;
            }
            frame += 480;
            assert!(frame < 48_000 * 60, "the play never finished");
        }

        // オートなので、点数に数えるノーツは全て PGREAT
        let scored: Vec<_> = judged.iter().filter(|j| j.affects_score).collect();
        assert_eq!(scored.len() as u32, total_notes);
        assert!(scored.iter().all(|j| j.judge == bmz_core::judge::Judge::PGreat));

        // 曲ごとの内訳は、鍵盤を持っていた曲の分母に一致する
        let tallies = tally_by_track(
            &compiled.layout,
            scored.iter().map(|j| (j.time.0.div_euclid(1000), j.judge)),
        );
        assert_eq!(tallies.len(), 3);
        assert_eq!(tallies.iter().map(|t| t.notes).sum::<u32>(), total_notes);
        assert!(tallies.iter().all(|t| t.notes > 0 && t.poor == 0));

        // 結果の確定（アプリが使う経路）: 専用の記録だけが書かれ、score.db には何も入らない
        let profile_root = dir.path().join("profile");
        let profile_paths = crate::paths::ProfilePaths {
            root_dir: profile_root.clone(),
            profile_toml: profile_root.join("profile.toml"),
            collection_db: profile_root.join("collection.db"),
            score_db: profile_root.join("score.db"),
            network_db: profile_root.join("network.db"),
            replay_dir: profile_root.join("replay"),
        };
        std::fs::create_dir_all(&profile_root).unwrap();
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::storage::common::configure_connection(&conn).unwrap();
        crate::storage::migration::run_migrations(
            &mut conn,
            crate::storage::migration::SCORE_MIGRATIONS,
        )
        .unwrap();
        let mut score_db = crate::storage::score_db::ScoreDatabase::from_connection(conn);
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::storage::common::configure_connection(&conn).unwrap();
        crate::storage::migration::run_migrations(
            &mut conn,
            crate::storage::migration::NETWORK_MIGRATIONS,
        )
        .unwrap();
        let mut network_db = crate::storage::network_db::NetworkDatabase::from_connection(conn);
        let replay_config = crate::config::profile_config::ReplayConfig {
            auto_save: true,
            slot_rules: crate::config::profile_config::default_slot_rules(),
        };
        let finish = |played_at, score_db: &mut _, network_db: &mut _| {
            crate::screens::play_finish::finish_session_result(
                score_db,
                network_db,
                crate::screens::play_finish::FinishSessionResultRequest {
                    ir_privacy: None,
                    profile_paths: &profile_paths,
                    replay_config: &replay_config,
                    ir_config: &Default::default(),
                    session: &*session,
                    played_at,
                    applied_arrange: &prepared_arrange,
                    source_ln_profile: prepared_ln_profile,
                    chart_length_ms: None,
                    play_duration_ms: None,
                    target_ex_score: None,
                    score_key: prepared_score_key,
                    // ミックスは通常の保存を止めて遊ぶ
                    practice_mode: true,
                    finish_mode: crate::screens::play_finish::FinishResultMode::Normal,
                },
            )
            .unwrap()
        };
        let finished = finish(1_700_000_000, &mut score_db, &mut network_db);
        assert_eq!(score_db.recent_history(10, 0).unwrap().len(), 0, "nothing in score.db");
        let nonstop = finished.nonstop.as_ref().expect("a nonstop result carries the breakdown");
        let record = &nonstop.record;
        assert_eq!(record.identity, plan.identity_hash());
        assert_eq!(record.max_ex_score, total_notes * 2);
        assert_eq!(record.tracks.len(), 3);
        assert_eq!(record.tracks.iter().map(|t| t.notes).sum::<u32>(), total_notes);
        assert_eq!(record.total.notes, total_notes);
        assert_eq!(nonstop.track_titles.len(), 3);
        // オートの通し再生は記録を保存しない（結果の表示だけ）
        assert!(!nonstop.saved);
        assert!(
            bmz_nonstop::record::read_records(
                &profile_paths.nonstop_mix_records_dir(),
                &record.identity
            )
            .unwrap()
            .records
            .is_empty()
        );

        // 手動のプレイとして作った記録は追記でき、読み戻せる。次の結果には自己ベストとして載る
        let result_for_save = bmz_gameplay::result::PlayResult::from_states_with_total_notes(
            &session.chart,
            &session.score,
            &session.gauge,
            session.scored_total_notes,
            session.state,
            false,
            session.rule_mode,
        );
        let manual = nonstop_record(
            &plan,
            &compiled,
            &result_for_save,
            &session.chart,
            &session.result_judgements,
            1_700_000_000_000,
            "",
        );
        assert_eq!(manual.ex_score, manual.max_ex_score, "all PGREAT");
        assert!(manual.clear_rank > 1, "{}", manual.clear);
        let records = profile_paths.nonstop_mix_records_dir();
        bmz_nonstop::record::append_record(&records, &manual).unwrap();
        let loaded = bmz_nonstop::record::read_records(&records, &manual.identity).unwrap();
        assert_eq!(loaded.records, vec![manual.clone()]);
        let again = finish(1_700_000_100, &mut score_db, &mut network_db);
        assert_eq!(again.nonstop.unwrap().previous_best.as_ref(), Some(&manual));

        // 曲ごとの音量: 最初は1曲目だけ鳴り、最後は3曲目だけ鳴る
        let first: Vec<_> = audio.gains.iter().take(3).copied().collect();
        // 3曲目はカットでつなぐので、鳴り出す前から 1.0（鳴らす音がまだ無いので聞こえない）
        assert_eq!(first, vec![(0, 1.0), (1, 0.0), (2, 1.0)]);
        let last = |track| audio.gains.iter().rev().find(|(t, _)| *t == track).unwrap().1;
        assert_eq!((last(0), last(1), last(2)), (0.0, 0.0, 1.0));
        // 背景音にした音も含め、曲の音は全て範囲内の SoundId
        assert!(!audio.sounds.is_empty());
        assert!(audio.sounds.iter().all(|s| compiled.track_of_sound(s.sound_id).is_some()));
    }

    #[test]
    fn unsupported_options_and_missing_songs_are_reported_as_reasons() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_library(dir.path());
        let mut plan = MixPlan::new("x", KeyMode::K7);
        plan.tracks.push(MixTrack::new("ab".repeat(32)));

        let missing =
            load_nonstop_mix(&db, &plan, &PlaySessionOptions::default(), |_, _| {}, || false);
        assert!(matches!(missing, Err(NonstopLoadError::MissingChart { track: 0, .. })));

        let options = PlaySessionOptions { playback_rate_percent: 150, ..Default::default() };
        let blocked = load_nonstop_mix(&db, &plan, &options, |_, _| {}, || false);
        assert!(
            matches!(blocked, Err(NonstopLoadError::UnsupportedOptions(names)) if names == ["FREQ"])
        );
        assert!(nonstop_option_problems(&PlaySessionOptions::default()).is_empty());
    }
}
