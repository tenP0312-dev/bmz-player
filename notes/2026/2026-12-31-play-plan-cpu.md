# プレイ画面の描画計画（CPU）の軽量化

実施日: 2026-12-31。基準 commit: `9cd40c0`。作業ブランチ: `claude/play-render-cpu`。

## 条件

- GPU のないクラウド VM（Intel Xeon 2.10GHz、4 vCPU）、rustc 1.100.1、release build。
- `crates/bmz-player/examples/play_plan_profile.rs`。7K、64ノーツ（`NOTES_PER_LANE=8`）、
  `BMZ_PLAN_PROFILE_READY=1`（READY / PLAY のタイマーが有効）、warmup 300 + 計測 3000 フレーム。
- スキンは `data/skins/Tsubaki/play7.luaskin` と `data/skins/default/play7.json`。
- `BMZ_PLAN_PROFILE_LINES` で小節線を 0 本 / 16 本にした。
- 比較するバイナリを交互に実行した各 5 回の中央値。計測中にビルドやテストは走らせていない。

描画計画の CPU 時間だけを測っている。GPU・present を含まないため、実機の FPS は分からない。

## 結果（p50、µs）

| 段階 | Tsubaki 0本 | Tsubaki 16本 | 標準 0本 | 標準 16本 |
|---|---:|---:|---:|---:|
| 変更前 | 338 | 686 | 36 | 44 |
| 線の準備と確保削減の後 | 344 | 369 | 36 | 39 |
| Scene の再利用の後 | 276 | 307 | 35 | 39 |

表の3行は同じ回に交互実行した値。段階ごとの個別の計測は次のとおり。

- 線の準備を1フレーム1回にした段階: Tsubaki 16本が 699 → 522µs。1本あたり約22µs → 約11µs。
- 確保の削減: Tsubaki 16本が 522 → 371µs。大半は custom timer 表の複製をなくした分。
  offset ID の `Vec` をなくした分は、0本の条件で平均約8µs（約2%）。10往復の計測を2回行い同じ向きだった。
- Scene の再利用: Tsubaki 0本が 344 → 276µs。

## 実装時の判断

### 線の描画準備

2本目以降の線では custom timer のコールバックは再実行されない（フレーム内の初回だけ）。
それでも `advance_custom_timers` は線ごとに同じ順・同じ入力で呼び続け、値が変われば後の線へ反映する。
共有するのは状態の複製、text 値、有効オプション、画像表、レーン矩形だけ。線の `draw` は線ごとに評価する。

### Scene の再利用

Tsubaki の play7 では、tick が毎フレーム進んでも出力が変わらない Scene がある。
2700 頂点の Scene は計装した全フレームで出力が同じで、2415 頂点の Scene は約80%が同じだった。
tick をキーにすると当たらないので、標本化した後の leaf の値と mask、root の行列、スキン寸法、
texture ID、Scene 定義で比較する。

最初の実装は、毎フレーム変化する Scene を遅くした。
`large_scene_timings` の leaf 数を一時的に 500 にすると 93 → 136µs（+46%）、6000 では約 +13%。
次の制限を入れて、500 で 90 → 96µs、6000 で 2.56 → 2.62ms（各8回の中央値、測定範囲は重なる）にした。

- instance 定義が 512 を超える Scene は対象外。
- 初めて見た入力は標本だけを覚え、同じ入力が再び来たら item を保存する。
- 同じ場所で変化が続く Scene は、60回のあいだ直接描く。

上限は 64 件、合計 65,536 頂点、16,384 leaf / mask。destination の矩形が毎フレーム動く Scene は
毎回新しい slot になり、比較の負担（標本の保存）が残る。この場合だけの計測はしていない。

## 出力の一致の確認

両スキン × READY の有無 × 線 0 / 16 / 各4本（小節・BPM・STOP）の12条件で、
フレーム 0, 1, 2, 50, 300, 700, 1500, 3299, 5000, 7001, 9000 の `DrawPlan` の `Debug` 出力を比べた。
各段階で全132件が変更前と一致した。texture ID の割り当て順は変更前のバイナリでも実行ごとに変わるため、
素材パスへ置き換えて比較している。

自動テストは、線ごとの Lua 呼び出し順、custom timer 表の共有、Scene 再利用の無効化
（変形・色・mask の標本、位置、大きさ、角度、色、スキン寸法、texture、再読み込み）と上限を確認する。

## 見送ったもの

- `notes_destination_offset` の `all_destinations`: 呼び出しは1フレーム1回で、計測できる差がないため変えていない。
- geometry の encode と GPU upload の再利用: 再利用した Scene は頂点バッファが前フレームと同じになるので、
  `Arc` の同一性・range・viewport をキーに renderer 側で encode 済みの bytes を持つ案がある。
  upload まで省くには buffer の管理を変える必要がある。効果は未計測。

## 未確認

- 実機（GPU あり）での FPS と見た目。
- 14K / 24K / 48K、Tsubaki と標準以外のスキンの計測と出力比較。
