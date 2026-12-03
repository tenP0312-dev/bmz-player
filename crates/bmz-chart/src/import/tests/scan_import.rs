//! `import_chart_bytes_for_scan` skips bms-rs's playing check. It must change nothing but
//! the `Playing*` warnings.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::*;

fn playing_warning(warning: &ImportWarning) -> bool {
    matches!(warning, ImportWarning::ParserDiagnostic { code, .. } if code.starts_with("Playing"))
}

/// Import as a scan and as a play do, and compare everything but `Playing*` warnings.
/// Returns the `Playing*` warnings only the checked import reported.
fn compare(path: &Path, bytes: &[u8]) -> Vec<ImportWarning> {
    let normal = import_chart_bytes_with_encoding(
        path,
        bytes,
        BmsRandomSource::Seed(Some(7)),
        AssetLookup::Declared,
        None,
    );
    let scan = import_chart_bytes_for_scan(
        path,
        bytes,
        BmsRandomSource::Seed(Some(7)),
        AssetLookup::Declared,
        None,
    );
    let (normal, scan) = match (normal, scan) {
        (Ok(normal), Ok(scan)) => (normal, scan),
        (Err(normal), Err(scan)) => {
            assert_eq!(format!("{normal:?}"), format!("{scan:?}"), "{}", path.display());
            return Vec::new();
        }
        (normal, scan) => {
            panic!("{}: normal ok={} scan ok={}", path.display(), normal.is_ok(), scan.is_ok())
        }
    };
    // The whole chart: notes, timing, hashes, metadata, analysis inputs. The one HashMap
    // prints in a random order, so compare it sorted and the rest as text.
    let sorted = |chart: &PlayableChart| {
        chart.bga_asset_by_bmp_key.iter().map(|(key, id)| (*key, *id)).collect::<BTreeMap<_, _>>()
    };
    assert_eq!(sorted(&normal.chart), sorted(&scan.chart), "{}", path.display());
    let text = |mut chart: PlayableChart| {
        chart.bga_asset_by_bmp_key.clear();
        format!("{chart:?}")
    };
    assert!(text(normal.chart) == text(scan.chart), "{}: charts differ", path.display());
    assert_eq!(normal.bms_random_choices, scan.bms_random_choices);
    assert_eq!(normal.bms_switch_choices, scan.bms_switch_choices);
    assert_eq!(normal.lr2_random_state.is_some(), scan.lr2_random_state.is_some());
    let kept = |warnings: &[ImportWarning]| -> Vec<String> {
        warnings.iter().filter(|w| !playing_warning(w)).map(|w| format!("{w:?}")).collect()
    };
    assert_eq!(kept(&normal.warnings), kept(&scan.warnings), "{}", path.display());
    assert!(!scan.warnings.iter().any(playing_warning), "{}", path.display());
    normal.warnings.into_iter().filter(playing_warning).collect()
}

fn bundled_charts() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ["bms", "bme", "bml", "pms", "bmson"].contains(&ext))
            {
                out.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut out = Vec::new();
    walk(&root.join("data/songs"), &mut out);
    walk(&root.join("docs/examples"), &mut out);
    out.sort();
    out
}

#[test]
fn bundled_charts_import_identically_without_the_playing_check() {
    let charts = bundled_charts();
    assert!(charts.len() >= 3, "bundled charts missing: {charts:?}");
    for path in charts {
        compare(&path, &std::fs::read(&path).unwrap());
    }
}

#[test]
fn generated_charts_import_identically_without_the_playing_check() {
    let notes = "#00111:01010101\n#00211:0101\n";
    let cases: &[(&str, String)] = &[
        ("valid", format!("#TITLE ok\n#BPM 150\n#TOTAL 300\n#WAV01 a.wav\n{notes}")),
        ("no total", format!("#TITLE t\n#BPM 150\n#WAV01 a.wav\n{notes}")),
        ("no bpm", format!("#TITLE b\n#TOTAL 200\n#WAV01 a.wav\n{notes}")),
        ("no notes", "#TITLE n\n#BPM 120\n#TOTAL 200\n#WAV01 a.wav\n".to_string()),
        ("invalid bpm", format!("#TITLE x\n#BPM 120\n#BPM01 0\n#WAV01 a.wav\n#00108:01\n{notes}")),
        (
            "negative bpm",
            format!("#TITLE x\n#BPM 120\n#BPM01 -90\n#WAV01 a.wav\n#00108:01\n{notes}"),
        ),
        (
            "invalid stop",
            format!("#TITLE s\n#BPM 120\n#STOP01 -5\n#WAV01 a.wav\n#00109:01\n{notes}"),
        ),
        (
            "ln and lnobj",
            "#TITLE ln\n#BPM 140\n#TOTAL 250\n#LNOBJ 02\n#WAV01 a.wav\n#WAV02 b.wav\n\
             #00111:01000200\n#00251:0A000A00\n#00211:0100\n"
                .to_string(),
        ),
        (
            "random",
            "#TITLE r\n#BPM 140\n#WAV01 a.wav\n#RANDOM 2\n#IF 1\n#00111:01\n#ENDIF\n\
             #IF 2\n#00112:01\n#ENDIF\n"
                .to_string(),
        ),
        ("section length zero", format!("#TITLE z\n#BPM 120\n#WAV01 a.wav\n#00102:0\n{notes}")),
        ("garbage", "#TITLE\n#BPM abc\n#0011:zz\n#WAVZZ\n".to_string()),
        ("empty", String::new()),
    ];
    let mut checked_only = 0;
    for (name, text) in cases {
        let path = PathBuf::from(format!("{}.bms", name.replace(' ', "_")));
        checked_only += compare(&path, text.as_bytes()).len();
    }
    // The comparison is meaningful: the playing check really reports things the scan skips.
    assert!(checked_only > 0, "no case produced a Playing* warning");
}
