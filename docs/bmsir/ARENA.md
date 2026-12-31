# BMS-IR Arena（別 crate `bmz-bmsir-arena`・段階 B1：接続の土台）

このフォークは、BMS-IR の対戦サービス Arena に接続できます。
仕様の全体は [SPEC_ARENA_FOUNDATION.md](SPEC_ARENA_FOUNDATION.md)、運用上の決定は [README](README.md) にあります。
ここでは、作りと、段階 B1（接続の土台）で入っている範囲、手元での確かめ方をまとめます。

## 一番大事な条件：使っていないときは何も動かない

Arena oraja は使わないときも動いていて重いのが問題でした。BMZ の Arena は、**利用者が開くまで何も動きません**。

| 状態 | 動いているもの |
|---|---|
| 閉じている（起動直後・既定） | **なし**。スレッド・tokio の runtime・ソケット・タイマー・チャンネルを作りません。BMS-IR のログイン情報（keyring）も読みません。毎フレームの処理もありません。`ArenaSlot` が `None` を 1 つ持つだけです |
| 開いている | `bmz-bmsir-arena` の接続スレッド 1 本（tokio の current-thread）。画面が変わったときだけ、本体から `state` を伝えます |
| 閉じる | スレッドへ停止を伝えて、ソケットを閉じます（本体は待ちません）。終了時だけスレッドの終わりまで待ちます |

- 「開く／閉じる」は、BMZ メニュー → IR の「BMS-IR Arena」のボタンと、モード選択の「アリーナ」です。開いたままは保存しません。次の起動では閉じています。
- モード選択の「アリーナ」を選ぶと、ボタンの「開く」と同じ処理（`ArenaSlot::enter_mode` → `open`）で接続し、選曲画面へ進みます。
  ログインしていない等で開けないときは、理由を出してモード選択に留まります。選ぶまでは何も作りません。
  `arena` feature が無いビルドでは「このビルドには入っていません」と出て選べません。
- モード選択へ戻る操作（Escape 長押し・クイックメニューの「モード選択へ」・E2/E4）では、どの選曲から戻っても開いている Arena を閉じます
  （「閉じる」と同じ処理）。モード選択に出ている間は何も動きません。
- 開いたあとに、プロファイルの切り替え・ルールの変更が起きたら、自動で閉じます（画面が変わったときに確かめます）。
- Cargo feature `arena`（既定 ON）を切ると、`bmz-bmsir-arena` はビルドされず、Arena のコードも UI も入りません。

```sh
# Arena なしのビルド（Linux の例。ほかの feature はそのまま）
cargo build -p bmz-player --no-default-features --features asio,pulseaudio,pipewire,experimental-coreaudio-ioproc
```

## 作り

| 場所 | 責務 |
|---|---|
| `crates/bmz-bmsir-arena/src/protocol.rs` | メッセージの型と JSON の読み書き、`passmd5` |
| `crates/bmz-bmsir-arena/src/session.rs` | 入出力を持たない状態機械（時刻は呼び出し側から渡す） |
| `crates/bmz-bmsir-arena/src/connection.rs` | 専用スレッド（tokio の current-thread + tokio-tungstenite）と window スレッド側のハンドル。**スレッドを作るのは `ArenaController::spawn` の 1 か所だけ** |
| `crates/bmz-bmsir-arena/src/lib.rs` | 接続先 URL、`hello` の組み立て |
| `crates/bmz-player/src/arena/` | 差し込み口 `ArenaSlot`。feature ON は `real.rs`、OFF は何もしない `stub.rs`。`chart_lookup.rs`（曲 DB を読み取りで引く。feature ON のみ） |
| `crates/bmz-player/src/ui/auxiliary_panels/arena.rs` | 選曲画面のルーム・推薦のパネル（開いて接続済みのとき）と、拒否の表示 |
| `crates/bmz-player/src/ui/bmsir_arena_panel.rs` | 「開く／閉じる」と接続状態の表示 |
| `crates/bmz-player/src/app/integrations.rs` | 画面が変わったときだけ `ArenaSlot::set_screen` / `close_if_stale` を呼ぶ |

