# 譜面スキャン中に動作が重くなる件の調査（Issue #219 段階1）

Issue #219「譜面のスキャン中などに動作がとても重くなる」の段階1（調べて案を出す）の記録です。
コードの修正は含みません。運営者が下の案を選んでから段階2で入れます。
調査日は 2026-12-20、対象は fork main の `0b306e4`（#217 取り込み後）です。

関連する仕様は [frame-pacing.md](../../docs/frame-pacing.md)、[gameplay-runtime.md](../../docs/gameplay-runtime.md)、
[select-folders.md](../../docs/select-folders.md)、[score-persistence.md](../../docs/score-persistence.md) を参照してください。

## 結論

- スキャンの重い処理は、すべて window thread の外（`song-scan` スレッドと rayon のグローバルプール）で動いています。
  選曲一覧は worker が read-only 接続で読むので、スキャンの書き込みでは止まりません（WAL）。
- Linux（4 コア）に合成の 10 万譜面を取り込ませる実験では、全コアを使い切っても window thread の起床遅れは
  p99 で約 4ms、最大でも数 ms〜19ms でした。**Linux の合成条件では CPU の取り合いだけで「とても重い」は再現しませんでした。**
  Mac での体感の原因は、この環境では確認できていません（下の「未確認」）。
- **プレイ中に重くなる最有力の原因は、手動スキャン（設定の再スキャン・Select の更新・ダウンロード後）が `ScanPause` を持たず、
  Select の外でも止まらないこと**です（起動時スキャンだけが止まる）。コードで確認しました。
- 実機ログでは、provisional refresh の書き込みと重なって、設定画面の曲フォルダ変更が `database is locked` で 3 回失敗しています
  （window thread が 5 秒ずつ待った計算）。下の B の実例です。
- 計測で確かに見つかった止まり方は 1 つです。window thread が `library.db` に書く 2 か所
  （`set_configured_song_roots`、`reconcile_configured_song_roots`）は、スキャンの書き込みトランザクションが
  終わるまで待ちます。10 万件の取り込み中は、前者の待ちが **最大 230ms〜1.0 秒** になりました。
  rusqlite の既定の busy timeout は 5 秒なので、最悪では 5 秒止まってから失敗します。

## 裏で動く重い処理と、動くスレッド

| 処理 | スレッド | library.db | 実行条件・止める決まり |
|---|---|---|---|
| 曲スキャン（起動時・手動・Select の更新・ダウンロード後） | `song-scan`（1 本）。パースは rayon のグローバルプール（論理コア数）で並列 | 別接続で書く。256 件ごとに 1 トランザクション。大量取り込みは検索 index を落として最後に作り直す | **開始**は Select / Title / ModeSelect のときだけ。開始後に Select の外で止まるのは **起動時スキャンだけ**（下の「プレイ中」） |
| beatoraja 曲 DB 取り込み | `beatoraja-song-import` | 別接続で書く | 開始は同じ Select ゲート |
| 難易度表の取得・保存 | tokio の取得 + `table-store` | 別接続で書く | 同じゲートで停止 |
| 仮登録の置き換え | `provisional-refresh` 系（1 本） | 別接続で書く | Select で止まっている間だけ。外では停止 |
| 選曲一覧の読み込み | `select-list`（最新 1 件）・`select-owned-keys` | read-only 接続（busy 100ms） | 世代で古い結果を捨てる |
| フォルダのランプ集計 | `select-folder-lamp` | library.db / score.db を自分の接続で読む | スキャン完了で作り直し |
| バナー・プレビュー・アーカイブ先読み | 専用スレッド数本 | 読み取り | 優先度を下げるのは **Windows のみ**（`lower_current_thread_priority`。他 OS は何もしない） |
| スキン catalog・デコード | rayon のグローバルプール | なし | スキャンと同じプールを共有 |
| スキャン完了の反映 | **window thread** | `boot.library_db`（読み書き接続）で書く | 下に詳述 |
| 外部スコアの取り込み（`import_external_scores`） | **window thread**（同期） | score.db と library.db を読み書き | スキャンとは別件。同期なのでその間は止まる（未計測） |

プレイ中の扱いは、次の「プレイ中に重くなる理由」に書きます。

## プレイ中に重くなる理由（運営者の追加情報と実機ログを受けて）

