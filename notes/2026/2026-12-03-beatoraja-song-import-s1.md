# beatoraja曲DB取り込み S1（読み取りと変換）

Issue #38（設計は #34）。`library.db`には書かない。

## 作ったもの
- `storage/beatoraja_song_import/`：`path.rs`（パス変換・書庫判定・`--map`）、`source.rs`（読み取り専用で開く）、
  `convert.rs`（BMZの行へ変換）、`compare.rs`（`library.db`との列比べ）、`mod.rs`（計画・件数・CLI）。
- `songs import-beatoraja <DIR> --dry-run [--map FROM=TO]... [--compare]`。

## サンプル譜面での列の比べ（テスト `sample_chart_columns_compared_with_a_bmz_scan`）
beatoraja側の値は、beatorajaのソースと譜面から**手で求めた値**（beatorajaを実行した値ではない）。
- 合った列：`charts`のうち`kaleid_json`と`length_ms`以外すべて、`chart_files`のうち`first_seen_at`以外、
  `chart_analysis`のうち`density`・`distribution_json`・`speed_changes_json`以外。
- 合わなかった列：`first_seen_at`（意図した差）、`kaleid_json`（変換は`{}`）、`length_ms`（7875→9750）、
  `distribution_json`（BMZは2秒後ろ）、`speed_changes_json`（末尾の時刻）、`density`（長さの差から）。
  時間の差は、BMZの先頭ノーツ余白（`bmz-chart/src/start_margin.rs`）によると思われるが、原因は未確認。

## 未確認
- 本物の`songdata.db`（約13万件）での動作・時間・メモリ。運営者のPCで確認する。
- `--compare`が実データでどの列まで合うか。
