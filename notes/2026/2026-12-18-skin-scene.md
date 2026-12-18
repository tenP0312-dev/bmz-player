# Skin Scene（Arena oraja 互換）の実装と性能

Issue #189（IIDX34 のプレイスキンが崩れる）への対応を、5 段の PR（#193・#197・#200・#202 と本 PR）で行った記録です。
現在の仕様は [skin.md](../../docs/skin.md#skin-scene-v1arena-oraja互換)、対応状況は
[skin-compatibility.md](../../docs/skin-compatibility.md) を参照してください。

## 経緯

| 段階 | 内容 |
|---|---|
| 1（#193） | `image` / `value` / `floatvalue` の timer 関数、`imageset` の `value` 関数 |
| 2（#197） | `scenes` / `.scene.json` の schema・読み込み・検証。失敗した Scene の destination だけを無効にする |
| 3（#200） | メッシュ、`affine2` / `affine3` / `trs`、`colorTrack`、normal / add、時間・instance・depth、root の写し |
| 4（#202） | `focal` カメラと遠近の UV、`clipRectTrack`（scissor と CPU での切り取り）、全 7 種の合成、HSL |
| 5（本 PR） | 性能（確保の削減、ファイルと texture の共有）と仕上げの docs |

## 判断

- 非軸平行のマスクは stencil を使わず、三角形を凸四角形で CPU で切り取る。描画先に stencil を足すと、surface・内部 target・
  screenshot target・offscreen のすべてを作り直す必要があるため。結果は同じ hard mask になる。
- Scene の時計は経過ミリ秒（`SkinDrawState.elapsed_ms`）から作る。Arena oraja はマイクロ秒だが、60 fps 描画では差が出ない。
- 1 つの Scene の評価結果は 1 つの頂点バッファを共有し、item は範囲（`range`）だけを持つ。描画状態（texture・合成・マスク）が
  変わるたびに item が増えても、確保は増えない。
- 同じ `.scene.json` を参照する Scene は 1 回だけ読み込む（実スキンは 100 件ほどの Scene が 40 ファイルほどを共有する）。
  texture の source id はファイルのパスで決め、同じ画像は 1 回だけ読み込んでアップロードする。

## 計測（2026-12-18）

条件: Linux、ソフトウェアの Vulkan（lavapipe）。CPU の時間だけで、GPU の時間は含まない。外部スキンは使っていない。
Scene は `crowded_scene(6000, 20)`（instance 6,000 個、各 20 key の変形と色の track、JSON 9.5 MB）を生成して使った。
再現は `cargo test --release -p bmz-render large_scene_timings -- --ignored --nocapture`。

| 項目 | release | debug |
|---|---|---|
| JSON の parse | 111 ms | 332 ms |
| 検証と正規化 | 70 ms | 215 ms |
| 1 フレームの評価（6,000 instance を全て有効にした最悪の場合） | 2.3 ms | 24.7 ms |

- 確保の回数: 評価 1 回あたり、instance が 60 個でも 6,000 個でも同じ（item の配列の確保だけ）。
  `evaluation_allocations_do_not_grow_with_the_instance_count` が、スレッドごとに数える allocator で確認する。
- 変更前（段階 3・4 の実装）は、描画状態が切り替わるたびに頂点バッファを確保していた。上のテストが、
  交互に切り替わる 6,000 instance で約 11,000 回の確保を検出し、バッファの共有へ直した。

## 未確認・残課題

- 外部スキン（IIDX34）での実機確認と、Arena oraja とのスクリーンショットの比較は、運営者の環境で行う。
- `wrapX` / `wrapY` の `repeat` は未対応。
- 評価の結果（`Vec<SkinRenderItem>`）は、他のスキン部品と同じく Scene ごとに 1 回確保する。
  頂点バッファは前のフレームの plan が解放されてから使い回す（上限 512 個）。