運営者から「スキャン中はプレイ中も重くなる」との報告があったため、プレイ中にスキャンが動くかを調べました。

**動きます。`ScanPause` が効くのは起動時スキャンだけです。**

- `start_song_scan`（`app/background_jobs/song_scan.rs`）は、`ScanPause::new()`（止められる）を **`SongScanScope::Startup` のときだけ**作り、
  それ以外（Library = 設定の「再スキャン」、Paths = Select の更新・フォルダの再読み込み、Downloads）は
  `ScanPause::default()` を渡します。`default()` は状態を持たず、`set_paused` は何もしません（`pause.rs` の doc に
  「ハンドルが無ければ止まらない」とある）。そのため `sync_select_maintenance_gate` が Select の外で `set_paused(true)` を呼んでも、
  手動スキャンには届きません。
- スキャンを**始める**ときは `select_maintenance_allowed()`（Select / Title / ModeSelect）を確認します。
  しかし、始めた後に Decide → Play へ進んでも、手動スキャンは最後まで動き続けます。
  進捗は残り、プレイ中も rayon の全コア（スレッド数 = 論理コア）と `library.db` への書き込みが続きます。
- 他の経路: beatoraja 取り込みは**開始だけ**ゲートされ、動き出したら止まりません（`song_import.rs`。取り消しはできる）。
  難易度表の取得はゲートで止まる（`biased select`）が、`table-store` の書き込みは始まったら完走します。
  仮登録の置き換え（`provisional-refresh`）は `ScanPause::new()` を持ち、`REFRESH_BATCH` = 16 件ごとに確認して止まりますが、
  1 バッチの途中では止まりません。起動時の同期スキャン（保存済み設定が無い、または `chart_file_links` が空のとき）は、
  ウィンドウが出る前に `bootstrap` で動きます。

プレイ中のスキャンが何を取り合うかは、次のとおりです（Linux の合成では次を測ったのみ）。

| 資源 | プレイへの影響 | 根拠 |
|---|---|---|
| CPU | gameplay スレッド・audio callback・描画スレッドと、rayon の全コアが取り合う。gameplay / audio の優先度を上げる仕組みは別にあるか未確認（プレイ側のスレッド優先度は今回読んでいない）。スキャン側は優先度なし | コード。Linux の起床遅れの計測は Select 相当の役のみ（gameplay・audio は未計測） |
| library.db | プレイ開始時の `boot.library_db`（`verified_chart_source`・`verify_or_refresh_chart_source` など）と、結果の保存・リプレイ読み込みがスキャンの書き込みを待ちうる | 書き込み待ちは最大 0.23〜1.0 秒（計測済み、上の表）。プレイ開始経路の個別の待ちは未計測 |
| I/O | 曲の音声・BGA の読み込みとスキャンの読み込みが同じディスク（外付け HDD）を取り合う | 仮説 |
| メモリ | パース結果のキューは 256 件まで。大きな問題は見つからず | コード |

プレイ中に重くなる原因の第一候補は、**この「止まらない手動スキャン」**です。起動時スキャンは止まるため、
運営者の通常の起動では出にくく、設定の「再スキャン」や Select の更新を押した後にプレイへ入ると出る、という条件になります。
スキャンの中止（プレイに入ったら止める・やめる）は #220 で扱うので、ここでは案だけ書きます（案 0）。

### 実機ログ（運営者の Mac、release、main 40f90c6）から

司令塔から受けたログの要点と、コードを読んだ範囲での解釈です。ログそのものは持っていません。

1. **初回起動で first_surface_frame まで約 96 秒**（`startup_to_first_present_ms=95871`）。2 回目以降は約 3 秒。
   `bootstrap` は、保存済み設定が無い、または `chart_file_links` が空のとき、起動時の曲スキャンを**ウィンドウの前に同期で**
   行います（`deferred_startup_scan` が false → `synchronous_scan`）。初回の約 96 秒はこの同期スキャン、または
   `library_migration_ms`（migration）の可能性があります。**未確認。** `startup song scan complete` の `scan_ms` と
   `startup database migrations complete` の `library_migration_ms` を見れば切り分けられます。
   同じ起動で provisional refresh（total=96228 件）が始まっており、10 万件近い仮登録が残っていたことになります。