`bmz-bmsir-arena` は `bmz-player` にも `bmz-gameplay` にも依存しません。ルール（`RuleMode`）、
BMS-IR のログイン、接続先を BMS-IR に限る確認（`fork_policy::ensure_arena_url_allowed`）は本体が行い、
結果だけを `bmz-bmsir-arena` に渡します。ゲームプレイのスレッド、スコアの保存、リプレイ、IR の provider、
G-BATTLE の区分には手を入れていません。

## B1 の範囲（B2-1 の範囲は後ろの節）

入るもの：ボタンで開く、`hello`、`ping` と時計合わせ、`state` の送信、20 秒の無通信での切断、再接続、
拒否・`replaced` の扱い、`arena_status` のレートと対戦数の表示。

入らないもの（後の段階）：ルーム、推薦、曲の受け渡し、同時スタート、`live` / `final`、結果、棄権（B2 以降）。

## 接続

| 項目 | 値 |
|---|---|
| 認証 | IR 設定の BMS-IR のログイン（プレイヤー ID とゲームトークン）を、開くときに 1 回読むだけです。Arena 用の保存場所はありません |
| ルール | プロファイルのルール。`Lr2Oraja` は `lr2`、`Beatoraja` は `oraja`。`NantokaMania`・`Dx` は Arena では使えません（開けません） |
| 接続先 | BMS-IR のホストだけ。本番は `wss://www.bms-ir.org/new/arena/ws/client`。ビルド時の `BMZ_BMS_IR_BASE_URL` で通常の IR を手元のサーバーへ向けたビルドでは、同じホストの `ws://…/new/arena/ws/client` になります。Arena 専用の上書きはありません |
| `hello` | `passmd5` はゲームトークンを UTF-8 にした MD5（小文字 16 進）。トークンそのものは送りません。`client_flavor` は `bmz-player`、`client_version` は `bmz-bmsir-0.1.0`、`build_hash` はビルドのコミット。`server_cpu_v1` は送りません |

| 場面 | 動き |
|---|---|
| `hello_ok` | 接続済みにして、`state` を送り、すぐに `ping` を送る |
| `ping` | 5 秒ごと。`pong` の往復の中間から、サーバー時刻との差を求める |
| 20 秒の無通信 | 切断して再接続（`hello_ok` の前も同じ） |
| 切断 | 5 秒後に再接続。最初の切断から 30 秒を過ぎたら 30 秒おきに再接続（サーバーが試合を保つのは 30 秒）。手元に試合が残っている間は 5 秒おきのまま |
| `protocol_mismatch` | 再接続しない。通信の版が合わないことと、最新版の確認を表示 |
| `unsupported_client`・`unsupported_build`・`unsupported_client_flavor` | 再接続しない。この版がサーバーでまだ許可されていないことと、最新版でも出る場合は運営者へ知らせることを表示 |
| `authentication_failed` | 再接続しない。IR 設定の確認を表示 |
| `client_flavor_conflict` | 再接続しない。理由を表示 |
| `replaced` | 自動では再接続しない。「再接続」ボタンで手動の再接続 |
| そのほかの `error` | 接続を保ったまま、`code` を 1 度だけ表示してログに残す |
| 知らないメッセージ | 無視してログに残す |

拒否されたときは、BMZ メニュー → IR の「BMS-IR Arena」に、拒否コードと BMZ のビルド識別子（コミット）の先頭 7 桁も表示します。
選曲画面（と結果画面）の Arena パネルにも、同じ理由・拒否コード・ビルド識別子・「再接続」を開いた状態で出します。
ログに残すのは、この 2 つだけです。プレイヤー ID、ゲームトークン、`passmd5` は画面にもログにも出しません。

`state` は画面が変わったとき（選曲 / 決定 / プレイ / 結果）と `hello_ok` の直後に送ります。
練習・AUTOPLAY・リプレイ・コースは、B1 では `play` として送ります（後の段階で区別します）。
`ready` は部屋がない B1 では常に `false` です。

## テスト

- `cargo test -p bmz-bmsir-arena`：プロトコル・状態機械・偽サーバー（テスト内の loopback）との接続。
- `cargo test -p bmz-player --lib -- arena fork_policy`：「閉じている箱は何も作らず、接続しない」、
  「開くと hello が届く／閉じるとスレッドが止まりソケットが閉じ、再接続もしない」、
  ログインなし・ナントカマニア・BMS-IR 以外の宛先では開けない、プロファイル・ルールの変更で閉じる。
