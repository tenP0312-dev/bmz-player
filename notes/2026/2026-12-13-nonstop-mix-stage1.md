# ノンストップミックス 段階1（Issue #162）の実装記録

仕様は [docs/nonstop-mix.md](../../docs/nonstop-mix.md)。運営者のArena oraja（`core/src/bms/player/beatoraja/nonstop/`）の
動き・データの形・エラーの扱いを参考にし、コードは写さずBMZの構成で書いた。

## PR 1（セットの形と合成）

2026-12-13 実施。

### 決めたこと（運営者の指定がなく、おすすめで決めた点）

- **置き場所**: 新しいcrate `bmz-nonstop`（`bmz-core` と `bmz-chart` にだけ依存）。合成は譜面モデルを入出力に
  するが、セット・保存・記録の語彙も持つため `bmz-chart` には入れなかった。音声・画面・記録は持たない。
- **JSON**: 項目名はsnake_case。未知の項目は読み込みを断る（手書きの書き間違いを見逃さない）。新しすぎる
  `format_version` も断る。`out_ms: null` が「最後まで」。`transitions` は空なら既定値、書くなら曲数−1個。
- **終わりを開けた曲**: 最後の音の1ms後までを使う。ちょうどの時刻だと、カット・フェードで最後のノーツが
  交代位置に乗って背景音に落ちる（Arenaにも同じ端の問題がある）。
- **背景になるロングノーツ**: 始点の音だけを背景音にする（終点の音は元の譜面でも鳴らさない）。
- **ロングノーツのエラー**: Arenaは「始点が区間内の対」だけを検査していたが、BMZは対の表から直接調べ、
  区間の頭をまたぐ対も報告する。
- **判定**: `average` / `strictest` は各曲の `#RANK`（BmsRank）だけで決める。`#DEFEXRANK`・BMSONは換算せず
  NORMAL扱いにして警告。判定プラグインは使わない。
- **TOTAL**: 合成後の譜面は `metadata.total` を空にする。倍率はルールモード（beatoraja / LR2oraja）ごとの
  既定TOTALに掛ける必要があるため、ゲージ計算側（PR 2）で適用する。
- **ラウドネス正規化**: 入れない（Arenaの `normalizeLoudness` は解析器が前提）。曲ごとの `gain_db` と `#VOLWAV` のみ。
- **tick**: 合成後のtickは、曲ごとの窓の頭で連続になるよう1e-6 tick単位でずらす。テンポは合わせない。
- **音源**: BMZの `SoundAssetRef` は曲ごとのパス（書庫内の仮想パス含む）を持つので、Arenaの `nsmix/<n>/` に
  相当する名前の書き換えは不要。音IDだけを曲ごとの範囲へずらす。

### 前提・制約

- 合成は、`chart.timing_events` の `time` が記録済み（インポートで作った譜面）であることを前提にする。
- 合成後の譜面に持ち込まないもの: 判定ランク変更・BGM/KEY音量・テキスト・BGA不透明度/色・SWBGA・keybound BGA。
- 使えない譜面: スクラッチのフリーゾーン（使う区間に含む場合）、`#CONDITIONAL`。

### 検証

- `cargo test -p bmz-nonstop --locked`: 40件。
- 音のつながり・フェードの実機確認は、再生が入るPR 2以降（運営者）。
