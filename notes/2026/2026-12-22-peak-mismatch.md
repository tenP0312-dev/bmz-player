# 正規化の見込みより peak が大きい原因の調査

Issue #269 の残り。[前回の記録](2026-12-21-mix-clipping.md) は「譜面の正規化が ON なら、譜面の音だけで
2.0 にはまず届かない」としましたが、実機では `chart_normalization_gain=0.52` のプレイ中に
`peak_abs` 1.2〜1.9 でした。対象は main `efe8f98`。本体の動作は変えていません。

## 結論

- **原因はまだ1つに絞れていません。** 同じ音が同じ時刻に2回鳴る経路（二重再生）は見つかりませんでした。
- **実機のログだけでは、正規化が ON だったと言えません。** `chart_normalization_gain` は
  `normalize_chart_volume` が OFF でも計算してログに出し、再生時にだけ 1.0 へ置き換えます
  （[preload.rs](../../crates/bmz-player/src/screens/play_session/preload.rs) の 787 行付近、
  [state.rs](../../crates/bmz-gameplay/src/session/state.rs) の 138 行付近）。古いプロファイルで
  設定のキーが無いと OFF です。
- OFF なら数字は合います。解析は「譜面どおりの peak × 音量 × 係数 ≤ 0.891」になる係数を選ぶので、
  係数が 0.52 なら、OFF の peak は譜面どおりの時刻で最大 0.891 / 0.52 = 1.71 です。
- ON なら 1.9 は見込みの 2.1 倍です。打鍵のずれと空打ちで見込みを超えることは確かめましたが
  （下の表で最大 2.0 倍）、合成音での値で、実機の説明には足りない可能性があります。

## 正規化が保証する範囲

[loudness.rs](../../crates/bmz-audio/src/loudness.rs) は下げる方向だけで、全体 -6、短時間 -3、
sample peak -1 dBFS（0.891）の一番小さい係数を使います。ラウドネスだけでなく peak の上限もあります。
ただし上限が成り立つのは、次がすべて同じときだけです。

| 前提 | 外れる場合 |
|---|---|
| `normalize_chart_volume` が ON | OFF は係数 1.0 |
| BGM とキー音が譜面どおりの時刻 | 手動の打鍵はずれる |
| 譜面にある音だけ | 空打ち、不可視ノーツ、地雷の音は解析に入らない |
| 読み込み時の master / key / bgm | 後から上げても係数は変わらない（下の「コードで確認した他の差」） |
| 譜面の音の出力だけ | `peak_abs` はシステム音や前の曲の残りも足した値 |

`peak_abs` は全音源（システム、プレイ、余韻）を足した後、リミッターと切り詰めの前の値です
（[output.rs](../../crates/bmz-audio/src/backend/output.rs) の 530〜580 行付近）。測り方に誤りは
見つかりませんでした。モノラル出力は左右の平均です。

## 合成音での測定

測定専用テスト
[peak_mismatch.rs](../../crates/bmz-player/src/screens/play_session/tests/peak_mismatch.rs) で、
実際の読み込み・解析・予約処理・mixer に通しました。音量は 1.0（係数が一番効く条件）です。

```bash
cargo test -p bmz-player --locked --lib peak_mismatch -- --ignored --nocapture
```

値は切り詰め前の peak（正規化 ON）。解析の見込みは、同梱曲以外は 0.891 です。打鍵のずれは
キー音の開始時刻を一様乱数で動かした3通りの最大、空打ちはキー音の8打に1回を0〜200 ms後にもう一度
足したものです。

| 譜面 | region | 譜面どおり | ±5 ms | ±20 ms | ±80 ms | 空打ち |
|---|---:|---:|---:|---:|---:|---:|
| BMS（打音と持続音） | 5 | 0.84 | 0.85 | 0.82 | 0.73 | 0.84 |
| BMSON `c` で分割 4ch | 1600 | 0.89 | 0.98 | 1.03 | 1.02 | 1.06 |
| BMSON `c` で分割 8ch | 3200 | 0.89 | 0.80 | 0.85 | 0.92 | 0.96 |
| BMSON `c=false` 4ch | 1600 | 0.89 | 1.66 | 1.70 | 1.79 | 1.18 |
| 同梱 sample-playable | 1 | 0.69 | 0.69 | 0.69 | 0.69 | 0.69 |

分かること:

- 譜面どおりの時刻なら、解析と再生は一致します（BMSON は比 1.00、BMS は前の音を止めるので 0.94）。
  音量の掛け方、サンプルレート、モノラルの扱いに差は出ていません。
- 手動の打鍵と空打ちでは、見込みを超えることがあります。
- `c=false` の大きな値には、合成音の正弦波成分が譜面どおりの時刻で打ち消し合い、ずれると重なる
  影響が含まれます。実際の曲で同じ倍率になるとは言えません。