- Arena なし：`cargo test -p bmz-player --lib --no-default-features --features asio,pulseaudio,pipewire,experimental-coreaudio-ioproc`。

## 手元で確かめる（実機・未確認）

1. BMZ を起動して選曲まで進め、Arena のサーバーへ何もつながらないこと（ログに接続の記録がなく、
   OS のスレッド一覧に `bmz-bmsir-arena` がないこと）。
2. BMS-IR にログインしていない状態で「Arena を開く」を押すと、「BMS-IR にログインしていません」と出て、スレッドができないこと。
3. BMS-IR にログインして「Arena を開く」を押し、サーバー側が BMZ を許可していれば「接続済み」になること。
   許可前なら「拒否されました。この版はまだサーバーで許可されていません。…」と、拒否コードとビルド識別子が出て、再接続を繰り返さないこと。
4. 選曲 → 曲を開始 → 結果、と進んでも、プレイとスコア保存が普通に動くこと。
5. 「Arena を閉じる」で接続が切れて「閉じています」になり、スレッドが消えること。

## 段階 B2-1：ルームと推薦

ルームの作成・入室、準備 OK、推薦、`chart` と `chart_check` までを入れました。曲の読み込み・`option_ready`・
`prepare`・`play_ready`・`start_at` までの待機は、次の「B2-2」の節です。項目名と型は
[ARENA_SERVER_MESSAGES.md](ARENA_SERVER_MESSAGES.md) を正とします。

### 閉じているときの扱い
- パネルは、開いて接続済みのときと、拒否されたとき（理由と「再接続」だけ）に出ます。閉じていれば何も描かず、何も作りません。
- 選曲画面の毎フレームの確認（カーソルの譜面を渡す・`chart_check` に答える）は、`ArenaSlot::is_open` が真のときだけです。
  閉じているときは、選曲の状態にも曲 DB にも触りません（テストあり）。
- `chart_check` に答えるスレッドは、確認が来たときだけ作る短いスレッドです（曲 DB は読み取りのみ）。

### 画面
選曲画面の右上に「Arena」のパネル（既定は折りたたみ）を出します。プレイ中・決定画面・結果画面には出ません。
パネルはゲームのキー入力を取りません（マウス操作）。

| 操作 | 送るもの |
|---|---|
| ルームを作る | `room_entry`（`match_mode="private"` と固定設定の全項目：`exscore`・`free`・`free`・`ln_mode=LN`・`allowed_play_modes=[7]` など） |
| ルームから抜ける | `queue_cancel` |
| コードで入る | `room_entry`（`room_code`、あれば `room_password`） |
| 準備 OK | `room_ready` と `state`（選曲画面で、ルームにいて、準備 OK のときだけ `ready=true`） |
| 選択中の譜面を推薦 | `chart_nominate`（`match_id`、`chart_hash`=MD5）。推薦の時間中に 1 回だけ |
| スキップ | `chart_nomination_skip` |
| （自動）候補の確認 | `chart_check`。手元の曲 DB の MD5 で引く。7KEY の譜面だけ `available=true` |

### 状態の扱い
- 試合 ID と段階で古い応答を捨てます。`chart_check` の答えは、その時点の候補（`match_id` と MD5）と同じときだけ送ります。
- `match_cancelled` / `match_released` で試合の状態を消し、準備 OK を外します（ルームは残ります）。
- 切断・`replaced`・拒否でルームと試合の状態を消します。再接続後に自動でルームへ戻る処理はありません（B3 で決めます）。
- 試合中は新しいルームへ入れません。
- ルームに入れなかったとき（`room_entry_failed`・`arena_disabled`）は、作成・入室の操作に戻り、パネルに理由の案内を出します。
  `room_entry_failed` はコードとパスワードの確認を、`arena_disabled` は Arena を開き直すように案内します（文は別。サーバーがこのコードを返すのは `arena_enabled=false` のクライアントが入室しようとしたときだけで、BMZ は常に `true` を送るので通常は出ません）。

## 段階 B2-2: オプションの確定と読み込み・開始

