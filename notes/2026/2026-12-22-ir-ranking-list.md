# IR 順位の一括取得の計測（Issue #264）

BMS-IR の `ranking-list`（[仕様](../../docs/ir.md#bms-irのランキング一括取得)）を使うクライアント側の処理を、
10万行の合成データで測った。通信は含まない。クラウドのLinuxコンテナ、releaseビルド、各1回。

| 項目 | 値 |
|---|---|
| 応答の本体 / gzip | 約3.1 MB / 約643 KB（名前13文字の合成データ） |
| gzip の展開 | 約5 ms |
| JSON の解析とプレイ用一覧の組み立て | 約52 ms（非同期タスク側） |
| その間の常駐メモリの増加（最大値） | 約37 MB |
| 保持する一覧 | 約5.5 MB |
| 推定順位と参加人数の計算 | 1回約90 ns（変更前は毎回全件を走査） |
| Lua の `ir_ranking()` で全件の表を作る | 約162 ms（毎フレーム呼ぶものではない） |

再実行（測定そのものは数秒）:

```bash
cargo test -p bmz-player --release --lib --locked measure_hundred_thousand -- --ignored --nocapture
```

Lua の値は一時的なテストで測り、コミットしていない。実機、Windows / macOS、本番の IR では未確認。
