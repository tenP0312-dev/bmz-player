//! `bmzReadyFirstNotes` / `#BMZ_READY_FIRST_NOTES` through the real play skin loaders.
use super::*;

fn decode_mark(path: &Path, options: &[(&str, &str)]) -> bool {
    let options =
        options.iter().map(|&(name, item)| (name.to_string(), item.to_string())).collect();
    decode_beatoraja_skin_with_options_and_runtime_state_and_caches(
        path,
        SkinKind::Play,
        &options,
        &BTreeMap::new(),
        &LuaLoadRuntimeState::default(),
        None,
        None,
        None,
        None,
        None,
    )
    .unwrap()
    .document
    .bmz_ready_first_notes
}

fn skin_file(root: &Path, name: &str, body: &str) -> PathBuf {
    let path = root.join(name);
    fs::write(&path, body).unwrap();
    path
}

#[test]
fn json_play_skin_is_unsupported_unless_it_declares_the_mark() {
    let root = tempfile::tempdir().unwrap();
    for (name, body, expected) in [
        ("plain.json", r#"{"type":0,"w":320,"h":180}"#, false),
        ("off.json", r#"{"type":0,"w":320,"h":180,"bmzReadyFirstNotes":false}"#, false),
        ("on.json", r#"{"type":0,"w":320,"h":180,"bmzReadyFirstNotes":true}"#, true),
    ] {
        assert_eq!(decode_mark(&skin_file(root.path(), name, body), &[]), expected, "{name}");
    }
}

#[test]
fn lua_play_skin_switches_the_mark_with_a_skin_option() {
    let root = tempfile::tempdir().unwrap();
    let path = skin_file(
        root.path(),
        "play.lua",
        r#"
            local skin = {type=0,w=320,h=180,
                property={{name="Ready notes",item={{name="Show",op=920},{name="Hide",op=921}}}},
            }
            if skin_config then
                skin.bmzReadyFirstNotes = skin_config.option["Ready notes"] == 920
            end
            return skin
        "#,
    );
    assert!(decode_mark(&path, &[]));
    assert!(decode_mark(&path, &[("Ready notes", "Show")]));
    assert!(!decode_mark(&path, &[("Ready notes", "Hide")]));
}

#[test]
fn lr2_play_skin_declares_the_mark_inside_if_blocks() {
    let root = tempfile::tempdir().unwrap();
    let header = "#INFORMATION,0,Ready,BMZ\n#RESOLUTION,0\n";
    let plain = skin_file(root.path(), "plain.lr2skin", header);
    assert!(!decode_mark(&plain, &[]));
    let on = skin_file(root.path(), "on.lr2skin", &format!("{header}#BMZ_READY_FIRST_NOTES,1\n"));
    assert!(decode_mark(&on, &[]));
    let off = skin_file(root.path(), "off.lr2skin", &format!("{header}#BMZ_READY_FIRST_NOTES,0\n"));
    assert!(!decode_mark(&off, &[]));
    let optional = skin_file(
        root.path(),
        "optional.lr2skin",
        &format!(
            "{header}#CUSTOMOPTION,Ready notes,900,Show,Hide\n\
             #IF,900\n#BMZ_READY_FIRST_NOTES,1\n#ENDIF\n"
        ),
    );
    assert!(decode_mark(&optional, &[]));
    assert!(decode_mark(&optional, &[("Ready notes", "Show")]));
    assert!(!decode_mark(&optional, &[("Ready notes", "Hide")]));
}

#[test]
fn every_bundled_play_skin_declares_the_mark() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/skins/default");
    let mut checked = 0;
    for entry in fs::read_dir(&root).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let is_play =
            name.ends_with(".json") && (name.starts_with("play") || name.starts_with("battle"));
        if is_play {
            assert!(decode_mark(&path, &[]), "{name}");
            checked += 1;
        }
    }
    assert_eq!(checked, 11);
}