2. **`database is locked` で、設定画面の曲フォルダ変更が 3 回失敗**（`failed to update library song scope`）。
   これは上の B（window thread の `set_configured_song_roots`）そのものです。provisional refresh が書き込みを持つ間、
   window thread は busy timeout（5 秒）まで待ち、失敗しています。**3 回なら最大 15 秒、window thread が止まっていた計算です。**
   `provisional chart refresh failed ... database is locked` も出ていて、書き込みどうしの衝突です。
   `tick_provisional_refresh` は「スキャン・表の保存・取り込みが動いているとき」だけ止まるので、
   設定画面の編集（`publish_song_scope`）とは重なります。この衝突は合成の計測（最大 0.23〜1.0 秒）より重い、実機の証拠です。
3. **`suppressed input bounce candidate` が INFO で毎秒数十行**（スクラッチ軸）。`bmz-gameplay` の入力処理
   （`input/bounce.rs`）が、抑制のたびに `tracing::info!` を出します。ログは `tracing-appender` の non_blocking（別スレッドで書く）なので、
   ディスク書き込みは gameplay を直接止めませんが、イベントごとの整形とチャネル送信が入力経路（gameplay スレッド側）で起きます。
   量が多いので、レート制限か DEBUG へ下げるのが妥当です（小・低リスク）。スキャンとは独立に直せます。
   負荷としての大きさは未計測。
4. **`audio output diagnostics reported possible dropout or clipping`（`suspected_cause="mix_clipping"`）がほぼ毎秒**。
   原因は音のクリッピングで、`max_callback_us` が予算（5333µs）に比べて小さいなら、スキャンの CPU 取り合いが原因ではない可能性が高いです。
   スキャンとは別件として扱います（未調査）。ただし WARN が毎秒出る点は、ログ量の面で 3 と同じ扱いにできます。
5. **`label=library rescan` の開始ログがあり、完了ログが無かった**。上のとおり Library スキャンは `ScanPause::default()` で、
   Select の外で止まる仕組みはありません。一方、完了の反映（`poll_pending_song_scan`）は `poll_select_maintenance` の中にあり、
   Select / Title / ModeSelect 以外では**呼ばれません**（`maintenance.rs`）。したがって、プレイ中や結果画面でスキャンが
   終わると、完了ログと一覧の更新は次に Select へ戻るまで出ません。ログに完了が無かったのは、
   (c) スキャンが Select の外で動き続け、まだ完了を拾っていない、が最も自然です（他に、実行中の終了、別の書き込みの待ちも考えられる。未確認）。
   つまりこのログは、**手動スキャンがプレイ中も動いていた**ことの傍証になります。

## window thread を止めうる所

### 1. library.db の書き込み待ち（計測で確認）

`boot.library_db` は window thread が持つ読み書き接続で、busy timeout は rusqlite の既定 5 秒です。
スキャンは別接続で書くため、window thread が同時に書くと、相手のトランザクションが終わるまで待ちます。

| 呼び出し | いつ window thread で動くか | 内容 |
|---|---|---|
| `set_configured_song_roots`（`publish_song_scope`） | Library スキャンの開始前、ダウンロード登録、曲フォルダの設定編集（`settings_text.rs`・`settings_folder.rs`・`frame_flow.rs`） | `BEGIN IMMEDIATE` で書く。さらに root ごとに `refresh_canonical_path`（ファイルシステムを引く。外付け HDD が眠っていると長い） |
| `reconcile_configured_song_roots` | スキャン完了の反映（`poll_pending_song_scan`） | 書き込みトランザクションで `chart_files` を全件走査して削除対象を探す |
| 完了時の設定読み直し | 同上 | `config_saver.flush()`（保存待ち）と `config.toml` の読み直しを同期で行う |

スキャンの途中で root を編集すると前者が重なります。後者は完了時なので、スキャン本体とは重なりませんが、
他の書き込み（難易度表の保存・仮登録の置き換え）とは重なりえます。

### 2. 完了時の一覧の作り直し

スキャン完了で `select_assets.invalidate_library()`、`invalidate_select_folder_summaries()`、`reload_select_items()` が走ります。
一覧の読み込みは worker ですが、バナー・プレビュー・フォルダのランプ集計が一斉に作り直されます。
外付け HDD ではこの再読み込みが I/O を占有しえます（未計測）。
起動時スキャンで何も変わらなかったときは、この作り直しを省いています（`startup_scan_left_library_unchanged`）。