## 重なり方と止め方

- 譜面の音はすべて `StopSameSound` で、同じ音 ID を鳴らし直すと前の音が止まります
  （[mixer.rs](../../crates/bmz-audio/src/mixer.rs) の `restart_sound`）。
- BMSON は、チャンネルと位置ごとに別の音 ID を作ります
  （[sounds.rs](../../crates/bmz-chart/src/import/bmson_adapter/sounds.rs) の 44〜56 行）。そのため、
  同じチャンネルの `c=false` の鳴らし直しでは、**前の音が止まらず、余韻が重なります**。BMS の同じ
  `#WAV` とは違う動きです。解析も同じように重ねるので、譜面どおりの時刻なら peak の上限は守られます。
  beatoraja がこの場合に前の音を止めるかは未確認です。
- 解析は同じ音を止めずに重ねます。BMS では再生より大きめに見積もる側です。

## 二重再生

- 同じ音 ID を同じフレームで2回予約しても、鳴るのは1つです（mixer.rs の
  `stop_same_sound_policy_keeps_last_same_frame_sound`）。
- 判定プラグインのプレイも、キー音は通常と同じ `pending_keysounds` から
  [audio.rs](../../crates/bmz-gameplay/src/session/audio.rs) の `schedule_keysounds` を通ります。
  プラグインが別に鳴らす経路はありません。コードの確認だけで、プラグインを使った実行はしていません。
- 空打ちの代わりの音は、その押下で判定もキー音も出ないときだけ足します
  （[input.rs](../../crates/bmz-gameplay/src/session/input.rs) の `evaluate_session_input`）。
- 譜面が内容の同じ音を別の ID で同時に鳴らす場合は両方鳴りますが、解析にも両方入ります。

## コードで確認した他の差（今回は測っていない）

- 係数は読み込み時の音量で決めます。プレイ中に master / key / bgm を上げると、そのまま大きくなります
  （[state.rs](../../crates/bmz-player/src/app/play_support/state.rs) の `sync_play_realtime_profile_settings`）。
  保持した譜面での再挑戦も、前の係数を使います
  （[retry.rs](../../crates/bmz-player/src/app/play_flow/retry.rs) の `start_retry_preload`）。
- 解析結果は譜面ごとに DB に保存し、次からは再解析しません。`#RANDOM` の別の分岐や、ノーツが増える
  オプションでは、保存値と実際の音が違うことがあります。
- 再生速度が 100% 以外の重なりは、解析に入りません。

## 譜面以外の音

システム効果音（地雷、ガイド SE など）は正規化の対象外で、`master × system_se` のまま足されます。
前の曲の残りも別の出力として足されます。大きさは使う音源しだいで、今回は測っていません。
選曲画面での重なりの値は前回の記録にあります。

## 直し方の案

どれも記録・スコア・リプレイには影響せず、遅延も増えません。最終段のリミッター（#278）は
入っているので、超えた分が音割れになることは防げています。

| 案 | 内容 | 聞こえ方・音量 |
|---|---|---|
| A. ログを足す | `play preload normalized audio` に正規化の ON / OFF、実際に使う係数、解析の peak、音量を出す | 変化なし |
| B. 係数を音量の変更と再挑戦で決め直す | 読み込み後に音量が変わっても上限を保つ | 正規化 ON で、音量を上げても大きくならない場面がある |
| C. 解析の peak 上限を下げる（-1 → -4 dBFS など） | 打鍵のずれの分の余裕を取る。全部は防げない | peak で係数が決まる曲が約 3 dB 小さくなる |
| D. BMSON の同じチャンネルの鳴らし直しで前の音を止める | BMS と同じ動きにする。解析の版の更新も必要 | 余韻が切れる。重なりが減る。先に beatoraja の確認が必要 |

**おすすめは A。** 正規化が ON だったかが分からないまま、聞こえ方を変える直し方は選べません。

## 原因を絞るために必要なもの（運営者の Mac）

1. `profile.toml` の `[audio_mix]`（`normalize_chart_volume`、`master_volume`、`key_volume`、
   `bgm_volume`、`system_se_volume`）。
2. 同じプレイで、読み込み後に音量を変えたか、再挑戦だったか、ガイド SE を使っていたか。
3. ON だった場合は、同じ曲をオートプレイ（手を触れない）にして `peak_abs` を見る。
   - 0.9 前後なら、手動の打鍵と空打ちが原因です。
   - 大きく超えるなら、保存した解析値と実際の音の違いが疑われます。
     `computed chart volume normalization analysis` のログか、DB の `chart_analysis` の
     `loudness_lufs` / `short_term_lufs` / `sample_peak` が必要です。

## 未確認

- 実機の音と設定。該当曲が BMSON かどうか。
- 判定プラグインを使った実行。
- beatoraja の BMSON の鳴らし直し。
