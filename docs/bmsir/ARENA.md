# BMS-IR Arena（別 crate `bmz-arena`・段階 B1：接続の土台）

このフォークは、BMS-IR の対戦サービス Arena に接続できます。
仕様の全体は [SPEC_ARENA_FOUNDATION.md](SPEC_ARENA_FOUNDATION.md)、運用上の決定は [README](README.md) にあります。
ここでは、作りと、段階 B1（接続の土台）で入っている範囲、手元での確かめ方をまとめます。

## 一番大事な条件：使っていないときは何も動かない

Arena oraja は使わないときも動いていて重いのが問題でした。BMZ の Arena は、**利用者が開くまで何も動きません**。

| 状態 | 動いているもの |
|---|---|
| 閉じている（起動直後・既定） | **なし**。スレッド・tokio の runtime・ソケット・タイマー・チャンネルを作りません。BMS-IR のログイン情報（keyring）も読みません。毎フレームの処理もありません。`ArenaSlot` が `None` を 1 つ持つだけです |
| 開いている | `bmz-arena` の接続スレッド 1 本（tokio の current-thread）。画面が変わったときだけ、本体から `state` を伝えます |
| 閉じる | スレッドへ停止を伝えて、ソケットを閉じます（本体は待ちません）。終了時だけスレッドの終わりまで待ちます |

- 「開く／閉じる」は、BMZ メニュー → IR の「BMS-IR Arena」のボタンだけです。開いたままは保存しません。次の起動では閉じています。
- 開いたあとに、プロファイルの切り替え・ルールの変更が起きたら、自動で閉じます（画面が変わったときに確かめます）。
- Cargo feature `arena`（既定 ON）を切ると、`bmz-arena` はビルドされず、Arena のコードも UI も入りません。

```sh
# Arena なしのビルド（Linux の例。ほかの feature はそのまま）
cargo build -p bmz-player --no-default-features --features asio,pulseaudio,pipewire,experimental-coreaudio-ioproc
```

## 作り

| 場所 | 責務 |
|---|---|
| `crates/bmz-arena/src/protocol.rs` | メッセージの型と JSON の読み書き、`passmd5` |
| `crates/bmz-arena/src/session.rs` | 入出力を持たない状態機械（時刻は呼び出し側から渡す） |
| `crates/bmz-arena/src/connection.rs` | 専用スレッド（tokio の current-thread + tokio-tungstenite）と window スレッド側のハンドル。**スレッドを作るのは `ArenaController::spawn` の 1 か所だけ** |
| `crates/bmz-arena/src/lib.rs` | 接続先 URL、`hello` の組み立て |
| `crates/bmz-player/src/arena/` | 差し込み口 `ArenaSlot`。feature ON は `real.rs`、OFF は何もしない `stub.rs`。`chart_lookup.rs`（曲 DB を読み取りで引く。feature ON のみ） |
| `crates/bmz-player/src/ui/auxiliary_panels/arena.rs` | 選曲画面のルーム・推薦のパネル（開いて接続済みのときだけ） |
| `crates/bmz-player/src/ui/arena_panel.rs` | 「開く／閉じる」と接続状態の表示 |
| `crates/bmz-player/src/app/integrations.rs` | 画面が変わったときだけ `ArenaSlot::set_screen` / `close_if_stale` を呼ぶ |

`bmz-arena` は `bmz-player` にも `bmz-gameplay` にも依存しません。ルール（`RuleMode`）、
BMS-IR のログイン、接続先を BMS-IR に限る確認（`fork_policy::ensure_arena_url_allowed`）は本体が行い、
結果だけを `bmz-arena` に渡します。ゲームプレイのスレッド、スコアの保存、リプレイ、IR の provider、
G-BATTLE の区分には手を入れていません。

## B1 の範囲（B2-1 の範囲は後ろの節）

入るもの：ボタンで開く、`hello`、`ping` と時計合わせ、`state` の送信、20 秒の無通信での切断、再接続、
拒否・`replaced` の扱い、`arena_status` のレートと対戦数の表示。

入らないもの（後の段階）：ルーム、推薦、曲の受け渡し、同時スタート、`live` / `final`、結果、棄権（B2 以降）。

## 接続

