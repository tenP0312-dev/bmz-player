# 曲DB（library.db）を作る処理を軽くする（Issue #33）

実施日: 2026-12-03。調査は Issue #28、実装は Issue #33。仕様は [曲の取得元とスキャン](../../docs/song-sources.md)、
設定は [設定](../../docs/settings.md) を参照。

## 実装した案

- B: 大量取り込みの間だけ検索用インデックス9個を外し、削除の整理の前に作り直す（`storage/library_db/bulk_index.rs`）。
  次のスキャンの開始時に、足りないインデックスを必ず作り直す。
- A: 取り込み直後の `kaleid_json` は空文字で保存する。
  Issue の想定（`Default` が初期値）と違い、取り込み直後の値は version 1（`KaleidProvenance::imported()`）で、
  `Default` は version 0（検出前に取り込んだ譜面）。version は IR で使うため、空文字は version 1 として読む。
- D: 成功した譜面の警告は保存しない（件数だけ数える）。古い行は取り込み直すときに消す。失敗の理由は残す。
- F: スキャンだけ `Bms::check_playing` を省く。`check_playing` は `&self` で `Playing*` の警告を足すだけ。
  同梱の譜面と作った譜面で、省いても譜面全体・ハッシュ・保存される統計が同じことをテストで確かめた。
- 設定: `[scan] bulk_index_rebuild` / `skip_playing_check`（既定は両方 true）。

## 計測（クラウドの Linux 4コア、release、`songs load`）

条件は #28 と同じ自作 3,200 件（+ 同梱 1 件）。parse が律速で、実行ごとに ±10% ぶれる。

| 3,200件 初回 | 前 | 後 |
|---|---:|---:|
| 全体 | 4.8〜6.5 秒 | 4.0〜4.4 秒 |
| write | 265〜283 ms | 148〜178 ms |
| index_rebuild | – | 12〜39 ms |
| DB の大きさ | 8.2 MB | 6.5 MB |

書き込みが律速の条件（小さい譜面 40,000 件、400 種類の中身を使い回し）:

| 40,000件 初回 | 前 | 後 |
|---|---:|---:|
| 全体 | 7.4〜8.0 秒 | 2.3〜2.4 秒（最終版 2 回。ほかに B・F だけの版で 3.9〜4.0 秒、最終版の1回目はディスク待ちで 10.6 秒） |
| write | 6.9〜7.4 秒 | 1.8 秒 |
| index_rebuild | – | 0.19〜0.22 秒 |
| DB の大きさ | 69.7 MB | 47.7 MB（`kaleid_json` 空文字・警告なし・インデックス作り直しの合計） |

## 未確認

- 実際の大きなライブラリ・Windows・ウイルス対策ソフトの影響。
- 旧版へ戻したときの `kaleid_json` 空文字（version 0 として読まれる。`songs reload` で戻る）。