B2 の残りです。`option_select` から `start_at` まで、自分で曲を始めて READY で待つところまでを入れました。
`live` / `final` / `forfeit` の送信、ESC 等をふさぐ処理、結果の表示、再接続後にルームへ戻る処理は B3 です。

### 閉じているときの扱い
- 試合の処理（`sync_arena_play`）は、`ArenaSlot::is_open` が真のときだけ動きます。閉じているときは `arena_play` が残っていれば捨てるだけです。
- `arena_blocks_normal_start`・`arena_report_loaded`・`arena_start_gate`・`arena_play_abandoned` は、閉じている（または `arena_play` が無い）ときは何もせず、
  通常のプレイの流れそのままです。`effective_ln_policy_and_rule` は、コース → プロファイルの今までの決め方と同じ結果を返します。
- Arena なしのビルド（feature `arena` OFF）では、これらは何もしない版に置き換わります（`app/bmsir_arena_flow.rs` の末尾）。

### 流れ

| サーバー | BMZ の動き |
|---|---|
| `option_select` | パネルに「READY（今のオプションで送る）」を出す。選曲画面のオプション（1P / 2P の配置、FLIP）を `play_option` にして、変わるたびに保っておく |
| （READY を押す、または締め切りの 0.25 秒前） | `option_ready`（`play_option`、`play_mode`、`ln_mode`）。1 試合に 1 回 |
| `prepare` | 確定した `play_option` と `random_seed` で、自分で曲を始める（下記）。始められないときは `forfeit` |
| （読み込み完了） | `play_ready`（`totalnotes` は読み込んだセッションの採点対象ノーツ数）。READY の演出を待たずに送る |
| `start` | READY の最後で止まり、サーバー時刻が `start_at` に着いたフレームで音声の時計を始める |

`play_option` は `1P + 10 × 2P + 100 × FLIP`（`options.rs`）。H-RANDOM、ALL-SCR、RANDOM-EX、S-RANDOM-EX、F-RANDOM、MF-RANDOM は NORMAL、
BATTLE と BATTLE AS は Off として送ります。SP（7KEY）は 1 の位だけです。

### 曲を始める入口（`app/bmsir_arena_flow.rs`）

`prepare` を受けたフレームで、選曲または結果画面なら `start_chart_with_options` を呼びます。
リトライ・直接起動と同じ入口なので、プレロード、READY の演出、音声の開始、`gameplay` スレッドへの引き渡しは変えていません。
決定画面は通りません。

Arena の 1 曲で当てはめるものは、次の 2 か所だけに置きます。選曲画面のオプションやプロファイルは書き換えないので、
終わったときに戻す処理はありません（`arena_play` を捨てるだけです）。

1. **`PlayStartOptions`**（`crates/bmz-player/src/arena/options.rs` の `apply_arena_overrides`）：NORMAL セッション、AUTOPLAY・リプレイ・G-BATTLE なし、
   アシスト・キー数変換・Random Trainer・LN の変更なし、配置と FLIP は `play_option`、RANDOM の側の seed はサーバーの `random_seed`。
   ゲージ、HS、レーンカバー、表示は利用者の設定のままです。
2. **ルールと LN の方針**（`WinitApp::effective_ln_policy_and_rule`）：これまでコースだけが上書きしていた
   `(ln_policy_setting, rule_mode)` の 4 か所の重複を 1 つの関数にまとめ、コース → Arena → プロファイルの順にしました。
   Arena は `ruleset_profile` から `Lr2Oraja` / `Beatoraja`、LN は `ForceLn` です。スコアの identity はこの値から作られます。

`maybe_start_ready_phase`（`play_loop_flow.rs`）に 2 つの入口を足しています。

- 関数の先頭で `arena_report_loaded`：読み込みが終わったら `play_ready` を 1 回報告する（サーバーの `start_at` は最後の `play_ready` の 5 秒後なので、READY の演出の後ではなく先に送る）。
- 音声の開始（`running.start`）の直前で `arena_start_gate`：Arena の曲なら、`start` が来て、サーバー時刻（時計合わせの差を足した現在時刻）が `start_at` に着くまで待つ。
  待っている間は `practice_chart_zero_time` を消費しません。