### 3. CPU の取り合い（Linux では小さい）

スキャンのパースは rayon のグローバルプールを使い、**スレッド数は論理コア数で、優先度の指定がありません**。
Windows 以外では `lower_current_thread_priority` が何もしないので、Mac では QoS も指定されていません。
プールはスキンのデコードや skin catalog と共有です。Linux の実験では影響は小さかったものの、
Mac の大きさは別です（下の「未確認」）。

### 4. 問題が見つからなかった所

- 進捗通知: バッチごとに `Mutex<ScanProgress>` を更新する。10 万件で約 10 万回（5000〜8000 回/秒）。
  window thread 側の lock 待ちは計測上 0.00ms。画面の文字列は毎フレーム 1 つ整形するだけ。
- 一覧の読み取り: 別接続・WAL なので書き込みを待たない。ただし大量取り込み中は検索 index が落ちており、
  読み取りが遅くなる（下の計測）。
- 起動時の再スキャン: 変更がなければ 10 万件でも 0.4 秒前後（SSD・キャッシュ済み）。外付け HDD の冷えた状態は未計測。
- 取り込みの版: #217 は `CHART_IMPORT_VERSION` を上げず migration で失敗済み bmson だけを再試行にしている。
  **この版を上げると、成功済みの全譜面が次のスキャンで取り込み直し**になる（10 万件超、外付け HDD から）。
  今後の版上げの前に、この負荷を意識する必要がある。

## 計測

### 方法

`crates/bmz-player/src/storage/scan/stall_bench.rs` に `#[ignore]` のテスト `scan_stall_probe` を追加しました
（このPRに含まれる。第三者の譜面は使わず、小さい BMS を 1 件あたり約 600 ノーツで生成する）。

```text
BMZ_STALL_BENCH_FILES=100000 RAYON_NUM_THREADS=4 \
  cargo test -p bmz-player --release --lib -- --ignored --nocapture scan_stall_probe
```

- 合成ライブラリを作り、アプリと同じ `scan_song_roots_with_pause` を `song-scan` スレッドで動かす。
- 同時に、window thread 役が 16.7ms ごとに眠って起床の遅れを測る。
  読み取り（`list_charts_in_folder`・タイトル検索・`chart_modes_in_song_roots`）は別スレッドで、
  `set_configured_song_roots` も別スレッドで 250ms ごとに実行し、待ち時間を測る。
  （読み取りを同じスレッドで測ると起床遅れが読み取りの時間で膨らむので、最初の版から分けた。）
- 段階: 1 初回取り込み（空の DB、検索 index を落とす経路）、2 変更なしの再スキャン、3 600 件追加（index を保つ）、
  4 強制の全件再取り込み。
- GUI・描画・egui・skin は動かさない。**window thread の本当の仕事（描画など）は含まない**ので、
  起床遅れは「他のスレッドに CPU を取られて遅れる」下限の目安にすぎない。

### 環境

Linux 6.18、4 コア、16GB、SSD 相当の仮想ディスク、リリースビルド、ライブラリは 100,000 件（1 フォルダ 10 件）。
ファイルはページキャッシュに載っている（外付け HDD の冷えた読み取りは再現していない）。

### 結果（10 万件、フェーズ 1 = 初回取り込み）

CPU 時間は `/proc/self/stat` のプロセス全体、待ち時間は各プローブの経過時間。単位は ms（壁時計は秒）。

| rayon スレッド | 壁時計 | プロセス CPU（コア換算） | 起床遅れ p99 / max | `set_configured_song_roots` p99 / max | 全件の mode 取得（読み取り）p50 / max |
|---|---|---|---|---|---|
| 4（既定） | 15.8s | 53.0s（3.36） | 4.21 / 5.58 | 57 / 230 | 68 / 185 |
| 3 | 18.1s | 54.6s（3.01） | 4.19 / 14.3 | 230 / **1032** | 54 / 136 |
| 2 | 28.1s | 61.4s（2.19） | 3.12 / 5.86 | 54 / 230 | 35 / 78 |
| なし（スキャン停止中の基準） | — | — | 0.32〜1.17 / 0.36〜1.85 | — | 約 55〜100（フェーズ 2・3 の単独実行） |

