# Arena oraja にあって BMZ に無い設定の棚卸し（Issue #184）

2026-12-17。Arena oraja（`tenP0312-dev/oraja`、GPLv3）と上流 beatoraja の設定を、BMZ の設定カタログ
（`crates/bmz-player/src/config/settings_catalog.rs`）・`config.toml` / `profile.toml` と比べた表です。
足す順番は運営者が選びます（[優先度の案](#優先度の案運営者が選ぶ)）。実機での確認は行っていません。

未フォーカス時の入力は先に PR #194 で入れました（下の表では「済」）。

## 調べ方と限界

- oraja 側は `main`（`9474d78`）の `Config.java`・`PlayerConfig.java`・`PlayConfig.java`・`AudioConfig.java`・`IRConfig.java`・
  `PlayModeConfig.java` のフィールド、`launcher/` の画面、`modmenu/` のウィンドウ、`docs/MOD_MENU_SETTINGS.md`・
  `docs/FUNCTION_KEY_MENU.md`・`docs/ED_FEATURE_PARITY.md` を読みました。**コードは写していません**
  （[docs/bmsir/README.md](../../docs/bmsir/README.md) の決定 6。ここには設定の名前と挙動だけを書きます）。
- 上流 beatoraja のソース（`.local/beatoraja/`）はこの環境にありません。そのため上流の設定は、oraja のフィールドのうち
  `bmsir` で始まらず oraja 固有でないものを上流由来として扱いました。上流との細かい差は未確認です。
- BMZ 側は、設定カタログ・設定の型・docs をキーワードで検索して判断しました。「無い」は検索で見つからなかったという意味で、
  確信が弱いものには「要確認」と付けました。
- 凡例: **無** = BMZ に無い / **違** = あるが仕組み・範囲が違う / **不要** = BMZ では不要（理由つき）/ **済** = BMZ にある

## 1. 本体設定（oraja の `Config`）

| oraja の設定 | 判定 | BMZ での状況・理由 |
| --- | --- | --- |
| displaymode / vsync / resolution / windowWidth・Height / monitorName / maxFramePerSecond | 済 | 「ウィンドウ」「描画」の見出し |
| `backgroundControllerInputEnabled`（フォーカス無しでもコントローラー） | 済（広い） | PR #194。BMZ はコントローラー・MIDI・OS ごとのキーボードまで含む |
| scrolldurationlow / high、analogTicksPerScroll | 済 | 選曲の動作・アナログ皿 |
| analogScroll（アナログ皿で選曲をスクロールする ON/OFF） | 無（要確認） | BMZ はアナログ軸があれば常に使う。切るスイッチは見つからない |
| songPreview（NONE / ONCE / LOOP） | 済 | `SongPreviewMode` |
| bga / bgaExpand | 済 | `BgaMode` / `BgaExpand` |
| handCamera* | 済 | 手元カメラ |
| obs*（接続・シーン・アクション・録画停止待ち） | 済 | OBS WebSocket。BMZ はルール（trigger → action）も持つ |
| useDiscordRPC | 済 | Discord |
| setClipboardScreenshot | 済 | スクリーンショットのクリップボード |
| screenshotSound / screenshotSoundVolume | 無 | 撮影音の ON/OFF と音量 |
| screenshotFormat（PNG / JPEG） | 無（要確認） | 形式の設定は見つからない |
| bmsroot / songpath / tableURL / availableURL | 済 | 曲フォルダ・難易度表。BMZ は複数ルールと有効/無効を持つ |
| updatesong / scanSongArchives | 済 | 起動時の再スキャン、書庫内譜面（[archive-songs.md](../../docs/archive-songs.md)） |
| enableIpfs / ipfsurl / enableHttp / downloadSource / defaultDownloadURL / overrideDownloadURL / downloadDirectory | 済 | 譜面ダウンロード（`downloads`） |
| enableBmsirBodyDownload | 要確認 | BMS-IR 本体からの取得。BMZ の取得元に同等があるか未確認 |
| irSendCount、IR のアカウント | 違 | BMZ は IR ごとの送信方針（`send_policy`）とログイン状態を持つ |
| webhookOption / webhookName / webhookAvatar / webhookUrl | 無 | スコアの Discord Webhook 投稿 |
| luaTrustedSkinDirectories | 違 | BMZ は `SkinPathContext` の許可 root と sandbox で守る。信頼ディレクトリの設定は無い（[skin.md](../../docs/skin.md)） |
| prepareFramePerSecond | 無 | 読み込み中の FPS 上限。小さい |
| maxSearchBarCount | 無 | 選曲の検索結果の最大件数 |
| showNoSongExistingBar | 要確認 | 曲の無い難易度表の行を出すか |
| folderlamp | 要確認 | フォルダのランプ表示。スキン側の可能性 |
| systemfontpath / messagefontpath | 違 | BMZ は同梱フォント優先＋OS fallback（`bmz-font`）。ユーザー指定は無い |
| enableRequest / notifyRequest / maxRequestCount、Stream の編集画面 | 無 | 配信向けリクエスト機能 |
| twitter*（4 キー） | 不要 | Twitter(X) API の旧方式。新しい投稿は別方式 |
| configurationLayout（CLASS / SIDEBAR） | 不要 | JavaFX ランチャーの表示切替。BMZ メニューは 1 種類 |
| cacheSkinImage / skinPixmapGen / stagefilePixmapGen / bannerPixmapGen / songResourceGen / frameskip / useSongInfo / songinfopath | 不要 | Java / libGDX のメモリ・描画の都合。BMZ は wgpu と `library.db` で別の作り |
| bgaQualityMode / bgaAsyncPipeline / bgaDecodedQueueLength / bgaMax* / bgaPreload* / bgaDropLateFrames / bgaShowPerformanceStats | 不要（要判断） | BMZ は `bmz-video` が内部で調整し、利用者の設定は無い。調整が要る機種が出たら足す |
| timingDiagnostics | 違 | BMZ は起動オプションとデバッグ表示で扱う（[startup-diagnostics.md](../../docs/startup-diagnostics.md)） |
| lastBootedVersion | 不要 | 「更新内容」ポップアップ用。BMZ は `updates.last_run_version` |

## 2. プレイヤー設定（oraja の `PlayerConfig` / `PlayConfig`）

| oraja の設定 | 判定 | BMZ での状況・理由 |
| --- | --- | --- |
| gauge / gaugeAutoShift / bottomShiftableGauge | 済 | ゲージ |
| random / random2 / doubleoption / sevenToNine* | 済 | 配置・モード（7→9 は変換あり。粒数が増える変換は無い） |
| hranThresholdBPM（H-RANDOM の連打しきい値） | 無 | H-RANDOM 自体はあるが、しきい値の設定は見つからない |
| targetid / targetlist | 済（要確認） | `Target`。一覧を利用者が編集できるかは未確認 |
| judgetiming、notesDisplayTimingAutoAdjust | 済 | 入力オフセット・表示オフセット・自動調整 |
| misslayerDuration | 済 | `MisslayerDurationMs` |
| lnmode / bmsirForceLn | 済 | `LnModePolicy`（[ln.md](../../docs/ln.md)） |
| forcedcnendings | 無 | CN の終端を強制する |
| scrollMode / longnoteMode / mineMode と各 rate・section | 済 | アシスト |
| customJudge と key / scratch の判定幅 | 済 | アシストの各判定幅 |
| bpmguide / showjudgearea / markprocessednote | 済 | アシスト |
| extranoteType / Depth / Scratch | 済 | アシスト |
| exitPressDuration | 済 | `PlayExitHoldMs` / `SelectExitHoldMs` |
| isGuideSE | 済 | `GuideSe` |
| isWindowHold | 要確認 | 意味が不明。調べてから判断 |
| endPlayAtLastNote（最後のノーツで演奏を終える） | 無 | 後続の BGM を待たずに終える |
| isRandomSelect と NO PLAY / FAILED 等の条件 | 済 | 選曲のランダム選択 |
| showhiddennote | 済 | `ShowHiddenNotes` |
| showpastnote（通り過ぎたノーツを出す） | 無 | |
| chartPreview | 済 | 選曲の譜面プレビュー |
| skinSelectPreviewEnabled | 無（要確認） | スキン選択のプレビュー |
| mode5 / mode7 / … / mode24double の鍵盤・コントローラー・MIDI | 済 | キーコンフィグ（鍵盤数ごと）。BMZ は入力スロット方式 |
| multiInputEnabled | 違 | BMZ は入力スロットで複数機器を扱う |
| マウスで皿を回す（Use mouse to perform scratch / 方式の選択） | 無 | |
| hispeed / duration / fixhispeed / enableConstant / hispeedautoadjust | 済 | ハイスピード・レーン |
| hispeedmargin（`play_hispeed_margin`） | 無 | HS 固定の余白。A-4 |
| lanecover / lift / hidden と enable、lanecovermarginlow / high | 済（要確認） | レーンカバー。余白の細かい設定は未確認 |
| lanecoverswitchduration | 無（要確認） | |
| judgetype（判定アルゴリズム） | 済 | `JudgeAlgorithm` |
| startHerePreviewEnabled / Measures / MaxNotes | 無 | 「Start Here」プレビュー。A-4 |
| sort / sortid / musicselectinput / mode | 済 | 選曲の状態・入力 |
| skin / skinHistory | 済 | スキン選択と履歴 |
| irconfig（irname・userid・password・irsend・importscore・importrival） | 違 | BMZ の IR 設定（資格情報は別保管） |

## 3. BMS-IR・Arena の設定（`bmsir*`）

BMZ の Arena は [docs/bmsir/ARENA.md](../../docs/bmsir/ARENA.md) の範囲（B1〜B4）です。設定カタログに Arena の項目はありません。

| oraja の設定 | 判定 | BMZ での状況・理由 |
| --- | --- | --- |
| bmsirOneBassEnabled | 済 | `OneBassInput`（[SPEC_ONE_BASS_INPUT.md](../../docs/bmsir/SPEC_ONE_BASS_INPUT.md)） |
| FHS マーク、READY 先頭ノーツ | 済 | [SPEC_FHS_MARK.md](../../docs/bmsir/SPEC_FHS_MARK.md)、`ReadyFirstNotes` |
| bmsirForceLn（既定 ON） | 違（要確認） | oraja は既定 ON（全 LN を LN として扱う）。BMZ の `LnModePolicy` の既定との差は未確認 |
| bmsirStartButtonAction / bmsirSelectButtonAction（option / difficulty / key_mode） | 無 | START・SELECT ボタンの割り当て動作 |
| bmsirSelectDifficultyDisplay / Stage、bmsirSelectKeyModes | 無 | 難易度の見せ方と、選曲で使う鍵盤数の一覧 |
| bmsirTableLevelDisplayEnabled | 済 | `DifficultyTableLevelDisplay` |
| bmsirHideMissingTableSongs / bmsirKeepIgnoredVisible | 無 | 難易度表で未所持・除外の曲の見せ方 |
| bmsirPhysicalFolderFilter* | 無 | 実フォルダで絞り込む |
| bmsirMyTableBatchOverlay*、マイ難易度表 | 無 | |
| bmsirDanLocalSyncEnabled | 無（要確認） | 段位のローカル同期 |
| generatedChart*（密度・分割・和音・皿） | 無 | 音源から譜面を作る機能。大きい |
| bmsirCoverControlMode（oraja / lr2 / extended）、bmsirCoverChangeStep | 違 | 変更幅は `LaneCoverStep`。操作方式の切り替えは見つからない |
| bmsirLr2HispeedFixEnabled、bmsirHispeedMode、LR2 の HS | 済 | `HispeedMode`（LR2） |
| bmsirHispeedEditorMode、bmsirBaseScrollSpeed / ReferenceBpm | 違 | BMZ は `base_hispeed` / `hispeed` |
| bmsirFloating*（HS・緑数字・カバー・リフト表示） | 済（要確認） | `floating_policy`、`FloatingHispeedStep` |
| bmsirBgaDisplayEnabled | 済 | `BgaMode` |
| bmsirJudgeRankSort* | 無 | 判定ランクで並べ替え |
| bmsirNumpadActions / bmsirNumpadJudgeTimingStep | 無 | テンキーに機能を割り当てる。BMZ は Numpad0〜9 が数字キーと同じ操作 |
| bmsirJudgeTimingRestoreEnabled（option 2900） | 無 | A-5 |
| bmsirInfoNotificationsEnabled | 無 | |
| bmsirArenaEnabled / Server | 違 | BMZ は モード選択の「アリーナ」。接続先は BMS-IR のみ |
| bmsirArenaUnrestrictedRating / AllowCpu / AllowHigherSelection / RandomMirror | 要確認 | BMZ の Arena 画面にあるか未確認 |
| bmsirArenaOverlay*（表示・ホットキー）、ShowCursor | 無 | 対戦中のオーバーレイ |
| bmsirArenaStayInRoom / RoomParticipating / SpectatorPublic / ForceHostOption / AlwaysReady | 要確認 | ルームの設定 |
| bmsirArenaGraphHighlight / TargetMode / GraphOrder | 無 | 対戦グラフ |
| bmsirArenaMuteChat、通知音（Countdown / Start / PhaseWarning / Volume） | 無 | |
| bmsirArenaNomination* / Series* / FirstToWins / *Seconds | 要確認 | ホスト側のルーム設定 |
| bmsirArenaLanguage、DetailedLog | 不要 | BMZ は本体の言語とログ設定を使う |
| bmsirManiacSettings（hiddenSudden 1P / 2P、extraMode、addNotes、addLongNotes、addMines、gambol、loudness、spToDpDifficulty、doubleBattle、autoScratch、randomLink、courseGauge、generationSeedOverride） | 違 | 一括ウィンドウ（MANIAC OPTIONS）は無い。D-BATTLE、AUTO SCRATCH、地雷・LN の追加などは個別のオプションとしてある。`gambol`・`randomLink`・シード指定・`extraMode` は見つからない |
| nantokaMania、sevenToNinePreview | 無 | [skin-compatibility.md](../../docs/skin-compatibility.md) に未対応と記載済み |
| modMenuSettings（Mod Menu の項目ごとの有効/無効） | 不要 | BMZ に Mod Menu は無く、機能は BMZ メニューに集約 |

## 4. ランチャー・Mod Menu の機能

| oraja の画面・機能 | 判定 | BMZ での状況・理由 |
| --- | --- | --- |
| ランチャー: オーディオ・ビデオ・入力・プレイ・選曲・リソース・IR・OBS・Discord・スキン | 済 | BMZ メニューの各タブ |
| ランチャー: コース編集 / 難易度表編集 / フォルダ編集 | 違 | コース作成・難易度表の設定はある。「フォルダ編集」（独自フォルダの定義）は見つからない |
| ランチャー: 曲データ一覧（SongDataView） | 無 | 曲の検索・一覧の画面 |
| ランチャー: Stream 設定 | 無 | リクエスト機能と同じ |
| ランチャー: 更新内容の表示（What's new） | 無 | BMZ は更新の確認ダイアログ |
| Mod Menu: Random Trainer | 済 | BMZ メニューのツール |
| Mod Menu: Freq Trainer | 違 | プレイ中の FREQ / FREQ AUDIO |
| Mod Menu: Judge Trainer | 無 | |
| Mod Menu: Hand Camera / Nonstop Mix / Download Task / Difficulty Filter / Skin Menu | 済 | それぞれ手元カメラ・ノンストップミックス・譜面ダウンロード・難易度フィルター・スキン |
| Mod Menu: Performance Monitor | 済 | デバッグ表示 |
| Mod Menu: Song Manager（最終プレイ順のソート等） | 要確認 | 選曲のソートにあるか |
| Mod Menu: Function Key Menu（F キー・テンキー機能の一覧） | 違 | BMZ は [controls.md](../../docs/controls.md) とマニュアル。画面内の一覧は無い |
| Mod Menu: Misc（通知の位置・プレイ中カーソル・重要フェーズの中央表示） | 無 | |
| Mod Menu: Arena | 違 | 上の「Arena の設定」 |
| 出力イコライザー（OFF / SWITCH / LR2、プリアンプ） | 無 | AudioConfig の `equalizerMode` ほか |
| オーディオ: driverHostApi / deviceSimultaneousSources | 不要 | oraja の PortAudio 向け。BMZ は cpal と独自ミキサー |
| オーディオ: isLoopResultSound / isLoopCourseResultSound | 違 | BMZ はシステム音の名前に `.loop` を付けて指定する（[system-sound.md](../../docs/system-sound.md)） |
| オーディオ: freqOption / fastForward | 違 | `FREQ` / `FREQ AUDIO` |

## 5. docs/bmsir/SKIN_COMPAT_SURVEY.md の A-1〜A-7 のうち、スキン以外

[SKIN_COMPAT_SURVEY.md](../../docs/bmsir/SKIN_COMPAT_SURVEY.md) の A 表は Arena 独自のスキン拡張です。
機能として足すかどうかが先に決まるものを分けます（スキンの項目名や描画だけのものは #189 などのスキン側で扱います）。

| 番号 | 内容 | 機能の側 | 備考 |
| --- | --- | --- | --- |
| A-1 | 譜面傾向のレーダー | 譜面の分析値を作る機能が要る | 描画だけならスキン側。値の計算は BMZ に無い |
| A-2 | Skin Scene v1 | スキン側（#189） | 設定には出ない |
| A-3 | 文字のグラデーションの項目名 | スキン側 | 項目名の決定だけ |
| A-4 | `play_hispeed_margin`、`start_here_preview_*`、`bmsir_judge_timing_restore_*`、`play_key_fast/slow`、`play_scratch_fast/slow` | **機能が要る** | HS 余白・Start Here プレビュー・判定タイミング復元・鍵 / 皿ごとの FAST/SLOW 数。設定は上の表の `hispeedmargin`、`startHerePreview*`、`bmsirJudgeTimingRestoreEnabled` |
| A-5 | option 2900（判定タイミング復元） | **機能が要る** | A-4 と同じ |
| A-6 | レーンカバー表示時間（1312〜1327 など）の意味 | 要確認 | BMZ にも番号がある。意味が同じかを確かめる |
| A-7 | `skinpreview` / `customBMS`（スキン設定画面のプレビュー） | 機能が要る | `skinSelectPreviewEnabled` に対応。プレビュー用の譜面を作る仕組み |

## 優先度の案（運営者が選ぶ）

大きさは実装の目安です（小: 数時間、中: 1〜2 日、大: それ以上）。おすすめの順に並べました。

### P1: 小さく、プレイの体感に効くもの（おすすめ）

| 項目 | 大きさ | 理由 |
| --- | --- | --- |
| 撮影音と音量（screenshotSound / Volume） | 小 | BMZ に撮影音が無い。`system-sound` に 1 音足すだけで済む |
| 最後のノーツで演奏を終える（endPlayAtLastNote） | 小 | 後ろに長い BGM がある譜面で待たされる |
| 通り過ぎたノーツを出す（showpastnote） | 小 | 隠しノーツ表示と同じ経路 |
| HS 余白（hispeedmargin） | 小 | A-4。HS 固定の挙動に効く |
| H-RANDOM のしきい値（hranThresholdBPM） | 小 | 既存のオプションにつなぐだけ |
| 検索結果の最大件数（maxSearchBarCount）、読み込み中 FPS（prepareFramePerSecond） | 小 | |
| アナログ皿の選曲スクロールを切るスイッチ（analogScroll） | 小 | |
| 判定タイミング復元（A-5） | 小〜中 | BMS-IR の運用で使われている |

### P2: BMS-IR の運用に関わるもの

| 項目 | 大きさ | 理由 |
| --- | --- | --- |
| テンキーの機能割り当てと判定タイミングの増減（bmsirNumpad*） | 中 | 判定調整の速度が上がる |
| START / SELECT ボタンの動作割り当て（bmsirStartButtonAction など）と鍵盤数の一覧 | 中 | 選曲の操作が oraja と同じになる |
| 難易度表の「未所持を隠す」「除外を残す」 | 小〜中 | |
| Arena のルーム設定（CPU 許可、ミラー、グラフ、通知音、ミュート） | 中 | まず現状の BMZ の Arena にどこまであるかの確認が要る |
| スクリーンショットの形式（PNG / JPEG） | 小 | |
| マウスで皿を回す | 中 | 専用コントローラーが無い環境向け |

### P3: 大きいもの・配信向け

| 項目 | 大きさ | 理由 |
| --- | --- | --- |
| Start Here プレビュー（A-4） | 大 | 譜面の途中から試し聴きする。プレイの作りに触る |
| 出力イコライザー | 中〜大 | 音声の経路に処理を足す |
| MANIAC OPTIONS 相当（gambol・randomLink・シード指定・extraMode） | 大 | 記録の同一性（score identity）にも関わる |
| 音源から譜面を作る機能（generatedChart*） | 大 | |
| Discord Webhook、配信リクエスト（Stream） | 中〜大 | 配信者向け。運営者の運用で必要か次第 |
| Judge Trainer、Function Key Menu、Misc の通知位置 | 中 | |
| 曲データ一覧、フォルダ編集 | 中 | |

### 見送りの案

Java / libGDX 固有の設定（ピクスマップの世代、スキン画像のキャッシュ、フレームスキップ等）、旧 Twitter 連携、
Mod Menu の項目フィルター、ランチャーの表示切替、PortAudio 向けの設定は、BMZ では作りが違うため足しません。
BGA のデコード調整（`bgaQualityMode` など）は、機種によって要望が出てから決めます。

## 運営者に決めてほしいこと

1. P1 を丸ごと足すか、項目を選ぶか。
2. 「BMS-IR の運用」（P2）のうち、先に足したいもの。特に START / SELECT ボタンの動作とテンキーの機能割り当ては、oraja から移る人の操作感に直結します。
3. Arena のルーム設定は、まず「BMZ の Arena に今どの設定があるか」の確認を別の作業にするか。
4. 「要確認」の項目（`analogScroll`、`isWindowHold`、`bmsirArena*` の一部など）の調査を先にするか。
5. oraja の既定値が BMZ と違うもの（`bmsirForceLn` の既定 ON など）を、BMS-IR 向けの既定として合わせるか。

## 参考

- 実装済みの PR: [#194 フォーカス無しでも入力](https://github.com/tenP0312-dev/bmz-player/pull/194)
- [設定画面](../../docs/settings.md)、[docs/bmsir/README.md](../../docs/bmsir/README.md)、
  [docs/bmsir/SKIN_COMPAT_SURVEY.md](../../docs/bmsir/SKIN_COMPAT_SURVEY.md)
