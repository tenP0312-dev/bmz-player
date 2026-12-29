# BMS-IR 専用化（外部通信の一覧と判断）

このフォークのビルドは、BMS-IR 以外の IR・オンラインサービスへ何も送らず、接続もしません（[README](README.md) 決定 1）。
実装は `crates/bmz-player/src/fork_policy.rs` に集めています。設定ファイルでは戻せません。

## 外部通信の一覧と判断

| 通信 | 場所 | 判断 | 理由・方法 |
|---|---|---|---|
| BMS-IR（接続・ログイン・スコア送信・ランキング・ライバル・表・履歴） | `ir/bms_ir.rs` | 残す | 従来どおり。origin はビルド時に固定済み |
| BMS-IR 新規登録（規約の取得・`register`） | `ir/bms_ir/register.rs`、`ui/ir_state.rs`、`ir_cmd/auth.rs` | 押したときだけ | 利用者が「規約を読み込む」「登録してログイン」を押す（CLI は `ir register`）まで何も送らない。宛先は BMS-IR の固定 origin のみで、HTTPS 以外へはパスワードを送らない。パスワードは保存・ログ出力しない（[IR](../ir.md#bms-irの新規登録)） |
| BMS-IR Arena（WebSocket） | `crates/bmz-bmsir-arena`、`arena/` | 開いたときだけ | 利用者が「Arena を開く」を押すまで何も接続しない。宛先は `ensure_arena_url_allowed` が BMS-IR の origin に限る（[Arena](ARENA.md)） |
| BMZ 公式 IR | `ir/bmz_official.rs` | 止める | クライアント生成時に BMS-IR 以外の origin を拒否（`ensure_ir_origin_allowed`）。provider 一覧からも除外 |
| rianIR | `ir/rian_ir*` | 止める | 同上 |
| Bokutachi | `ir/bokutachi/` | 止める | `BokutachiClient::new` で BMS-IR 以外の origin を拒否。provider 一覧からも除外（本家で後から追加された接続） |
| カスタム IR provider | 設定 UI・`ir login` | 止める | 一覧は BMS-IR の 1 枠のみ。追加・種別選択の UI を外し、`ir login` は BMS-IR 以外を拒否（既定も `bms-ir`） |
| 本家のリリース確認・更新ダウンロード（GitHub `hyrorre/bmz-player`） | `update.rs` | 止める | `ONLINE_UPDATES_ENABLED = false`。確認・ダウンロードの入口で終了。手動確認は「無効」と表示 |
| Discord Rich Presence | `discord_presence.rs` | 止める | 曲名等を Discord へ公開するため。`DISCORD_PRESENCE_ENABLED = false` |
| 難易度表の取得 | `difficulty_table.rs` | 残す | ユーザーが登録した公開 URL への GET のみ。プレイヤーデータを含まない |
| 曲・差分ダウンロード | `song_download*` | 残す | ユーザー操作による公開 URL への GET のみ。プレイヤーデータを含まない |
| OBS WebSocket | `obs*` | 残す | ユーザーが指定する OBS（通常は localhost）。外部サービスではない |
| Viewer IPC | `viewer_ipc.rs` | 残す | ローカルの TCP/IPC のみ |
| スキンの Lua HTTP | `bmz-skin` | 元から無効 | `lua_disabled_http` のとおり |
| テレメトリ | — | 該当なし | 該当するコード・依存は見つからなかった |

## 設定への影響

- 既存プロファイルの BMZ IR / rianIR / カスタム provider は、読み込み時にメモリ上から外れ、次の保存でファイルからも消えます。
  `primary_provider` が外れた provider を指していれば空にします。
- 外れた provider の認証情報ファイルはディスクに残りますが、読まれません（削除はしません）。
- 本家のコードへ戻すときは、`fork_policy.rs` の 2 定数、`normalize_builtin_providers`、2 つのクライアント生成のゲート、設定 UI の provider 行を戻します。

## 手元で確かめる手順

1. `cargo run -p bmz-player`。設定の IR 画面に provider が BMS-IR の 1 枠だけ出ること、「プロバイダー追加」がないこと。
2. 手動の更新確認が「無効」と表示され、Discord を有効にしても何も起きないこと。
3. BMS-IR にログインし、スコア送信とランキング取得が従来どおり動くこと。
4. `bmz-player ir login --provider rian-ir ...` が `only BMS-IR can be used` で失敗すること。
5. 新規登録（運営者が実機で確認する手順）: 設定の IR の「新しく登録」（または設定フォルダの IR の行）で名前・パスワード・確認を入れ、規約を読み込んで同意し、「登録してログイン」を押す。ログインの状態になり、起動し直してもログインしたままで、ログアウトで外れること。
