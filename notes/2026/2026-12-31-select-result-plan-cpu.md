# 選曲・決定・リザルトの snapshot と描画計画（CPU）の計測

実施日: 2026-12-31。基準 commit: `ddf6397`。作業ブランチ: `claude/select-render-cpu`。

## 条件

- GPU のないクラウド VM（Intel Xeon 2.10GHz、4 vCPU）、rustc 1.100.1、release build。
- `crates/bmz-player/src/app/scene_cpu_probe.rs`（ignored test）。Xvfb 上で `WinitApp` を作り、
  `scene_snapshot` + overlay（snapshot）と `Renderer::prepare_scene`（plan）を別々に測る。
- 合成ライブラリは一時フォルダの profile に、選曲一覧 100,000 曲（`select_items`）。描画時刻はフレーム番号で固定。
- スキンは `data/skins/default` と `data/skins/Tsubaki`。warmup 300 + 計測 3000 フレーム。
- `taskset -c 2` で、比較する 2 つのバイナリを交互に各 10 回実行した中央値。

GPU・present・frame loop の他の処理は含まないので、実機の FPS は分からない。
VM の揺れが大きく、同じバイナリの Tsubaki 選曲でも p50 が 500〜860µs の幅で動いた。

## 変更前（p50 / p95、µs）

| 画面 | 標準 snapshot | 標準 plan | Tsubaki snapshot | Tsubaki plan |
|---|---:|---:|---:|---:|
| 選曲（静止） | 19 / 25 | 108 / 129 | 35 / 53 | 808 / 1289 |
| 選曲（カーソル移動） | 22 / 61 | 113 / 164 | 35 / 69 | 580 / 891 |
| 決定 | 4 / 4 | 10 / 11 | 4 / 5 | 268 / 304 |
| リザルト | 2 / 3 | 23 / 29 | 4 / 4 | 305 / 360 |
| リザルト（パネル2） | 2 / 3 | 23 / 29 | 4 / 5 | 305 / 363 |

snapshot 作成はどの画面も小さい。曲数 1,000 と 100,000 の Tsubaki 選曲の snapshot は
どちらも p50 約 33〜35µs で、曲数の影響は見えなかった。

## 内訳（perf、Tsubaki）

- 選曲: 1589 instance の Skin Scene が中心。`Batcher::draw` と、頂点バッファをプールへ
  `extend_from_slice` する複製（全サンプルの約 13%、約 1.36 万頂点 = 約 0.9MB / フレーム）が目立った。
- 決定: Lua の draw 条件の callback が約 2/3。
- リザルト: Lua の custom timer と number の callback が約 6 割。

Lua の callback は stateful なので省いていない。

## 入れた変更

`scene_eval.rs` の `pooled_vertices` は、1024 頂点以上なら解放済みバッファと中身を入れ替え、複製しない。
小さい Scene は従来どおり複製し、大きな容量がプール全体へ広がらないようにする。
プレイ画面の Scene も同じ経路を通る。

Tsubaki 選曲（静止）の plan p50 / p95（µs）:

| 回 | 変更前 | 変更後 |
|---|---:|---:|
| 入れ替えの試作（各10回） | 620 / 1134 | 524 / 828 |
| 最終版・全画面の回（各10回） | 808 / 1289 | 720 / 1050 |
| 最終版・選曲静止だけ（各20回） | 617 / 1035 | 557 / 945 |

他の画面は差が揺れの範囲だった。

## 出力の一致

- 標準スキンの全画面と Tsubaki の決定・リザルトは、固定時刻 600+300 フレームの描画計画のハッシュが
  変更前後（最終版）で一致した（`BMZ_SCENE_PROBE_HASH=1`）。
- Tsubaki の選曲は、変更前のバイナリ同士でもハッシュが一致しない（実行ごとに Scene の内容が変わる。
  原因は未特定）。代わりに単体テスト `reused_vertex_buffers_match_fresh_evaluation` で、
  直前の item を保持しながら使い回した結果が、新しく評価した結果と一致することを確認する。

## 見送ったもの

| 案 | 理由 |
|---|---|
| Scene 再利用の上限（512 instance）を上げる | 選曲の大きい Scene は固定時刻の計測で毎フレーム出力が変わり、効果がない |
| 頂点出力を `extend` にまとめる | p50 で約 3%。揺れの範囲 |
| `lua_main_state_text_values` の遅延・再利用 | 決定・リザルトで約 7〜9µs（約 3%） |
| Result の judgegraph の bucket hash を覚える | 約 4%。play 側の revision と key の名前空間を分ける必要がある |
| Lua の命令数 hook（`luaG_traceexec`） | 実行上限の安全機構なので変えない |

## 未確認

- 実機（GPU あり）での FPS と見た目。
- 標準と Tsubaki 以外のスキン、設定フォルダ・難易度表フォルダ内の選曲、コースリザルト。
