# Mac での FPS 低下・VSync の遅延・譜面速度のむら（Issue #225 段階1）

Issue #225 の段階1（調査と提案）の記録です。**コードの修正は含みません。**
調査日は 2026-12-20、対象は fork main の `71d9145` です。Linux の開発環境で読めるコードと、
wgpu-hal 29.0.3（Cargo.lock の版）のソースから分かる範囲を書き、Mac 実機でしか分からない点は
「運営者に頼む計測」にまとめました。関連仕様は [frame-pacing.md](../../docs/frame-pacing.md)、
[gameplay-runtime.md](../../docs/gameplay-runtime.md)、関連調査は [スキャン中の重さ（#219）](2026-12-20-scan-stall.md) です。

## 結論

1. **wgpu の Metal バックエンドが選べる present mode は Fifo と Immediate だけ**です（`wgpu-hal-29.0.3/src/metal/adapter.rs:417`、
   `surface.rs:74`）。Mailbox / FifoRelaxed は無く、設定の「FastVsync」「AdaptiveVsync」は Mac では黙って Fifo になります
   （`bmz-render/src/renderer/surface.rs:13-41`）。Metal 側の設定は `displaySyncEnabled`（Fifo=true / Immediate=false）と
   `maximumDrawableCount = desired_maximum_frame_latency + 1` の 2 つだけで、`allowsNextDrawableTimeout=false`
   （`nextDrawable` は空きが出るまで無期限に待つ）です。つまり設定で選べる範囲は狭く、「VSync ON は遅い、OFF は不安定」の
   二択になりやすい構造です。
2. **画面の譜面位置は「描画の組み立て前に 1 回読んだ音声時計」で決まり、表示される時刻までの遅れは補正されません。**
   時刻は `GameplayRuntime::poll()` の `session.audio_clock.now()`（`gameplay_runtime.rs:312`）で読み、
   その後にシーン構築・文字 atlas 転送・`get_current_texture`（`bmz-render/.../gpu/render.rs:176`）・submit・present が続きます。
   Fifo では `nextDrawable` で最大 1 vblank 待ち、さらに drawable の数だけ表示が遅れます。この遅れは音声に対して**一定量の
   映像遅れ**として見え、`visual_offset_us`（ユーザー設定）以外に補正がありません。
   Fifo の「使えないほど遅延する」は、この映像遅れ（モデルでは平均 25〜40ms）と、`nextDrawable` の待ちで window thread が
   止まることの合算が最有力です。**どちらも Mac では未計測です。**
3. **Immediate のちらつき・速度むらは、コードを読んだだけでは原因を 1 つに絞れません。** 候補は（a）表示側が 60Hz なのに
   描画を 240FPS で出し、compositor が各 vblank でどの描画フレームを拾うかによって、表示された時刻の刻みが 4.2ms の倍数で
   ぶれる、（b）Immediate では `displaySyncEnabled=false` のため tearing が出る、（c）窓のサイズ再設定の連発
   （下記）が重なる、の 3 つです。モデルでは（a）だけで 1 フレームあたりの表示時刻の刻みの標準偏差が約 1.7ms になりましたが、
   モデルの前提（描画の位相が vblank に対して一様乱数）の影響が大きく、実機の値ではありません。
4. **wgpu のままで直せる余地が大きく、載せ替えは今は勧めません。** 費用に対して、直接の効果は「CAMetalDisplayLink で
   表示時刻に合わせる」ことだけで、これは wgpu の外側（`CAMetalLayer` を `raw-window-handle` から取り出して設定する）でも
   試せます。載せ替えは、wgpu 側の設定・時刻補正を試した後でも直らなかったときの判断にします（案 D）。

## 根拠のコード位置

| 事項 | 位置 | 内容 |
|---|---|---|
| present mode の解決 | `crates/bmz-render/src/renderer/surface.rs:13-41` | Immediate は Immediate→Mailbox→FifoRelaxed→Fifo の順。Mac では Immediate か Fifo のどちらかに落ちる |
| frame latency | 同 `:130-145`、定数は `backend_config.rs:55-56` | Auto は Fifo で 1、**macOS の Immediate だけ 2**（`Stable`）。理由は docs・notes には書かれていない（履歴は未調査） |
| ログの `desired_maximum_frame_latency=2` | `gpu/init.rs:176-179` | 上の Auto の動作そのもので、異常ではない。Metal では `maximumDrawableCount=3` になる |
| Metal の surface 設定 | wgpu-hal `metal/surface.rs:74-110` | `setMaximumDrawableCount(latency+1)`、`setDisplaySyncEnabled`。`CAMetalDisplayLink` は未対応 |
| Metal の present | wgpu-hal `metal/mod.rs:599-623` | `presentDrawable`（即時）。`presentAfterMinimumDuration` や表示時刻の指定は無い |
| 描画時刻の取得 | `gameplay_runtime.rs:300-325`、`play_snapshot/projection.rs:218-230` | `poll()` で `audio_clock.now()` を 1 回読み、`ProjectionClock` で単調化して投影。補間なし・present 遅延の補正なし |
| 窓の再設定 | `app/lifecycle.rs:312-326`、`api.rs:959` | `Resized` ごとに `resize_surface` → `configure`。同じサイズかどうかの判定は呼び出し側にない（`gpu.resize` 内は未確認） |
| macOS の BorderlessFullscreen | `app/platform.rs:64` | winit 0.30 の `Fullscreen::Borderless` は **macOS のネイティブ全画面（専用 Space への遷移）**。遷移中は窓サイズが変わる |
| frame limiter と vsync | `docs/frame-pacing.md` 待機方式 | focused かつ Fifo かつ上限 ≥ 表示 Hz のときはアプリ側の待機を省く。Immediate・上限が Hz 未満・background は従来どおり待つ |
| スキンの NaN 警告 | `bmz-skin/src/lua/conversion.rs:64` | 非有限の Lua 数値を 0 に直して警告を積むだけ。1 回のデコード時の警告で、毎フレームの描画経路ではない |

## 1. Fifo の遅延

- **drawable 数**: Fifo の Auto は latency 1、つまり `maximumDrawableCount=2` です。2 枚のうち 1 枚は表示中、
  もう 1 枚が描画待ちなので、`nextDrawable` は表示中の drawable が解放される vblank まで待ちます。
- **時刻の取り方**: 時刻を読む（`poll()`）→ 組み立て → `nextDrawable` で待つ → submit、の順なので、待った時間ぶん、
  読んだ時刻は古くなって表示されます。Fifo ではこの待ちが最大 1 vblank（16.7ms）で、その後さらに 1 vblank 後に表示されます。
  コンポジタ（全画面 borderless でも direct-to-display になるとは限りません）の 1 フレームが加わる可能性があります（未確認）。
- **二重待ち**: focused・Fifo・上限 240 ≥ 60Hz の組み合わせでは、アプリ側の待機は省かれる設計です
  （[frame-pacing.md](../../docs/frame-pacing.md)）。ただし**表示 Hz の取得（CoreGraphics）が失敗すると上限を維持**し、
  `FramePacer` の 240FPS 待機と `nextDrawable` の待ちが重なります。ログの `bmz_player::app::frame_runtime::display=debug`
  の `query_us` と結果で、60Hz が取れているかを見られます（運営者の計測 2）。
- **window thread が止まる**: `get_current_texture` は window thread で呼ぶため、ここで待つ間は入力 UI・egui・
  イベント配送も止まります。判定は別スレッドなので入力判定は止まりませんが、画面が遅れて見えます。
- **モデル値**: 組み立てで時刻を読んでから 1.5 vblank 後に表示される Fifo（drawable 2）では平均 25ms、
  2.5 vblank 後（drawable 3）では平均 42ms 古い絵になります（次節のモデル）。刻みのむらは小さい（標準偏差 0.24ms）ので、
  **Fifo は「遅れるが一定」、Immediate は「遅れは小さいが不安定」**という対比になります。
  実機でどちらも未確認なので、これは予想です。

## 2. Immediate のちらつきと速度むら

- **時刻の源はどちらも音声時計**です（描画時刻ではありません）。したがって、スクロール量そのものが
  フレームごとに不安定になる構造ではなく、**「描画した時刻」から「画面に出る時刻」までの遅れが毎回変わる**ことで、
  表示された位置の刻みが不均一に見えます。
- 窓は 60Hz、描画上限は 240FPS（focused）、非フォーカスは 60FPS です。240 は 60 のちょうど 4 倍なので、
  `FramePacer` の周期が vblank と同期していれば刻みは揃います。位相が流れる（フレームがときどき遅れる）と、
  compositor が拾うフレームが 1 つ前後にずれて、刻みが 4.2ms の倍数で変わります。
  Immediate は drawable を 3 枚持つので、遅れたフレームが後から表示される並びになる可能性もあります（未確認）。
- **tearing**: `displaySyncEnabled=false` の Metal は、窓モードでは compositor がまとめるため tearing は出にくく、
  direct-to-display の全画面で出ます。BorderlessFullscreen でどちらになるかは Mac でしか分かりません。
- **サイズ再設定の連発**（ログの 1050 / 1080 / 1112）: ネイティブ全画面への遷移（メニューバー・Space のアニメーション）で
  `Resized` が複数届き、そのたびに `configure`（`setDrawableSize` と drawable の作り直し）が走っていると考えられます。
  遷移が終わった後も続くなら別の原因（表示倍率の変化など）です。遷移中のフレームが不安定になるのは自然ですが、
  プレイ中に出ているなら要調査です（運営者の計測 4）。
- **モデル値**（描画上限 240、sample の揺れ 0.6ms）: 表示された時刻の刻みの標準偏差 1.7ms、最悪の誤差 4.4ms。
  120FPS 上限では 3.4ms / 8.7ms。**描画上限が低いほど悪化する**ので、「FPS が落ちるとむらが増える」現象と整合します。

### モデルについて

`ProjectionClock::advance` と同じ単調化を使った単体の簡易モデルで、Mac の計測ではありません。前提は、
Fifo は「描画時刻を読んでから 1.5 / 2.5 vblank 後に表示」、Immediate は「各 vblank でその時点の最新フレームを表示し、
最新フレームの年齢は 0〜1 描画周期の一様乱数、さらに sample の揺れを足す」です。再実行は次のとおり（バイナリはコミットしていません）。
リポジトリ内の `#[ignore]` テストにしなかったのは、この環境では `bmz-player` が build できず
（`libpipewire-0.3` が無い）、動かせないテストを入れたくなかったためです。

```text
immediate 240fps jitter 0.6ms:   mean age 2.4ms,  step stddev 1721us, worst step error 4405us
immediate 240fps jitter 3ms:     mean age 3.6ms,  step stddev 2044us, worst step error 6507us
immediate 120fps jitter 0.6ms:   mean age 4.4ms,  step stddev 3375us, worst step error 8709us
fifo drawables=2:                mean age 25.3ms, step stddev 244us,  worst step error 594us
fifo drawables=3:                mean age 42.0ms, step stddev 244us,  worst step error 594us
```

## 3. FPS 低下の候補

| 候補 | 判断 | 根拠・確認法 |
|---|---|---|
| 曲スキャン・仮登録の置き換え | 有力（#219 と同根） | 手動スキャンは Select の外で止まらない（[2026-12-20-scan-stall.md](2026-12-20-scan-stall.md)）。rayon が全コアを使う。FPS 低下がスキャン中だけに出るかを見る |
| BGA デコード | 要確認 | プレイ中の BGA は専用スレッド、縮小済みで転送（[gameplay-runtime.md](../../docs/gameplay-runtime.md)）。動画の有無で比べる |
| スキンの Lua コールバック | 警告の件は無関係の可能性が高い | `non-finite lua number converted to 0` はデコード時の変換で、描画ごとではない。ただし NaN/-inf が出る式があるなら毎フレームの評価でも出ているはず。ログが毎フレーム出るなら `summary` に集約して頻度を見る |
| フォント atlas | Select で既知（#219 外） | `select_profile=debug` の `text_atlas_*`。プレイ中は文字が少なく可能性は低い |
| surface の再設定 | 有力 | 上記の `Resized` 連発。1 回ごとに drawable が作り直される |
| 非フォーカスの 60FPS 制限 | 環境次第 | OBS などで別アプリに移ると 60FPS に落ちる。意図した動作 |
| Immediate の位相ずれ | モデルで悪化 | 上限と表示 Hz の関係。FPS 表示が落ちて見える原因にもなる |

ログの NaN/-inf 警告そのものは、スキン読み込み時に 1 回ずつ出るもので、FPS 低下とは別件の可能性が高いです。
毎秒数十行出ているなら、頻度の根拠を運営者のログで確認してから対処します。

## 4. wgpu のままで直す案と、載せ替えの比較

### wgpu の範囲で試せること（優先度つき）

| 優先 | 案 | 効果 | 費用・リスク |
|---|---|---|---|
| **A（最優先）** | **描画時刻を「表示される時刻」に合わせて補正する**。present 遅延の推定値（`nextDrawable` から戻るまでの時間の移動平均＋drawable 数×vblank）を投影の時刻に足す | Fifo の「映像が遅れる」を直接減らす。Immediate でも年齢のむらを均す | 小〜中。`ProjectionClock` に補正値を渡すだけ。補正が大きすぎると逆に早く見えるので、**運営者の実機で `visual_offset_us` を手で調整して効くかを先に確かめる**（コード不要） |
| **B** | Mac の Auto は **Fifo + latency 1**（既定）に加え、`LowLatency` を明示。Immediate の Auto を Mac で 2 にしている理由を調べ、1 にして比べる | drawable を 1 枚減らして 16.7ms 短縮（Fifo は既に 1） | 小。設定の組み合わせ（運営者の計測 3）で効果を確認してから既定を変える |
| **C** | **サイズ再設定の間引き**。同じサイズの `Resized` は無視し、全画面遷移中は最後の 1 回だけ `configure` する | 遷移中のフレーム落ち・ちらつきの低減 | 小。`gpu.resize` の同値判定を確認する（未確認） |
| **D** | Mac だけ `CAMetalLayer` に直接触る（`raw-window-handle` から取り出し、`presentsWithTransaction`・`displaySyncEnabled`・drawable 数を調整、または `CAMetalDisplayLink` で表示時刻を取得して描画する） | 表示時刻を正しく知れるので、A の補正が不要になる | 中〜大。`unsafe` と ObjC 連携が増え、wgpu の surface 管理と競合しうる。macOS 14 以降の API |
| E | 描画上限を表示 Hz の倍数に自動で揃える（60Hz なら 60 / 120 / 240） | Immediate の位相ずれを減らす | 小。位相は揃わないので効果は限定的 |
| F | プレイ中の手動スキャンの中止（#220） | FPS 低下の有力な原因を除く | #219 で扱う |

### 載せ替え（Metal 直書き・他ライブラリ）

- **Metal 直書き**: `CAMetalDisplayLink`・drawable 管理・フレームごとの表示時刻まで制御できますが、
  現在の描画（`bmz-render`: wgpu 上のスキン描画、egui-wgpu、offscreen 動画出力、スクリーンショット、
  Windows / Linux の共通シェーダ）を Mac だけ別実装することになり、**描画の仕様差が増えます**。費用は大です。
- **他の描画ライブラリ**（Vulkan 経由の MoltenVK など）は、Metal の present の制約は同じで、利点がありません。
- 「wgpu は Mac 向けの最適化が弱い」点は、**present のタイミング制御が公開されていないこと**に限れば正しい一方、
  描画そのもの（Metal への変換）は十分に動いており、FPS 低下の原因が wgpu だと示すものは今のところありません。
  A〜C を試して、それでも遅延・むらが残るなら D から検討します。

## 運営者に頼む計測（Mac）

個人のパス・機器名・設定値はこの文書に書かないでください。ログには出ても貼る前に消してください。

0. 準備: 検証用に `BMZ_DATA_DIR` / `BMZ_LOGS_DIR` を別ディレクトリへ向け、普段の config と score DB を守る
   （[frame-pacing.md](../../docs/frame-pacing.md) の診断節）。ログは
   `RUST_LOG='info,bmz_player::frame_pacing=debug,bmz_player::app::frame_runtime::display=debug,bmz_player::play_profile=debug'`。
1. **組み合わせ表**: 同じ譜面・同じスキンで、次を各 1 分ずつ。表の各行で「遅延の体感（音と目押しのずれ）」「スクロールのむら」
   「ちらつき」を○△×で記録し、`CPU frame cadence` と `snapshot cadence` の p95/p99 を貼る。
   - Fifo + frame latency 1（LowLatency） / 上限 60
   - Fifo + frame latency 2（Stable） / 上限 60
   - Immediate + frame latency 1 / 上限 60 と 120 と 240
   - Immediate + frame latency 2 / 上限 60 と 120 と 240
   - 窓モードの比較: BorderlessFullscreen と、窓表示（フルスクリーンでない）
2. **表示 Hz が取れているか**: `display=debug` の `query_us` と取得結果（正の Hz か取得不能か）。取得不能なら Fifo でも上限が残る。
3. **映像遅れの手動補正**: Fifo で `visual_offset`（表示のずれ）を 10ms ずつ動かし、遅れが消えるところを探す。
   消える量が案 A の補正値の目安になり、**この結果だけで案 A の可否を判断できます**。
4. **Resized の連発**: 起動から曲開始まで、`configured initial renderer surface` 以降の surface 再設定（サイズ 1050 / 1080 / 1112 の切り替わり）が何回・何秒間続くか。プレイ中にも出るかを、プレイ 1 曲の前後で数える。
5. **FPS 低下の時刻**: 低下したときに `snapshot cadence` / `CPU frame cadence` の p99 と、同時刻のスキャン・BGA の有無を並べる。
   手動スキャンの直後にプレイへ入ったときだけ出るなら #219 の問題。スキャンを走らせない状態でも出るなら別。
6. 可能なら Instruments の Metal System Trace（Display / Drawable Present）で、drawable が表示された時刻の間隔を記録する。
   FPS 表示だけでは表示間隔を証明できない（[frame-pacing.md](../../docs/frame-pacing.md)）。

## 次の段階（運営者が選ぶ）

- まず計測 1〜3 を依頼し、**案 A の補正値が実機で効くか**を確認する（コード変更なし）。
- 効いたら A を Fifo の既定に（Mac のみ）。B と C は計測 1・4 の結果で入れる。
- 遅延・むらが残る場合に限り D を設計する（別の Issue）。

## この環境で確認できなかったこと

- Mac での実測（FPS、表示間隔、tearing の有無、compositor の挙動）はすべて未確認です。
- `bmz-player` は `libpipewire-0.3` が無く build できませんでした。コード位置は読んだ範囲で、
  `gpu.resize` の同値判定、Lua の NaN 警告の頻度、`FramePacer` の位相は実行して確かめていません。
- wgpu-hal のソースは Cargo.lock の 29.0.3 を取得して読みました。
