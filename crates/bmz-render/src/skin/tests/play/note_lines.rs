use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use super::*;

/// custom timer の開始時刻と `draw` の結果を呼び出しのたびに変え、呼び出し順を記録する。
#[derive(Debug, Default)]
struct CountingRuntime(Mutex<Vec<&'static str>>);

impl SkinLuaDrawRuntime for CountingRuntime {
    fn advance_custom_timers(
        &self,
        state: &SkinDrawState,
        _: &[i32],
        _: &BTreeMap<i32, String>,
    ) -> BTreeMap<i32, Option<i64>> {
        assert!(state.lua_custom_timer_us.is_empty(), "the caller's state is passed unchanged");
        let mut calls = self.0.lock().unwrap();
        calls.push("advance");
        // 2本ごとに開始時刻を変え、途中で値が変わる場合と変わらない場合を混ぜる。
        let advances = calls.iter().filter(|call| **call == "advance").count() as i64;
        BTreeMap::from([(10_000, Some(-((advances / 2) * 1_000)))])
    }

    fn evaluate_draw(
        &self,
        _: usize,
        state: &SkinDrawState,
        _: &[i32],
        _: &BTreeMap<i32, String>,
    ) -> bool {
        self.0.lock().unwrap().push("draw");
        state.lua_custom_timer_us.contains_key(&10_000)
    }
}

fn line_skin(runtime: &Arc<CountingRuntime>) -> SkinContext {
    let line = |id: &str| {
        serde_json::json!({
            "id": id, "timer": 10000, "draw": format!("{LUA_DRAW_CALLBACK_PREFIX}0"),
            "dst": [
                {"time": 0, "x": 10, "y": 20, "w": 40, "h": 2},
                {"time": 100, "x": 50}
            ]
        })
    };
    let document: SkinDocument = serde_json::from_value(serde_json::json!({
        "w": 100, "h": 100,
        "image": [{ "id": "line", "src": 1, "x": 0, "y": 0, "w": 10, "h": 1 }],
        "note": {
            "id": "notes",
            "dst": [{ "x": 10, "y": 20, "w": 40, "h": 60 }],
            "group": [line("line")], "bpm": [line("line")],
            "stop": [line("line")], "time": [line("line")]
        }
    }))
    .unwrap();
    let mut skin = SkinContext::from_manifest_and_document(
        default_skin_manifest(),
        document,
        [SkinDocumentTexture {
            source_id: "1".to_string(),
            texture: SkinTextureId(1),
            source_size: SkinImageSize { width: 10.0, height: 1.0 },
        }],
    );
    skin.set_lua_draw_runtime(Some(runtime.clone()));
    skin
}

#[test]
fn shared_line_pass_keeps_per_line_lua_calls_and_output() {
    let state = SkinDrawState { elapsed_ms: 100, ..SkinDrawState::default() };
    let ys = [0.1, 0.3, 0.5, 0.7, 0.9];

    let separate_runtime = Arc::new(CountingRuntime::default());
    let separate_skin = line_skin(&separate_runtime);
    let mut separate = Vec::new();
    for y in ys {
        separate.push(separate_skin.document_bar_line_items(y, LayoutKeyMode::K7, &state));
        separate.push(separate_skin.document_time_line_items(y, LayoutKeyMode::K7, &state));
        separate.push(separate_skin.document_bpm_line_items(y, LayoutKeyMode::K7, &state));
        separate.push(separate_skin.document_stop_line_items(y, LayoutKeyMode::K7, &state));
    }

    let shared_runtime = Arc::new(CountingRuntime::default());
    let shared_skin = line_skin(&shared_runtime);
    let mut pass = shared_skin.note_line_pass(LayoutKeyMode::K7, &state);
    assert!(shared_runtime.0.lock().unwrap().is_empty(), "no lines must not touch Lua");
    let mut shared = Vec::new();
    for y in ys {
        shared.push(pass.bar(y));
        shared.push(pass.time(y));
        shared.push(pass.bpm(y));
        shared.push(pass.stop(y));
    }

    assert_eq!(shared, separate);
    assert_eq!(shared.iter().map(Vec::len).sum::<usize>(), 20);
    let calls = shared_runtime.0.lock().unwrap().clone();
    assert_eq!(calls, *separate_runtime.0.lock().unwrap());
    assert_eq!(calls, ["advance", "draw"].repeat(20));
    // custom timer の新しい値が後の線へ反映される。
    assert_ne!(shared[0], shared[19]);
}