そのほか、`match_reserved` から試合の終わりまでは、通常の曲の開始（決定画面へ進む入口 `begin_decide_for_chart`）をふさぎ、トーストを出します
（`block_next_selection`）。

### 限界と未確認

- `start_at` の精度は 1 フレーム分です（待ちの判定を描画フレームごとに行うため）。実測は B4 で行います。
- `start_at` に合わせるのは**曲の 0 秒**です（オペレーター決定 1、Arena oraja と同じ）。BMZ はスキンの `playstart` の分だけ
  曲の 0 秒より前に音声の時計を始めるので、READY を抜ける条件は次の3つがそろったときです：
  READY の演出が終わっている、`play_ready` を送信済み、サーバー時計 ≥ `start_at − playstart`（`arena::launch::may_leave_ready`）。
  READY の演出が `start_at` に間に合わなかったときは、終わった時点で始めます（その分、0 秒が遅れる）。
- `play_ready.totalnotes` は、読み込んだ譜面をその部屋の `ln_mode` で数えた値です（オペレーター決定 2）。LN の部屋は LN 1 本を 1、
  CN / HCN の部屋は始点と終点で 2 と数えます（`arena::options::arena_total_notes`）。`chart_check` の `totalnotes` はライブラリの値
  （LN 1 本 = 1）で、サーバーが照合するのは LN の部屋だけなので、そのままにしています。
- CN / HCN の部屋（`ln_mode` が `LN` 以外）と、7KEY 以外の試合は始められず、`forfeit` します。
- `prepare` の `rules.ruleset_profile` が無い・知らない値のときも始めません（推測で補いません）。
- 試合の途中で ESC 等で抜ける操作は、READY 中のものだけ `forfeit` に結びつけています。プレイ中の ESC は B3 です。
- 練習・AUTOPLAY・リプレイ・コースの `state` の区別と、`result` での `ready` は B3 です。

## 段階 B3: 試合の後半

`live` / `final`、送り直し、ロック、`forfeit`、結果・取り消し・棄権の表示、再接続後の復帰、`state` の区別を入れました。
項目名は [ARENA_SERVER_MESSAGES.md](ARENA_SERVER_MESSAGES.md) を正とします。

### 閉じているときの扱い
- `live` / `final` / ロック / `result_settled` の処理は、`ArenaSlot::is_open` のときだけ動きます。閉じているときは何もしません。
- 閉じているときの Arena の画面状態（`state`）の計算は、開いたときだけ行います。開いている間も、画面の種類が変わったときだけ送ります（`ArenaSlot::set_screen` が同じ値を送りません）。
- 対戦曲のロック（Escape 等の無効化）は、対戦曲の時計が始まった後だけです。閉じている、または対戦曲でないときは、通常のプレイの退出と同じです。

### `live` と `final`

| 項目 | 内容 |
|---|---|
| 値の出どころ | プレイ中は window スレッドが持つ描画スナップショット（`ex_score`、`past_notes`、判定の数、`max_combo`）。`final` は保存済みの `FinishedPlaySession.result`（クリア種別と採点）。ゲームプレイのスレッドには手を入れていません |
| `live` | 音声の時計が始まってから、`seq` を 1 から増やしながら 1 秒に 1 回まで。`final` の後は送らない |
| 保護 | 値は減らさない。`processed_notes` は `play_ready` の `totalnotes` まで。EX は処理数の 2 倍まで、新しいノーツ 1 つにつき 2 まで。`max_combo` は処理数まで（サーバーが `invalid_live` で捨てる条件。`arena/session.rs` の `PlayValues::clamped`） |
| `minbp` / `combo_break` | `minbp` は BAD + POOR + 空 POOR、`combo_break` は BAD + POOR（サーバーはこちらを BP に使う） |
| `play_option` / `play_mode` / `ln_mode` | `prepare` で確定した値（途中で変えない） |
| `final.state` | 最後まで遊んでクリア種別が 2 以上なら `complete`（`processed_notes` はノーツ数そのもの）。FAILED 状態で終わった、またはゲージが足りず FAILED のクリアで終わったら `hard_fail` と `clear_type=1`（サーバーはこの組み合わせ以外を拒否する） |
| `clear_type` | BMZ の `ClearType` の番号が beatoraja の番号と同じなので、そのまま送る |
| 結果の保存が失敗したとき | 本当のことが言えないので、`final` を作らず `forfeit` する |