| 項目 | 値 |
|---|---|
| 認証 | IR 設定の BMS-IR のログイン（プレイヤー ID とゲームトークン）を、開くときに 1 回読むだけです。Arena 用の保存場所はありません |
| ルール | プロファイルのルール。`Lr2Oraja` は `lr2`、`Beatoraja` は `oraja`。`Dx` は Arena では使えません（開けません） |
| 接続先 | BMS-IR のホストだけ。本番は `wss://www.bms-ir.org/new/arena/ws/client`。ビルド時の `BMZ_BMS_IR_BASE_URL` で通常の IR を手元のサーバーへ向けたビルドでは、同じホストの `ws://…/new/arena/ws/client` になります。Arena 専用の上書きはありません |
| `hello` | `passmd5` はゲームトークンを UTF-8 にした MD5（小文字 16 進）。トークンそのものは送りません。`client_flavor` は `bmz-player`、`client_version` は `bmz-bmsir-0.1.0`、`build_hash` はビルドのコミット。`server_cpu_v1` は送りません |

| 場面 | 動き |
|---|---|
| `hello_ok` | 接続済みにして、`state` を送り、すぐに `ping` を送る |
| `ping` | 5 秒ごと。`pong` の往復の中間から、サーバー時刻との差を求める |
| 20 秒の無通信 | 切断して再接続（`hello_ok` の前も同じ） |
| 切断 | 5 秒後に再接続。最初の切断から 30 秒を過ぎたら 30 秒おきに再接続（サーバーが試合を保つのは 30 秒） |
| `protocol_mismatch` など版の拒否 | 再接続しない。「更新が必要」と表示 |
| `authentication_failed` | 再接続しない。IR 設定の確認を表示 |
| `client_flavor_conflict` | 再接続しない。理由を表示 |
| `replaced` | 自動では再接続しない。「再接続」ボタンで手動の再接続 |
| そのほかの `error` | 接続を保ったまま、`code` を 1 度だけ表示してログに残す |
| 知らないメッセージ | 無視してログに残す |

`state` は画面が変わったとき（選曲 / 決定 / プレイ / 結果）と `hello_ok` の直後に送ります。
練習・AUTOPLAY・リプレイ・コースは、B1 では `play` として送ります（後の段階で区別します）。
`ready` は部屋がない B1 では常に `false` です。

## テスト

- `cargo test -p bmz-arena`：プロトコル・状態機械・偽サーバー（テスト内の loopback）との接続。
- `cargo test -p bmz-player --lib -- arena fork_policy`：「閉じている箱は何も作らず、接続しない」、
  「開くと hello が届く／閉じるとスレッドが止まりソケットが閉じ、再接続もしない」、
  ログインなし・DX・BMS-IR 以外の宛先では開けない、プロファイル・ルールの変更で閉じる。
- Arena なし：`cargo test -p bmz-player --lib --no-default-features --features asio,pulseaudio,pipewire,experimental-coreaudio-ioproc`。

## 手元で確かめる（実機・未確認）

1. BMZ を起動して選曲まで進め、Arena のサーバーへ何もつながらないこと（ログに接続の記録がなく、
   OS のスレッド一覧に `bmz-arena` がないこと）。
2. BMS-IR にログインしていない状態で「Arena を開く」を押すと、「BMS-IR にログインしていません」と出て、スレッドができないこと。
3. BMS-IR にログインして「Arena を開く」を押し、サーバー側が BMZ を許可していれば「接続済み」になること。
   許可前なら「拒否されました。このビルドは更新が必要です」になり、再接続を繰り返さないこと。
4. 選曲 → 曲を開始 → 結果、と進んでも、プレイとスコア保存が普通に動くこと。
5. 「Arena を閉じる」で接続が切れて「閉じています」になり、スレッドが消えること。

## 段階 B2-1：ルームと推薦

ルームの作成・入室、準備 OK、推薦、`chart` と `chart_check` までを入れました。曲の読み込み・`option_ready`・
`prepare`・`play_ready`・`start_at` までの待機は、次の「B2-2」の節です。項目名と型は
[ARENA_SERVER_MESSAGES.md](ARENA_SERVER_MESSAGES.md) を正とします。

### 閉じているときの扱い
- パネルは、開いて接続済みのときだけ出ます。閉じていれば何も描かず、何も作りません。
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


