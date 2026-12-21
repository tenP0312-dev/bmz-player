# プレイ中のIR順位・ゴースト2/3のペース差をスキンへ渡す設計メモ

Issue #264 の実装前の調査と設計。実施日 2026-12-21。仕様は実装後に
[skin.md](../../docs/skin.md)、[skin-compatibility.md](../../docs/skin-compatibility.md)、
[settings.md](../../docs/settings.md) へ反映する。

## 1. IRランキングが今どこにあるか

- 取得と保持は `SelectIrRanking`（`crates/bmz-player/src/screens/select_ir.rs`）です。
  曲ごとに `CachedChartIr` を持ち、その `global_ranking: Option<ResultIrRanking>` に
  順位・名前・EX・自分の順位（`self_rank`）・総人数（`total`）が入っています。
  number 92 / 93、IR TOP / IR NEXT ターゲット（`global_targets`）、Resultの再利用は
  同じキャッシュを読みます。
- プレイ開始時は `resolve_play_target_from_cache`（`app/play_flow/launch/preload.rs`）が
  キャッシュから `ResolvedTarget`（名前とEX）だけを取り出して `PlayStartOptions` に入れます。
  プレイ中の更新（`refresh_play_target_from_source`）は app 側の表示用で、gameplay スレッドの
  設定には届きません。つまり**プレイ中に IR へ通信する経路は無く、増やしません**。
- 一覧は取得済みのキャッシュだけを読みます。取得できていないとき（IR未設定・取得中・失敗・
  フォルダのIR無効）は一覧が無く、number は 0、Luaは空の表、textは空文字です。

## 2. プレイ中の受け渡し

gameplay 専用スレッドは `RuntimeRenderConfig`（`gameplay_runtime.rs`）を一度だけ受け取り、
フレームごとの `RenderSnapshot` へ `apply_runtime_render_config_to_snapshot` で書き込みます。
ターゲット名もこの経路です。同じ形に揃えます。

```text
SelectIrRanking(cache) → PlayStartOptions → PreparedPlaySession → RunningPlaySession
  → RuntimeRenderConfig(不変) → RenderSnapshot(Arc, 毎フレーム clone は参照だけ)
  → SkinDrawState → number / text / option / Lua(main_state)
```

- プレイ開始時の一覧は固定です。途中で差し替えません（世代の食い違いが起きません）。
- 順位は「今の進捗のEX」と「各参加者のEXを同じ進捗へ線形換算した値」を描画時に比べます
  （既存の `projected_score_at_progress` と同じ式）。進捗は `past_notes / total_notes` です。
  gameplay スレッドは計算せず、一覧と目標EXを渡すだけです。

## 3. ID の割り当て

beatoraja には `NUMBER_IR_RANK`（179）と `NUMBER_IR_TOTALPLAYER`（180）がありますが、
beatoraja では Select / Result 専用で Play では値なし（`Integer.MIN_VALUE`）です。
意味が「確定順位」と「進捗換算の推定順位」で違うため、**既存IDは変えず**、
BMZ 拡張の未使用範囲 `20700..20799` を使います（`20667` の次、`21000` の前）。

| 種類 | ID | 名前 | 内容 |
|---|---|---|---|
| number | 20700 / 20701 | `bmz_play_ir_rank` / `bmz_play_ir_total` | 推定順位 / 参加人数 |
| number | 20710 / 20711 / 20712 | `bmz_ghost2_ex` / `bmz_ghost2_diff` / `bmz_ghost2_target_ex` | ゴースト2の現在進捗のEX / ペース差 / 対象の最終EX |
| number | 20720 / 20721 / 20722 | `bmz_ghost3_*` | ゴースト3（同上） |
| text | 20700 / 20701 | `bmz_ghost2_name` / `bmz_ghost3_name` | 対象の名前 |
| option | 20700 | `bmz_play_ir_available` | 一覧が取得済み |
| option | 20701 / 20702 | `bmz_ghost2_active` / `bmz_ghost3_active` | ゴースト2/3が有効 |
| Lua | `main_state.ir_ranking(limit)` / `ir_ranking_count()` / `ir_ranking_entry(i)` | | `{rank, name, ex_score, is_self}`。件数で切らず全件（追記: 運営者の指示）。大きい一覧は count と i 番目で引く |

Lua の関数は既存の `difficulty_tables()` と同じ形（ディスパッチ操作を1つ追加し、推論中はエラー）です。

## 4. Arena oraja との照合

`tenp0312-dev/oraja`（GPLv3、コードは写さない）を `SkinProperty` / `IntegerPropertyFactory` /
`doc/BMSIR_ARENA.md` で確認しました。

- IR順位の ref は beatoraja と同じ 179 / 180 / 182 のままで、Play 用の追加はありません。
- Arena のプレイ中は、選んだ対戦相手のライブEXを**通常のターゲット（number 121 / 151、
  ターゲット名）へ書き込む**方式です。IR一覧や推定順位を渡す ref・Lua 関数、
  ゴースト2・3に当たる ref はありません。