フェーズ 4（強制の全件再取り込み）も同じ傾向でした（4 スレッド: 壁時計 16.2s、起床遅れ p99 4.19 / max 18.7、
書き込み待ち p99 19 / max 331）。2 スレッドでは書き込み待ち p99 181 / max 732。

- 内訳（4 スレッド・フェーズ 1）: パース 14.1s、書き込み 8.8s（うちコミット 5.0s）、パースの待ち 4.5s。
- フェーズ 2（変更なしの再スキャン）は壁時計 0.44s、プロセス CPU 0.6s（1.4 コア）。起床遅れは基準と同じ。
- フェーズ 3（600 件追加）は壁時計 0.6〜0.7s。取り込み中の読み取りはほぼ基準どおり。
- `reconcile_configured_song_roots` は、書き込みが他にない状態で 17〜25ms（10 万件）。
  他の書き込みと重なったときの待ちは測っていない。

### 読み方

- 起床遅れは、全コア近く（3.4 コア）を使っていても基準（p99 約 1ms）から数 ms 増えるだけで、
  スレッド数を 2 に減らしても p99 の差は 1ms 程度。Linux のスケジューラはスキャンに公平な取り分しか与えないため、
  window thread の目立った遅れは出なかった。
- 書き込み待ちは、**スレッド数を減らしても消えない**。待ちはスキャンの書き込みトランザクションとインデックスの
  作り直しで決まり、CPU の取り合いとは別の原因。
  待ちの内訳（コミット待ちか、検索 index の作り直し `bulk.finish` か）は分けて測っていない。
- 読み取りは止まらないが、大量取り込み中（検索 index が落ちている間）は、同じ取り込みでも遅くなる
  （全件の mode 取得は基準の約 55〜100ms に対し p99 約 70〜190ms）。worker で動くため画面は止まらないが、
  Select の一覧の更新は遅くなる。
- 実験の限界: 譜面が小さい（パースが軽い）。実際の譜面は 1 件あたりの CPU と I/O が大きいので、
  CPU の取り合いは実機のほうが重い。外付け HDD の I/O、Mac の QoS・省電力コア、egui と skin の描画は含まない。

## 原因の候補（確からしさの順）

| # | 候補 | 根拠 | 確かさ |
|---|---|---|---|
| A | スキャンのパースが全コアを使い、優先度の指定がない（Mac は QoS なし、Linux は nice なし、Windows のスレッドだけ below normal を別処理で使用） | コード上は確実。Linux の合成では影響が小さい | 実機（Mac）での確認が必要 |
| B | window thread の library.db 書き込みが、スキャンの書き込みトランザクションを待つ | 計測で最大 0.23〜1.0 秒。5 秒まで伸びうる | 計測済み（root の編集がスキャンと重なったとき） |
| C | 外付け HDD で、スキャンの並列読み取りがシークを増やし、同じディスクを読むバナー・プレビュー・Select の読み込みが遅くなる | HDD の挙動としては自然だが、計測していない | 仮説 |
| D | 完了時のキャッシュ破棄と、フォルダのランプ集計・バナーの一斉再読み込み | コード上の流れ。10 万件のランプ集計の時間は未測 | 仮説 |
| E | 取り込み中の検索 index の脱落で、Select の検索・フォルダ列挙が遅くなる | 計測で読み取りが約 2 倍 | 計測済み（画面は止まらない） |
| F | 外部スコア取り込みなど、window thread で同期実行される別の重い処理 | `import_external_scores` が同期呼び出し | スキャンとは別件。未計測 |

## 案（優先度・大きさ）