### 送り直しと再接続

- `final` は `result`（または取り消し・棄権の確定）が来るまで覚えておく。接続が切れている間に曲が終わっても、再接続して `hello_ok` の
  `active_match_id` が同じ試合なら、`final`、`play_ready`（読み込み後で開始前のとき）、`state` の順に送る（仕様 3.6）。
  切断中に読み込みに失敗した（READY で抜けた）ときは、`play_ready` の代わりに `forfeit` を送る。
  サーバーが受け取り済みなら重複した `seq` は `invalid_final` で捨てられるだけで、試合は終わらない。
- 切れたときに残す試合は、`start` を受けた後・プレイ中・`final` 後、および `play_ready` 送信済みの読み込み。
  それ以外はサーバーが `match_reserved` ほかの写しを送り直す。残した試合に写し（`match_reserved`、`chart`、`prepare`、`option_select`、`start`）が
  もう一度来ても、曲は始め直さない（`prepare` が来ても `app/bmsir_arena_flow.rs` が同じ試合の曲を起動しない）。
- `hello_ok` の `active_match_id` が空、または別の試合なら、手元の試合を捨てる。
- つながらないままでも、最初の切断から 50 秒（サーバーが切断に気づくまでの最大 20 秒 + 試合を保つ 30 秒）で手元の試合を捨てる。
  曲の開始のふさぎと Escape 等のロックが解ける。遊んでいる曲は通常のプレイとして続き、ローカルのスコア保存も変わらない。
  表示は、読み込み中なら「試合から外されました」、開始待ち・プレイ中なら接続が戻らなかった棄権。曲が終わって結果待ちだった場合は、結果が分からないので何も出さない。
- ルーム：`arena_status.player.queue.room_code` を読み、サーバーにルームが残っていれば同じコードで画面に戻す。
  参加者の一覧は次の `room_status` で埋まる（再接続の直後には届かない。資料に再同期のメッセージがない）。サーバーに無ければ手元も消す。
- `match_resume`（`countdown` / `playing`）は、残した試合の `start_at` を更新するだけ。BMZ を終了して開き直した場合は、曲に戻れない
  （サーバーが切断として棄権にする）。

### ふさぐ操作と棄権

- 曲の時計が始まった後は、ESC、E2+E3、E1+E2 長押しなど、プレイを抜ける操作をすべてふさぎ、トーストを出す（`stop_play_like_escape` の入口）。
  READY までは抜けられる（抜けると `forfeit`）。
- 選曲画面のパネルの「棄権する」で `forfeit`（`final` を作る前まで）。BMZ を閉じたときも、試合中なら `forfeit` を送ってから閉じる。
- 起こらないはずの「プレイ中に `final` なしで選曲に戻る」は、`state` の前に `forfeit` を送る。
  なお、資料では `forfeit` に `reason` 項目が無いので送っていない（仕様書の `reason` は付けない）。
- 試合中（`match_reserved` から終わりまで）は、決定画面・練習・AUTOPLAY・リプレイ・コース・結果画面の再挑戦の開始をふさぎ、トーストを出す
  （`arena_blocks_normal_start`）。コースの途中の次の曲への進み方には入れていない（試合の前に始めたコースを壊さないため）。

### `state` と `ready`

| BMZ の場面 | `state` |
|---|---|
| 選曲 / 決定 | `select` / `decide` |
| 通常の手動プレイ（G-BATTLE も） | `play` |
| コースのプレイと結果 | `course` |
| PRACTICE | `practice` |
| AUTOPLAY、AUTOPLAY BATTLE | `autoplay` |
| リプレイ再生 | `replay` |
| 単曲の結果 | `result` |

`ready` はルームで準備 OK を押しているときだけ、`select` では常に、`result` では通常の IR 送信（Sending → Done。IR の設定が無ければ最初から）が
終わってから `true`。ほかの場面は `false`。サーバーは `select` のときだけ `ready` を読むので、`result` の値は仕様どおりに送る分で、サーバーには効かない。
`result` で準備 OK の要求は消さない（ルームに残っているため）。サーバーは試合後に `ready` を戻すので、結果が選曲画面で届いたときは `state` をもう一度送る。取り消し・外された・棄権の確定では消す。