合わせられる ID が無いため、BMZ 拡張の新規IDとします。Arena のターゲットとBMZのゴースト2/3は
独立で、衝突しません。

## 5. ゴースト2・3の対象（設定）

`profile.play.ghost2_target` / `ghost3_target`（既定 OFF）。候補は次のとおりです。

- OFF / TARGET（通常のTARGET設定の対象）/ MY BEST / ランク（A・AA-・AA・AAA-・AAA・MAX-・MAX）/
  RANK NEXT / IR TOP / IR NEXT / RIVAL TOP / RIVAL NEXT。

対象は既存のターゲット解決（`TargetOption`、`SelectIrRanking::resolved_target_for`）を再利用し、
プレイ開始時に最終EXと名前だけを決めます。MY BEST は開始時に取得した自己ベストのEXです。
IR系・ライバル系で一覧が未取得なら対象は無し（number 0、名前は空）です。

## 6. 順位の数え方

- 自分の記録（`self_rank` の行）は除きます。プレイ中の自分は「今の進捗のEX」で表すためです。
- 順位 = 1 + 「換算EXが今のEXより高い他の参加者」の数。同点は自分が上です。
- 参加人数 = 自分以外の人数（IRの総人数から自分の登録分を引く。取得できた行数より少なければ行数）+ 1。
- 一覧が総人数より短い（上位だけ取得）場合、取得済みの全員に負けていても順位は
  「取得済み人数 + 1」までです（それ以降は分からない）。
- 開始前（進捗0）は全員の換算EXが0で、順位は1です。

## 7. 判定プラグイン

判定プラグインで採点するプレイは、そのプラグインの記録がIRに無く、IRへ送りません
（`score_save_disabled`）。IRの一覧は通常ルールの記録なので、プラグインのEXと比べても意味が
ありません。**一覧と推定順位は出さず（number 0・Lua空・option false）**、ゴースト2/3の
IR・ライバル・MY BEST対象も無しにします。固定ランク（A〜MAX、RANK NEXT）だけは譜面のノーツ数で
決まるため、判定プラグインでも出します。docsに明記します。

## 8. 実機確認

運営者がMacで行います。手順はPR本文に書きます。

## 追記（運営者の指示）

Luaの一覧は上位N件で切らず、取得済みの全件を渡す。一覧は開始時に一度だけ作って `Arc` で共有し、
件数とi番目を引く関数を足した。（この時点では選曲の取得が上位200件までだったので、それより下位の行は無かった。次の追記で全件にした。）

## 追記2（運営者の判断: 全件取得）

一覧を200件でなく全件にする。取得は選曲で曲を決めて読み込むとき（Decide / preload）に行う。

- クライアントのランキング取得はもともと`limit` / `offset`を持つ。BMZ IRサーバーは`limit`を1〜200、
  `offset`を0〜100000に丸める。`fetch_full_ranking`が`limit=200`で`offset`を進める。
  次のoffsetは「サーバーが適用したページの大きさ」で進める。サーバーは本人の行を各ページへ足すため、
  返った行数では数えない（足した行で1行ずつずれる）。重複はプレイヤーIDで除き、最後に順位で並べる。
- 上限は5000件・40リクエスト。止まらないサーバー（行が進まない、`has_more`が立ち続ける）への備え。
- rianIRは1回の応答が全行（従来は先頭100件に切っていた。全件取得では5000件まで）。
  Bokutachiは単一の応答で、自身の上限100件のまま。
- 選曲の取得（上位200件）とは別に`SelectIrRanking`が`full_cache`を持つ。`play_ir_ranking_for`は
  全件があればそれを、なければ選曲の一覧を使う。要求は譜面と世代と条件の3つで照合し、
  別の曲・古い要求・条件が変わった後の結果は捨てる。別の曲の要求が来たら前の通信は止める。
- 要求は`refresh_play_target_from_source`（preload済みのセッションがあり、プレイ中でなく、
  判定プラグインでなく、IRが塞がれていないとき）から出す。プレイ開始（`install_active_play`）で
  一覧を固定し、取得中の通信を止める。待たない。
- テストは`collect_full_ranking`をモックのページ関数で、状態遷移は結果をチャネルへ直接送って確認する。
  本物のIRには接続しない。実機確認はPR本文の手順で運営者が行う。

## 追記3（レビュー: 一覧の鮮度）

全件の一覧に期限が無く、選曲の取り直しより常に優先されていた。

- (a) 同じ曲を続けて遊ぶと、記録を更新・送信した後も古い全件（自分の行・総人数）が使われた。
- (b) 一度失敗すると失敗が残り、`clear`まで取り直さなかった。

直し: 要求を「preloadの通し番号（`play_preload_generation`）と譜面」で一回きりにした。曲を決める・リトライで
番号が変わるたびに取り直し、同じ番号の中では失敗しても繰り返さない。失敗は保存せず前回の全件を残す。
一覧は、全件と選曲の一覧のうち`completed_at`が新しい方を使う。リトライ中も`active_play`がある間は
要求しないため、プレイ中の通信は無い。
