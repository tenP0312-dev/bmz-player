# 設定の置き場所 棚卸し表（2026-12-06）

[2026-12-06-settings-inventory.md](2026-12-06-settings-inventory.md) の付表です。調査時点は `main` の `62641b3`（#129）です。コードは変更していません。

## 読み方

| 記号 | 意味 |
|---|---|
| 置き場所 M | BMZ メニュー（F1。`ui/settings_navigation.rs` の `SettingsPage`） |
| 置き場所 F | 選曲画面の「設定」フォルダ（`screens/settings_model.rs` と `screens/settings_library.rs`） |
| 置き場所 O | 選曲のオプションパネル（E1 / E2 / E1+E2 hold。`select_detail_options.rs` のカタログと[操作方法](../../docs/controls.md#鍵盤での操作7k--14k)） |
| 置き場所 Q | クイックメニュー（E4 短押し。`app/quick_menu/registry.rs`） |
| 置き場所 C | CLI（[cli-overrides.md](../../docs/cli-overrides.md)）。保存せず、その起動だけ上書きします |
| 保存先 本体 | app config（`data/config.toml`）。プロファイルを切り替えても変わりません |
| 保存先 P | プロファイル（`profile.toml`。プロファイルごと）。`[ ]` は TOML のセクション名です |
| reg | `S` = `settings_registry`（`SettingsEntryId`）、`A` = `app_settings_registry`（`AppSettingsEntryId`）、`T` = フォルダ専用の行（`SettingsToggle` / `SettingsChoiceTarget` / `SettingsActionKind`。registry には載らない）、`×` = どちらにも無い |
| 説明 | `ⓘ` = BMZ メニューの ⓘ ボタン、`小` = ページ内の小さい説明文、`×` = 無し。F 列の説明は、F の行が持つ説明文（`description_key` / `description`）の有無です |

F の説明文は、registry 項目（`S` / `A`）と `T` の行がすべて持っています。BMZ メニューで ⓘ が出るのは約20項目だけです。

## 1. プレイ（プロファイル）

| 項目 | 置き場所 | 本体/P | 保存先 | reg | 説明 M / F | 重複・不一致 |
|---|---|---|---|---|---|---|
| ルール（RULE MODE）と判定プラグイン | M プレイ / F プレイ / C `--judge` | P | `[play] rule_mode`, `judge_plugin` | S（2項目） | × / ○ | F は2項目を1行「判定」にまとめる。M は2つのプルダウン |
| LN モード（LN MODE） | M プレイ / F プレイ / O 詳細 / C `--ln-policy` | P | `[play] ln_mode_policy` | S | × / ○ | |
| ゲージ（GAUGE） | M プレイ / F プレイ / O 通常 / C `--gauge` | P | `[play] gauge` | S | × / ○ | |
| GAUGE SHIFT（`gauge_auto_shift`） | M / F / O 詳細 / C `--gas` | P | `[play] gauge_auto_shift` | S | ⓘ / ○ | |
| GAS BOTTOM（`bottom_shiftable_gauge`） | M / F / O 詳細 / C `--gas-bottom` | P | `[play] bottom_shiftable_gauge` | S | × / ○ | M のラベルは「GAS minimum gauge」（`profile-play-gas-floor`）、F・registry は「GAS BOTTOM」。名前が違う |
| RANDOM / RANDOM 2P | M / F / O 通常 / C `--arrange`, `--arrange-2p` | P | `[play] random`, `random2` | S（2項目） | × / ○ | |
| DP OPTION | M / F / O 通常 / C `--double-option` | P | `[play] double_option` | S | × / ○ | |
| HS-FIX | M / F / O 通常 / C `--hs-fix` | P | `[play] hs_fix` | S | × / ○ | |
| TARGET | M / F / O 通常 | P | `[play] target` | S | × / ○ | |
| BGA / BGA FIT | M / F / O 詳細 / C `--bga` | P | `[play] bga`, `bga_expand` | S（2項目） | × / ○ | O と C は BGA のみ。BGA FIT は O に無い |
| SESSION MODE | M / F / O 通常 | P | `[play] session_mode`（旧 `auto_play`） | S | ⓘ / ○ | |
| S-RANDOM CORRECTION / KEY CONVERSION | M / F | P | `[play] s_random_correction`, `key_mode_conversion` | S（2項目） | × / ○ | |
| 7K→9K の3項目 | M（変換が 9K のときだけ出る）/ F（フォルダ） | P | `[play] seven_to_nine_*` | S（3項目） | × / ○ | |
| ASSIST の各スイッチ（EXPAND JUDGE ほか9項目） | M「ASSIST / MODIFIERS」/ F（ASSIST フォルダ）/ O アシスト・詳細 / C `--mark-note`, `--judge-area`, `--auto-scratch` | P | `[play.assist]`, `[play] hide_auto_scratch_notes` | S | 一部 ⓘ / ○ | M のラベルは英語の直書き。AUTO SCRATCH だけ O にも出る |
| ASSIST の数値（SCROLL / LONGNOTE RATE、EXTRA NOTE など6項目） | M / F（ASSIST NOTE フォルダ） | P | `[play.assist] scroll_*`, `long_note_rate`, `extra_note_*` | S | 一部 ⓘ / ○ | |
| FREQ / FREQ AUDIO | M / F（ASSIST NOTE）/ O 詳細（FREQ のみ） | P | `[play] freq_semitones`, `freq_audio_mode` | S | ⓘ / ○ | 名前は ASSIST の下だが、ASSIST の設定ではない |
| ASSIST の判定幅（KEY / SCRATCH の PGREAT・GREAT・GOOD、LN MARGIN の7項目） | M（EXPAND JUDGE が ON のときだけ）/ F（ASSIST JUDGE） | P | `[play.assist] *_rate`, `long_note_margin_rate` | S（7項目） | × / ○ | |
| MISSLAYER 表示時間 / MISSLAYER GOOD CLEAR | M / F | P | `[play] misslayer_duration_ms`, `hide_misslayer_on_good` | S（2項目） | × / ○ | |
| RESULT WAIT / MISS KEYSOUND | M / F | P | `[play] wait_all_notes_result`, `play_keysound_on_miss` | S（2項目） | ⓘ / ○ | |
| NOTE RETENTION / READY FIRST NOTES / ONE BASS / LN TAIL CAP / GUIDE SE | M / F / C（`--show-ln-tail-cap`, `--guide-se`） | P | `[play]` 同名 | S（5項目） | × / ○ | |
| SHOW HIDDEN NOTES | M（表示セクション）/ F（表示）/ C `--show-invisible-notes` | P | `[play] show_hidden_notes` | S | ⓘ / ○ | M は「表示」セクション、F は「プレイ」フォルダ |
| PLAY EXIT HOLD | M / F | P | `[play] play_exit_hold_ms` | S | × / ○ | **選曲の「Escape 長押し」（`select.exit_hold_ms`）と名前が近い**（下の選曲を参照） |
| 再生位置の移動操作（`playback_seek_controls`） | M のみ | P | `[play] playback_seek_controls` | × | 小 / - | F に無い |
| 判定アルゴリズム（JUDGE ALGO） | M プレイ（判定）/ F 判定 / O 詳細 | P | `[judge] judge_algorithm` | S | × / ○ | |
| INPUT OFFSET / VISUAL OFFSET | M / F 判定 / O 詳細（VISUAL のみ。キーモード別） | P | `[judge] input_offset_us`, `visual_offset_us` | S（2項目） | ⓘ / ○ | -500〜500 ms で M・F は一致。O の VISUAL はキーモード別の値 |
| AUTO ADJUST（`visual_offset_auto_adjust`） | M / F / O 詳細 | P | `[judge] visual_offset_auto_adjust` | S | × / ○ | |
| FAST/SLOW 表示（範囲・しきい値） | M / F 判定 | P | `[judge] fast_slow_display_*` | S（2項目） | ⓘ / ○ | |
| リプレイ自動保存と4スロット規則 | M プレイ（リプレイ）/ F リプレイ / Q（リザルトでスロット保存。設定ではなく操作） | P | `[replay] auto_save`, `slot_rules` | S（5項目） | × / ○ | |

## 2. 表示・レーン（プロファイル）

プロファイルの `[lane]` です。キーモード別の値は `[play_mode.<key>]` にも保存します。

| 項目 | 置き場所 | 本体/P | 保存先 | reg | 説明 M / F | 重複・不一致 |
|---|---|---|---|---|---|---|
| HS CONFIG（Normal / Classic / Floating など） | M プレイ（表示）/ F 表示 / O 詳細 | P | `[lane]` + `[play_mode]` | S | × / ○ | **M は「プレイ」ページの「表示」セクション。F のフォルダ名は「表示」で、BMZ メニューの「映像」（ウィンドウ設定）とは別物** |
| NORMAL HS / CLASSIC HS / 各 STEP / HS CHANGE / RATIO | M / F / C `--hispeed` | P | `[lane] hispeed`, `normal_hispeed_level`, `classic_hispeed_step`, `floating_hispeed_step`, `hispeed_change_*` | S（6項目） | × / ○ | HS 方式によって表示する項目が変わる（`visible_for_hispeed_config`）。M と F で同じ条件 |
| GREEN NO. / DURATION / HS AUTO ADJUST | M / F / O 詳細・O 3パネルの E1+E2 / C `--green-number` | P | `[lane] target_green_number`, `hispeed_auto_adjust` | S（3項目） | × / ○ | |
| SUDDEN+ / LIFT / HIDDEN+（有効と量） | M / F / O 詳細（1項目にまとめた `lane-cover`） | P | `[lane] sudden`, `lift`, `hidden`, `[play] lane_effect` | S（6項目） | × / ○ | **O は3つを1項目（ビット集合）にまとめている**。M・F は6項目 |
| CONSTANT / CONSTANT FADE | M / F / O 詳細（CONSTANT のみ） | P | `[lane] constant_enabled`, `constant_fade_ms` | S（2項目） | × / ○ | |
| HS ANIMATION | M / F | P | `[lane] hispeed_transition_ms` | S | ⓘ / ○ | |
| E2+KEY GREEN INVERT | M / F | P | `[input] invert_e2_key_green_number` | S | ⓘ / ○ | **「入力」の `[input]` に保存するが、M・F とも表示セクションに置く** |
| 8K の KEY 別 HS 方向（8項目） | F キーコンフィグの 8K フォルダのみ | P | `[lane]` の8Kキー別方向 | S（8項目） | - / ○ | **M に無い。F では「表示」ではなくキー設定の中にある** |

## 3. 音量・音（プロファイルと本体）

| 項目 | 置き場所 | 本体/P | 保存先 | reg | 説明 M / F | 重複・不一致 |
|---|---|---|---|---|---|---|
| NORMALIZE / SYS BGM NORM | M 音声（音量）/ F 音量 | P | `[audio_mix] normalize_*` | S（2項目） | × / ○ | |
| MASTER / KEY / BGM / PREVIEW / SYS BGM / SYS SE | M / F | P | `[audio_mix] *_volume` | S（6項目） | × / ○ | |
| SONG PREVIEW（プレビューのモード） | M / F | P | `[audio_mix] song_preview_mode` | S | × / ○ | |
| AUTO KEYSOUND（空押し・地雷のキー音を含む3項目） | M のみ | P | `[audio_mix] auto_keysound`, `_fallback`, `_mine` | S（3項目。ID はあるが一覧に載っていない） | × / ○（説明文は定義済み） | **F の音量フォルダに出ない**（`VOLUME_ENTRIES` に無い）。[settings.md](../../docs/settings.md) の音量フォルダの説明は「キー音の自動再生」を含むと書いており、実装と食い違う |
| システム音の差し替えフォルダ（BGM / SE / 既定） | M 音声（システム音）のみ | P | `[system_sound] bgm_dir`, `se_dir`, `default_sound_dir` | × | × / - | F に無い |
| 音声バックエンド・出力モード | M 音声 / F 音声 | 本体 | `[audio] backend`, `output_mode` | A（2項目） | × / ○ | 出力モードは WASAPI のときだけ出る（M・F 共通） |
| サンプルレート・バッファ（モード・サイズ） | M / F | 本体 | `[audio] sample_rate(_mode)`, `buffer_size(_mode)` | A（4項目） | × / ○ | M のバッファは16〜4096 のスライダー＋プリセット、F は16刻み。範囲は同じ |
| 出力デバイス / ASIO ドライバ / 出力チャンネル | M / F | 本体 | `[audio] output_device`, `asio_driver`, `output_channel_pair` | A（3項目） | × / ○ | |
| 「適用」（音声出力を開き直す） | M / F | - | - | T（`ApplyAudioSettings`） | - | |

## 4. 映像・UI

| 項目 | 置き場所 | 本体/P | 保存先 | reg | 説明 M / F | 重複・不一致 |
|---|---|---|---|---|---|---|
| ウィンドウモード・幅・高さ・内部解像度・モニター | M 映像 / F 映像 / C `--window-mode`, `--window-size`, `--monitor` | 本体 | `[video] mode`, `width`, `height`, `internal_resolution`, `monitor_name` | A（5項目） | 内部解像度のみ ⓘ / ○ | F のフォルダ名「映像」と、プレイ設定の F「表示」を取り違えやすい |
| VSYNC / FRAME LATENCY / TARGET FPS / BACKGROUND FPS | M / F | 本体 | `[video] vsync_mode`, `frame_latency_mode`, `target_fps`, `frame_limit_in_background` | A（4項目） | × / ○ | |
| レンダラー | M / F / C `--renderer` | 本体 | `[video] renderer` | A | × / ○ | |
| 言語 | M 一般 / F UI | P | `[ui] language` | S | × / ○ | **本体共通に見えるが、プロファイルごと**。プロファイルを切り替えると言語が変わる |
| UI 倍率 | M 一般 / F UI | P | `[ui] scale_percent` | S | × / ○ | 同上 |
| FPS 表示（SHOW FPS） | **M 一般** と **M 映像** の両方 / F UI | P | `[ui] show_fps` | S | × / ○ | **M で2か所に同じ値のチェックボックスがある**（`ui/profile_panel/sections/ui.rs:42`、`ui/settings_panel/audio_video.rs:352`）。保存先はプロファイル |

## 5. 入力

| 項目 | 置き場所 | 本体/P | 保存先 | reg | 説明 M / F | 重複・不一致 |
|---|---|---|---|---|---|---|
| 選曲入力デバイス（SELECT INPUT DEVICE） | M 入力デバイス / F 入力 | P | `[input] select_input_mode` | S | 小 / ○ | |
| アナログ皿（1P / 2P の有効・感度・停止しきい値） | M / F | P | `[input] gamepad1`, `gamepad2` の `analog_scratch*` | S（6項目） | × / ○ | M は1P・2Pを同じ並びで出す |
| ANALOG SCROLL | F のみ | P | `[input] analog_ticks_per_scroll` | S | - / ○ | **M に無い**（`ui/` に `analog_ticks_per_scroll` の参照が無いことを確認） |
| LANE COVER STEP / HOLD DELAY / HOLD STEP / WHEEL STEP | F のみ | P | `[input] lane_cover_*` | S（4項目） | - / ○ | **M に無い** |
| KEYBOARD BOUNCE / CONTROLLER BOUNCE | M / F | P | `[input] keyboard_release_bounce_ms`, `controller_release_bounce_ms` | S（2項目） | × / ○ | |
| キーボードのバックエンド | M / F | 本体 | `[input] backend` | A | × / ○ | |
| コントローラーのバックエンド | M / F | 本体 | `[input] gamepad_backend` | A | ⓘ / ○ | |
| キーボード入力 ON / OFF | M / F | 本体 | `[input] keyboard_enabled` | A | × / ○ | |
| コントローラー入力 ON / OFF | M のみ | 本体 | `[input] gamepad_enabled` | × | × / - | **F に意図的に置かない**（コントローラーだけで元に戻せなくなるため） |
| 1P / 2P コントローラーの割り当て・自動割り当て・入れ替え・解除 | M / F | 本体 | `[input] gamepad_slot_device_ids` | T（`GamepadSlot` と3つの `SettingsActionKind`） | × / ○ | |
| Linux evdev デバイス・macOS 入力権限 | M のみ | 本体 | `[input] linux_evdev_devices` | × | × / - | OS ごとの項目 |
| キーコンフィグ（キーモード別の割り当て、共通 / プレイ / リザルト） | M キーコンフィグ / F キー設定 / Q（選んだ割り当て1つを既定に戻す・解除） | P | `[play_mode.<key>]` ほか | × | × / ○ | M は「キーモード」と「スロット」のプルダウン。F は共通・プレイ・リザルト＋キーモードのフォルダ。Q は F の編集中だけ |

## 6. 選曲・ライブラリ・取得

| 項目 | 置き場所 | 本体/P | 保存先 | reg | 説明 M / F | 重複・不一致 |
|---|---|---|---|---|---|---|
| TABLE LEVEL DISPLAY | M 選曲 / F 選曲 | P | `[select] difficulty_table_level_display` | S | × / ○ | |
| ランダム選曲 8項目（RANDOM SELECT など） | M / F | P | `[select] random_select*` | S（8項目） | 小（8項目に1つ）/ ○ | |
| RANDOM MIX 7項目 | F のみ | P | `[select.random_mix]` | S（7項目） | - / ○ | **M に無い** |
| 選曲の Escape 長押し（`profile-select-exit-hold`） | M 選曲のみ | P | `[select] exit_hold_ms` | × | 小 / - | **F に無い。PLAY EXIT HOLD（`play_exit_hold_ms`）と別の設定**で、名前が似ている |
| 実験的な詳細オプション | M 選曲 / F 選曲 / O（効果） | 本体 | `[select] experimental_detail_options` | A | ⓘ / ○ | **選曲のオプションパネルの形を変える設定なのに、本体共通**（プロファイルに依存しない） |
| スクロールの初回・連続の時間 | M 選曲 / F 選曲 | 本体 | `[select] scroll_duration_low_ms`, `scroll_duration_high_ms` | A（2項目） | × / ○ | 範囲は M・F とも 2〜1000 / 1〜1000 |
| ライバル（登録と有効なライバル） | M 選曲のみ | P | `[rival] entries`, `active_rival` | × | 小 / - | F に無い。M の置き場所は「選曲」 |
| 選曲の絞り込み・並び順（ソート・キーモード・難易度フィルター） | Q（選曲）/ 選曲画面の操作 | P | `[select] sort`, `mode_filter`, `difficulty_filter` | × | - | 設定ではなく選曲の状態。BMZ メニューにも F にも無い |
| 曲フォルダ（一覧・有効・サブフォルダ・追加・削除・並び替え） | M ライブラリ / F ライブラリ>曲フォルダ | 本体 | `[songs] roots` | T | × / ○ | F は有効・サブフォルダの切り替えと追加だけ。削除・並び替えは M |
| シンボリックリンクを辿る / 起動時の自動再スキャン | M ライブラリ / F | 本体 | `[scan] follow_symlinks`, `auto_rescan_on_startup` | T（2項目） | × / ○ | |
| Everything を使う（Windows） | M のみ | 本体 | `[scan] use_everything` | × | 小 / - | |
| ライブラリを再スキャン / すべての譜面を再解析 | M / F | - | - | T（`LibraryRescan`, `LibraryReparseAll`） | 小 / ○ | |
| 難易度表（一覧・有効・追加・削除・並び替え・取得） | M **難易度表**（独立ページ）/ F ライブラリ>難易度表 | 本体 | `[tables] sources` | T | × / ○ | **M は独立ページ、F は「ライブラリ」の下**。M のページ名は「難易度表」だが、ライブラリのページ内に譜面取得（下）が同居する |
| 起動時に難易度表を自動取得 | M 難易度表 / F | 本体 | `[tables] auto_fetch_on_startup` | T | × / ○ | |
| 譜面取得：IPFS / HTTP の有効、書庫のまま登録 | M ライブラリ（取得）/ F ライブラリ>未所持譜面 | 本体 | `[downloads] ipfs_enabled`, `http_enabled`, `http_keep_archive` | T（3項目） | × / ○ | |
| 譜面取得：API URL・HTTP 提供元・並列数・保存先フォルダ・マージ設定 | M のみ | 本体 | `[downloads] ipfs_api_url`, `http_api_url`, `http_source`, `http_parallelism`, `*_save_dir`, `merge_*` | × | × / - | F に無い |
| スキンの選択（スロット別） | M スキン / F スキン（14種のフォルダ） | P | `[skin]` | T（`SkinSlot` ほか） | × / ○ | |
| スキンのオプション・ファイル選択 | M スキン / F スキン（選べる値が2つ以上のものだけ） | P | `[skin]`（履歴付き） | T | × / ○ | オフセット・外部フォルダ許可・既定に戻すは M のみ |

## 7. プロファイル・IR・連携・システム

| 項目 | 置き場所 | 本体/P | 保存先 | reg | 説明 M / F | 重複・不一致 |
|---|---|---|---|---|---|---|
| プロファイル切り替え | M プロファイル / F プロファイル / 起動（`--profile`。保存しない） | 本体 | `active_profile` | T | × / ○ | |
| プロファイル作成・名前変更 | M / F | P | `display_name` ほか | T（`ProfileCreate`, `ProfileRename`） | × / ○ | |
| プロファイルの複製・削除・並び替え | M のみ | - | - | × | × / - | |
| IR 送信条件（BMS-IR） | M IR / F IR | P | `[ir] providers[].send_policy` | T | × / ○ | F は BMS-IR の1枠だけ |
| 送信後の全体・ライバル順位の取得 | M / F | P | `[ir] prefetch_*` | T（2項目） | × / ○ | |
| ログイン ID・ゲーム用トークン・ログイン | M / F | P | `[ir] providers[]`（トークンは保存しない） | T（3項目） | 小 / ○ | |
| IR の提供元の追加・削除・資格情報の保存先・Bokutachi 連携・送信キュー・スコア一括操作 | M IR のみ | P | `[ir]` | × | 小 / - | **M の IR ページに「スコアの一括操作」「送信キュー」が同居する** |
| 更新通知・起動時の確認・チャンネル | M 一般 | 本体 | `[updates] enabled`, `check_on_startup`, `channel` | × | × / - | F に無い |
| タイトルとモード選択を飛ばす（`skip_title`） | M 一般（起動）/ F システム | 本体 | `skip_title` | T | ⓘ / ○ | |
| ログのレベル・ファイルへの保存 | M 一般（ログ）/ F システム | 本体 | `[logging] level`, `file_logging` | T（2項目） | × / ○ | 次の起動から有効 |
| スクリーンショット：保存先 | M 連携・録画のみ | 本体 | `[screenshot] dir` | × | × / - | |
| スクリーンショット：クリップボードへコピー | M 連携・録画 / F システム | 本体 | `[screenshot] copy_to_clipboard` | T | × / ○ | **M は「連携・録画」ページ、F は「システム」** |
| Discord（Rich Presence、曲情報） | M 連携・録画のみ | 本体 | `[discord]` | × | ⓘ / - | |
| oraja_helper（Windows のみ） | M 連携・録画のみ | 本体 | `oraja_helper_enabled` | × | ⓘ / - | |
| OBS WebSocket（接続・録画モード・停止待ち・シーン・コマンド・ルール） | M 連携・録画のみ | 本体 | `[obs]` | × | × / - | 決定・プレイ中に変えた分は次回の起動から有効 |
| ディレクトリを開く（resource / data / cache / logs） | M 一般のみ | - | - | × | × / - | |
| ライセンス | M（サイドバー最下部） | - | - | × | - | |

## 8. データ移行・ツール（設定ではない機能）

| 項目 | 置き場所 | 本体/P | 保存先 | reg | 説明 M / F | 重複・不一致 |
|---|---|---|---|---|---|---|
| スコアインポート（beatoraja `score.db`、LR2 ほか） | M データ移行（プルダウン1） | P | `score.db`（設定ではない） | × | × / - | **プルダウンの中に別機能が隠れている** |
| リプレイ取り込み（`.brd`） | M データ移行（プルダウン2） | P | リプレイ保存先 | × | × / - | 同上 |
| beatoraja の曲 DB を取り込む | M データ移行（プルダウン3）/ F ライブラリ>「データ移行を開く」（入口のみ）/ CLI `songs import-beatoraja` | 本体 | `library.db` | T（`OpenDataMigration`） | × / ○ | F は M のページを開くだけ。実体は「曲の取得元」なのにページ名は「データ移行」 |
| 譜面ダウンロード | M ツール | - | 取得先は上の `[downloads]` | × | - | 「取得元の設定」はライブラリ、「ダウンロード画面」はツールに分かれる |
| 楽曲フォルダの重複整理 | M ツール | - | `[downloads] merge_*` と一部共有 | × | - | |
| コース作成 | M ツール | - | 「保存」を押したときだけ保存（自動保存しない） | × | - | |
| Random Trainer | M ツール（プレイ中も開ける） | - | メモリのみ | × | - | プレイ設定（RANDOM）と近いが別機能 |
| 動画出力 | M ツール / C `export video` | - | メモリのみ（終了まで保持） | × | - | |
| デバッグ表示 | M ツール | - | - | × | - | |

## 9. CLI だけのもの（保存しない）

CLI の上書きは [cli-overrides.md](../../docs/cli-overrides.md) のとおり、保存せず、その起動か再生だけに効きます。前の各表の C 列に書いたもの以外は次のとおりです。

| 項目 | 置き場所 | 備考 |
|---|---|---|
| `--seed` | C のみ | 配置の乱数。プロファイルに対応する項目なし |
| `--hispeed`（固定倍率）、`--green-number` | C。HS は M・F・O にもあるが、固定倍率は C のみ | |
| `--practice` / `--practice-end-ms` / `--battle` | C のみ | |
| `--skip-decide` / `--skip-result` / `--autoplay-on-start` | C のみ（デバッグ寄り） | |
| `--lua-skin-runtime` / `--latency-*` / `--smoke-*` | C のみ（開発用。`--help-dev`） | |
| `--print-effective-options` | C のみ。上書き後の設定を JSON で出して終了 | |
| `--resolution` / `--fps` / `--codec` / `--bitrate` ほか | 動画出力のサブコマンドのみ | |

## 10. config.toml にあるが、どこにも UI が無いもの

| 項目 | 保存先 | 備考 |
|---|---|---|
| 欠落ファイルの再スキャン | 本体 `[scan] rescan_missing_files` | M・F に無い |
| インデックス再構築の一括化 | 本体 `[scan] bulk_index_rebuild` | 同上 |
| 再生中チェックの省略 | 本体 `[scan] skip_playing_check` | 同上 |
| 仮登録の裏での更新 | 本体 `[scan] refresh_provisional_in_background` | `app/provisional_refresh.rs` が読む。設定 UI は無い（CLI に `songs refresh-provisional` がある） |
| 統計の日付の切り替え時刻 | P `[statistics] day_start_hour` | |
| 「新着」とみなす時間 | P `[select] new_title_hours` | |
| 7K→6K | P `[play] seven_to_six` | |
| スキップしたバージョン | 本体 `[updates] skipped_version` | 更新通知の操作で書く |