### 表示

選曲画面と結果画面の Arena パネルに出す：段階（プレイ中、プレイ終了・結果待ち）、全員の進み具合（`live` の写し）、結果（順位・名前・EX・クリア、
棄権は `DNF`）、取り消しの理由（資料にある理由のコード付き、知らない理由は「取り消されました」だけ）、棄権の確定、ルームの解散・追放。

### 未確認・しなかったこと

- `chat_history` の要素、`chat_send` の応答、`chart` の追加キーは資料でも未確認なので読んでいない。
- `force_end_vote`（強制終了）、`result.series`、`return_to_select_at`（BO2）は土台の範囲外。
- 実サーバーでの `live` / `final` の受け付け、READY 後の `start_at` の精度、RANDOM の並びの一致は実機で確認していない（B4）。
- `final` の `processed_notes`（`complete`）は `play_ready` の `totalnotes` と同じ基準（LN 1 本 = 1、CN/HCN = 2）。CN/HCN の部屋は始められないので、この基準は LN の部屋でしか試せていない。

## 段階 B4：仕上げ

B1〜B3 を `ARENA_SERVER_MESSAGES.md` と突き合わせて、次を直しました（すべてテスト付き。`crates/bmz-bmsir-arena/src/live_final_tests.rs`）。

| 直したもの | 内容 |
|---|---|
| 取り消し理由の文面 | `match_cancelled.reason` の 9 件（`not_enough_players_with_chart`、`load_timeout`、`loaded_longnote_contract_mismatch`、`not_enough_ready_players`、`not_enough_option_ready_players`、`not_enough_connected_players`、`not_enough_players_after_withdrawal`、`reservation_timeout`、`server_fault`）を、コードではなく 6 言語の文で出す。資料にあってもこの 9 件に無い理由と、知らない理由は、汎用の「試合が取り消されました」 |
| 古いメッセージ | `match_cancelled` / `match_released` は `match_id` を読み、今の試合と違えば無視する（遅れて届いた別の試合の通知で、今の試合を消さない） |
| `match_resume` | `state=playing` も受ける。長く切れて `start` を逃しても、`start_at` が過去なので READY が止まらず始まる |
| 読み込み中の再接続 | `prepare` を受けて読み込みを始めた試合は、`play_ready` の前でも再接続をまたいで残す（捨てると、手元の READY が開始待ちなしで進んでしまう）。切断中に読み込みが終わったら、再接続後に `play_ready` を送る。app がまだ取っていない `prepare` も残す |
| `live` の早送り | `start_at` の 1 秒前までは送らない（サーバーは 2 秒より前を `too_early` にする。`playstart` が長いスキンで起きうる） |

見直して直さなかったもの（資料に無い、または影響が小さいため）。最初の 2 つは、オペレーターの決定で対応済み：

- `room_disbanded` に `match_id` が付いている（試合中）ときは、試合の取り消し（`private_room_disbanded`）として扱う。ESC などのロックを外し、曲は通常のプレイとして続ける。`final` の送り直しは消す。
- `forfeit_accepted` の理由と再推薦の理由（`retry_reason`、`chart_missing`）は、6 言語の短い文で表示する。知らない理由は汎用の文。
- 選曲画面のオプション（`play_option`）は、前の試合の値が次の試合の `option_ready` に残りうる（app が各試合のオプション選択で必ず送り直すため、通常は問題にならない）。

環境依存の失敗（外部スキンの素材が無い、OS の言語、`storage::scan`）は main と同じ 33 件で、増えていません。

### できないこと（Arena の範囲）

- CN / HCN の部屋（始められず `forfeit`）、レート戦、7KEY 以外、固定設定以外のルーム（シリーズ戦・`rotate` / `host` の推薦・`custom` の譜面範囲）。
- 観戦、チャット、ホストの操作（キック・解散・移譲）、強制終了の投票、`result.series`。
- Arena oraja との対戦（BMZ 同士だけ）。BMZ を終了して開き直したあとの試合への復帰。
- 本番での確認。BMS-IR 側の許可リストへの追加（オペレーターが行う）と、実機・実サーバーの確認はこれからです（[手順](ARENA_MANUAL_TEST.md)）。