| 案 | 内容 | 優先度 | 大きさ |
|---|---|---|---|
| 0 | 手動スキャン（Library / Paths / Downloads）も `ScanPause::new()` を持たせ、Select の外では止める（起動時スキャンと同じ）。または、プレイに入る時点で中止する（#220 で扱う）。止める場所は書き込みトランザクションの外なので、既存の仕組みを再利用できる | **最高**（プレイ中の重さの直接の原因。実機ログの報告と一致） | 小（`song_scan.rs` の 1 か所 + テスト。止めた後の再開と完了通知の確認が要る） |
| 0b | provisional refresh・beatoraja 取り込み・`table-store` の書き込みと、window thread の `set_configured_song_roots` が衝突しないようにする。衝突時は window thread 側を待たせない（案 2・3 と同じ） | 高（実機で 3 回失敗） | 中 |
| 0c | `suppressed input bounce candidate` と `mix_clipping` の WARN を、レート制限または DEBUG にする | 中（スキャンとは独立。ログ量を減らす） | 小 |
| 1 | スキャン専用の rayon プールを作る（既定は論理コアの半分程度、最低 1。設定 `scan.threads`、0 = 自動）。プールのスレッドと `song-scan` を低優先度にする（Mac: QoS utility、Linux: nice、Windows: 既存の `lower_current_thread_priority` を再利用）。スキンのデコードと同じプールを共有しない | 高（Mac の体感に直結しうる。実機で効果を見る） | 小〜中 |
| 2 | window thread の `library.db` 書き込み（`publish_song_scope`・`reconcile_configured_song_roots`・設定読み直し）を worker に移す。結果はイベントで返す。移さない間の代替として、スキャン実行中は設定編集の publish を保留して完了後にまとめる | 高（確実に止まる経路。計測済み） | 中（設定編集 → 保存 → publish の整合に注意） |
| 3 | `boot.library_db` の busy timeout を短く（100ms 程度）し、失敗時は次のフレームで再試行する（案 2 までの暫定） | 中 | 小 |
| 4 | 完了時の再読み込みを段階的にする（一覧を先、バナー・ランプ集計は遅らせる）。外付け HDD では、同時に読む数を絞る | 中（HDD の実測が前提） | 中 |
| 5 | 大量取り込み中の検索 index の脱落を、Select 表示中は避ける、または Select に「スキャン中」を表示する | 低〜中 | 小〜中 |
| 6 | root ごとに「低速ディスク」扱い（同時読み取りを 1〜2 に制限）を設ける、または HDD を自動判定する | 中（HDD の実測後） | 中 |
| 7 | `import_external_scores` など、window thread で同期実行している重い処理を worker に移す（別 Issue にするのが妥当） | 低（スキャンとは別件） | 中 |
| 8 | 計測の整備: スキャン中の window thread のフレーム時間と、DB 待ちをログに出す。`--latency-event-loop-probe` が既存だが、スキャン中の起床遅れを日常的に取るには、ログに出す専用の項目を足す | 中（案 1 の効果確認に必要） | 小 |

案 1 と案 2 は互いに独立です。案 1 だけでは書き込み待ち（B）は消えません。

## 運営者に決めてほしいこと

0. 案 0（手動スキャンも Select の外で止める）を先に入れてよいか。#220（中止）とどちらで扱うか。
1. **Mac で、どの画面・どの操作が重くなるか**（Select の操作、Title の描画、起動直後、プレイ前の読み込みなど）と、
   そのときスキャンが動いていたかを教えてください。Linux の合成では CPU の取り合いだけでは再現しなかったため、
   案 1 の効果を測る前提の絞り込みが必要です。
2. 案 1（スレッド数と優先度）を先に入れてよいか。入れる場合、既定のスレッド数（コアの半分でよいか）。
3. 案 2（window thread の DB 書き込みを worker へ）を、段階 2 の対象にするか。
4. 外付け HDD の実測（Mac）を運営者に頼めるか。頼む場合、`RUST_LOG` 付きの起動ログ（`song scan complete` の
   各 ms 項目）と、同時に重くなった操作の記録がほしい。

## 未確認

- Mac（Apple Silicon）の QoS・省電力コア・egui と skin の描画込みの実測。
- 外付け HDD の冷えた状態での探索・パース。
- 10 万件のフォルダランプ集計（`select-folder-lamp`）の時間。
- 待ちの内訳（コミット待ちか、検索 index の作り直しか）。
- `import_external_scores` が window thread を止める時間。
- 実際の譜面の大きさ・音声ファイルを伴う取り込みの CPU 時間。

## 付記

- 取得できた数値は合成の小さい譜面と Linux の仮想ディスクの条件で、絶対値を実機に当てはめない。
  割合と傾向だけを根拠にしてください。
- 計測用のテストは `#[ignore]` で、通常のテストには影響しません。
