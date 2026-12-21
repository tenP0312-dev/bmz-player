# 同じ曲の別難易度をまとめて選ぶ機能の調査（Issue #224 段階1）

Issue #224「同じ曲の別難易度をまとめて表示する」の段階1（調べて案を出す）の記録です。
コードの修正は含みません。運営者が下の案を選んでから段階2で入れます。
調査日は 2026-12-21、対象は fork main の `8777c0e` です。beatoraja は `exch-bms2/beatoraja` の `8f116bf`（master）を読みました。

関連する仕様は [select-folders.md](../../docs/select-folders.md)、[skin.md](../../docs/skin.md)、
[skin-compatibility.md](../../docs/skin-compatibility.md)、[controls.md](../../docs/controls.md) を参照してください。

## 結論

- BMZ には「同曲まとめ」の部品がすでに 3 つあります。(1) 同一曲フォルダを開く操作（beatoraja の `SHOW_SONGS_ON_SAME_FOLDER` 相当）、
  (2) 難易度フィルターが ALL 以外のときの LR2 風の絞り込み（同じ `folder_path` を 1 譜面にまとめる）、
  (3) LR2 スキン向けの難易度スロット（number 45..49、option 500..565、bargraph 105..109、act 92..96）。
  足りないのは、**ALL のままでも一覧が 1 曲 1 行になり、行の上で難易度を切り替える**ことです。
- beatoraja は標準では同曲をまとめません。選曲リストは譜面ごとに 1 行で、同一曲フォルダは明示操作で開きます。
  この点で issue の「beatoraja に近い動き」は、実際には LR2 の動きに近いものです。
- まとめる単位は `folder_path`（曲フォルダ）だけでは足りません。1 つのフォルダに別々の曲が入るパックがあり、
  `#DIFFICULTY` が無い譜面は難易度スロットに入りません。
- **おすすめは案B**（`folder_path` + タイトル系の照合でまとめた「曲行」を作る。DB 変更なし）を、設定で ON/OFF できる形で入れる方法です。
  先に案A（既存部品の組み合わせ）を入れて段階的に進める手もあります。

## 1. BMZ の現状

### 選曲リストの組み立て

- 入口は `crates/bmz-player/src/app/select_support/items.rs` の `load_items_for_stack_with_startup`
  （`select_list_build` フェーズ）です。`build_select_items_for_stack_with_startup` がスタックの末尾の種類
  （仮想フォルダ、コース、お気に入り、検索、同一曲フォルダ、難易度表、通常フォルダ、ルート）ごとに `SelectItem` を作ります。
  通常フォルダ・検索・難易度表のレベル・お気に入りの譜面は、**どれも譜面 1 件 = `SelectItem::Chart` 1 行**です。
- その後、同じ関数の中で「キー（モード）フィルター → 難易度フィルター → ソート → お気に入りフラグ」の順に適用します
  （`filters.rs` の `apply_select_mode_filter` / `apply_select_difficulty_filter` / `apply_select_sort`）。
  まとめの処理を入れるなら、この並びの中（難易度フィルターの隣）が自然な位置です。
- `SelectChartRow` は `chart: Option<ChartListItem>`（未所持の難易度表エントリは `None`）、`best_score`、`table_level`、
  お気に入りフラグなどを持ちます。`ChartListItem` に `folder_path` / `title` / `subtitle` / `difficulty_name` / `play_level` / `mode` があります。
- 一覧は専用ワーカーで非同期に組み、古い世代の結果は反映しません（[select-folders.md](../../docs/select-folders.md)）。
  この契約はまとめを入れても変えません。

### 近い既存の仕組み

| 仕組み | 場所 | 動き |
|---|---|---|
| 同一曲フォルダ | `app/select_flow/navigation.rs` の `same_folder_target`、`select_support/navigation.rs`、`select_list_loader` | 選択中の譜面の `folder_path` で `same_folder_path(..)` を開き、そのフォルダの譜面だけを並べる。同一曲フォルダの中ではもう一段開かない（beatoraja と同じ） |
| 難易度フィルター | `select_support/filters.rs` `apply_select_difficulty_filter` | ALL 以外のとき、`folder_path` ごとに譜面をまとめ、指定難易度があればそれ、無ければグループ内で最も高い難易度の譜面だけを残す。未所持の表エントリと非譜面行は対象外。キー操作と LR2 button 10 / 91..96 で切り替える |
| 難易度スロット（LR2） | `screens/select_model/enrichment.rs` `same_folder_difficulties`、`app/select_same_folder.rs` | 選択中の譜面の `folder_path` の譜面を `#DIFFICULTY`（1〜5 / BEGINNER〜INSANE・LEGGENDARIA）で 5 スロットに畳み、スロットごとの譜面数・最高レベル・最良クリアを返す。スコア保存時は該当スロットだけ更新する |
| スロットへの移動 | `app/select_flow/skin_events.rs`、`filters.rs` `sibling_chart_index` | 現在の一覧に移動先の譜面があればそこへスクロールし、無ければ同一曲フォルダを開く |
| スキンへの公開 | `bmz-render` の `SelectSameFolderDifficulty`（`scene/select.rs`） | LR2: number 45..49、option 500..565（難易度ごとに 有無/1/複数/ランプ）、bargraph 105..109、act 92..96 |

### 現状の限界

- `same_folder_difficulties` は `#DIFFICULTY` が 1〜5 の譜面しか数えません（`_ => continue`）。`#DIFFICULTY` の無い譜面は
  どのスロットにも入りません。サンプルテストでも、空の難易度の譜面は 5 スロットのどれにも入りません。
- 5 スロットは「LEGGENDARIA = INSANE」と畳むので、SPL は SPA / INSANE と同じスロットに入ります（同じスロットに複数あると
  最高レベルとベストクリアだけを返す）。
- `folder_path` だけで同じ曲とみなしています。`apply_select_difficulty_filter` も同様です。1 フォルダに別曲が混ざるパックでは、
  別曲が 1 つに畳まれることがあります。
- ALL のとき、一覧は譜面ごとに 1 行です。まとめ表示はありません。
- ソートは譜面行ごとに掛かります。まとめ後の行にどの譜面の値を使うかは決まっていません。

## 2. beatoraja と LR2 の動き

### beatoraja（ソースを読んだ範囲）

- **標準ではまとめません。** `DirectoryBar.getChildren(ModeFilter mode, boolean containsSameFolder)` には、
  `containsSameFolder == false` のとき同じ `SongData.getFolder()` の 2 件目以降を落とす分岐があります
  （`select/bar/DirectoryBar.java`）。ただしこの master のソースでは、この 2 引数版を呼ぶ箇所は見つかりませんでした。
  通常の描画は `getChildren()` で、譜面を全部返します。
- 同一曲フォルダは明示操作です。`MusicSelectCommand.SHOW_SONGS_ON_SAME_FOLDER` が、選択中の `SongBar` から
  `new SameFolderBar(selector, sd.getFullTitle(), sd.getFolder())` を作って開きます。すでに `SameFolderBar` の中なら何もしません。
  中身は `songdb.getSongDatas("folder", crc)` の全譜面です。つまり**フォルダ（曲フォルダの crc）が同じ曲の単位**です。
- 難易度の絞り込みは `BarManager` の `DifficultyFilter` です。`ALL` と、BEGINNER〜INSANE、SCRATCH / LONG NOTE / SPEED CHANGE CHART があります。
  この master では BEGINNER〜INSANE の判定が `#DIFFICULTY` ではなく「ノーツ数が最も近い区分」（0 / 500 / 700 / 1300 / 2700 付近）に
  なっていて、BMZ の `#DIFFICULTY` ベースの絞り込みとは違います。BMZ は LR2 の動きに合わせているので、ここは beatoraja に合わせません。
- 絞り込みの結果、一覧が空になるときは次の難易度・モードへ送ります（`BarManager` の trial ループ）。BMZ にはキー（モード）フィルターの自動送りだけがあります
  （`resolve_non_empty_mode_filter`）。
- スキンの参照は、譜面ごとの `chart_difficulty_0..5`（option 150..155）、`ref 89` などのお気に入り操作までです。
  同じ曲の別難易度のランプを 1 行に並べる専用 ID は beatoraja にはありません。
  beatoraja 向けスキンで「難易度ごとのランプ」を見せたいときは、譜面行をそのまま並べる（標準）か、スキン独自の工夫に頼ります。
- お気に入り（`favorite_song`）は同一 `folder` の全譜面へ掛かります。**曲単位の操作は beatoraja でも `folder` が単位**です。

### LR2（BMZ の仕様書とスキン参照から整理。LR2 本体のソースは読んでいません）

以下は [skin.md](../../docs/skin.md) の LR2 節（number 45..49、option 70..79 / 500..565、bargraph 105..109、button 10 / 91..96）と、
LR2 の一般的な動きの知識からの整理です。LR2 の実機は未確認で、**確認が必要**です。

- 一覧は 1 曲 1 バーで、難易度スロット（BEGINNER〜INSANE の 5 個）を右側に出し、スロットを選ぶ・難易度ボタンを押すと
  同じ曲の別難易度の譜面へ移ります。スロットごとにレベル数字とクリアランプが出ます。
- まとめの単位は同じ曲フォルダです。BMZ の `apply_select_difficulty_filter` のコメントも「所持譜面を親フォルダ単位でまとめ」としています。
- LR2 の難易度は `#DIFFICULTY` の 1〜5 です。無い譜面は難易度スロットに出ません。

### 比較

| 項目 | beatoraja | LR2 | BMZ 現状 |
|---|---|---|---|
| ALL の一覧 | 譜面ごとに 1 行 | 曲ごとに 1 行（難易度スロット付き） | 譜面ごとに 1 行 |
| まとめる単位 | 同一 `folder`（SameFolderBar のとき） | 同じ曲フォルダ | `folder_path` |
| 切替操作 | 同一曲フォルダを開いてカーソル移動 | 難易度ボタン / スロット | 難易度フィルター、act 92..96、同一曲フォルダ |
| スキンのランプ | 1 譜面 1 行（option 150..155 は選択中の譜面のみ） | スロットごと（option 500..565 等） | LR2 スキンのみ対応 |
| `#DIFFICULTY` が無い譜面 | 一覧に出る（フィルターは ALL のみ） | スロットに出ない | スロットに出ない。一覧には出る |

## 3. 案

「まとめる条件」は案ごとに違います。共通の注意は次です。

- **フォルダ単独では不十分**: 1 フォルダに別曲が並ぶパックがある。タイトルの照合を併用する。
- **タイトルの照合**: `[ANOTHER]` などの末尾の難易度表記を除いたタイトル + サブタイトルを正規化して比べる。
  BMZ には既存の「難易度表記を剥がす」処理は見つからなかったので、新しく作る必要があります。
- **鍵盤モードは分ける**: SP と DP の同名譜面は別の行にする（キー（モード）フィルターで先に絞るので、通常は問題ない）。
- **スロット外の譜面**: `#DIFFICULTY` が無い・範囲外の譜面は、グループ内でレベル順に「その他」として後ろへ並べる。

### 案A: 既存部品の組み合わせ（最小）

- **条件**: `folder_path` が同じ譜面を同じ曲とみなす（今の `apply_select_difficulty_filter` と同じ）。
- **表示と操作**: 新しい設定「同曲まとめ」ON のとき、ALL でも `apply_select_difficulty_filter` と同じ畳み込みを掛け、
  代表の 1 譜面だけを出す。代表は直前に選んだ難易度か、無ければグループ内の最高難易度。
  切替は既存の難易度ボタン（button 10 / 91..96、act 92..96）とキー操作。
- **難易度表・お気に入り・検索・ソート**: 難易度表（所持）・検索・お気に入りの各一覧にも同じ畳み込みを掛けると、
  難易度表の「このレベルの譜面」が別難易度の代表に置き換わって見えなくなるので、**通常フォルダと同一曲フォルダ以外には掛けない**。
  ソートは代表の譜面の値を使う。
- **DB**: 変更なし。
- **スキン互換**: LR2 スキンは既存のスロット参照がそのまま使える。beatoraja 系スキンは代表の 1 譜面しか見えず、
  別難易度は act 92..96 相当の操作が無いと選べない。
- **作業量**: 小（設定 1 つ、畳み込みの呼び出し条件、テスト）。
- **弱点**: 別曲が混ざるパックで曲が消える。`#DIFFICULTY` の無い譜面は、代表になれなかったとき選べなくなる。

### 案B: 曲行（SongGroup）を作る（おすすめ）

- **条件**: `folder_path` が同じ **かつ** 難易度表記を除いたタイトル + サブタイトル（正規化）が同じ譜面を 1 曲とする。
  アーティストは条件に含めない（差分作者で変わるため）。BGM（音源）は見ない。
  タイトルの照合に失敗する譜面は、単独の曲として残す（消えない）。
- **表示と操作**: 一覧の 1 行を「曲」にし、代表の譜面（直前の難易度 → 同じ難易度 → 最も近いレベル）の情報を出す。
  左右キー（既存の難易度操作）か act 92..96 で曲の中の難易度を切り替える。決定でその譜面を始める。
  `#DIFFICULTY` が無い譜面は、レベル順の「その他」スロットとして切り替えの末尾に入れる。
  同一曲フォルダを開く操作は残し、まとめの ON/OFF 設定でオフにしたときは今と同じ動きに戻す。
- **難易度表**: 表のレベルフォルダの中では**まとめない**（表の定義が譜面単位のため）。通常フォルダ・同一曲フォルダ・検索・お気に入りの譜面（FAVORITE CHART）には掛ける。
  所持している表エントリは、行内の難易度に「表のレベル」を持たせる。
- **お気に入り**: FAVORITE SONG は曲単位、FAVORITE CHART は譜面単位で今のまま。曲行では「選択中の譜面」に掛ける。
- **検索**: 検索結果は曲単位で出し、一致した譜面を代表にする。検索の件数上限（`max_search_results`）はまとめ後の行数で切る。
- **ソート**: タイトル / アーティストは曲で共通。LEVEL / BPM / CLEAR / SCORE / BP は代表の譜面の値を使う
  （beatoraja の「ソートは譜面ごと」と違う点を設定画面に明記する）。
- **DB**: 変更なし。まとめは一覧を組む時に決める。`library.db` / `score.db` のスキーマは変えない。
- **スキン互換**: 譜面行の `SelectRowSnapshot` はそのまま代表の譜面を指す。LR2 のスロット参照（number 45..49 / option 500..565 / bargraph 105..109）は
  今の `same_folder_difficulties` に「その他」を足すだけで使える。
  JSON / Lua スキン（beatoraja 系）向けには、BMZ 拡張の参照（例: 曲の難易度スロットごとのレベル・ランプ・選択中フラグ）を
  [skin.md](../../docs/skin.md) の BMZ 拡張の ID 範囲に追加する（既存 ID の意味は変えない）。
  追加しないスキンでは、代表の譜面 1 行だけが見え、これまでと同じに動く。
- **作業量**: 中（正規化関数、グループ化とスナップショット、ナビゲーション、スキン参照の追加、テスト、ドキュメント）。
- **弱点**: 「代表の譜面」の選び方、切替後のカーソル・スクロール位置、リザルトからの復帰（保存済みベストの反映）、
  フォルダのランプ分布の数え方（譜面単位を保つ）など、既存の契約に触れる箇所が多い。

### 案C: 専用の曲テーブル（DB で曲を持つ）

- **条件**: 取り込み時に曲 ID（フォルダ + 正規化タイトル）を `library.db` に保存し、手動の統合・分割もできるようにする。
- **表示と操作**: 案 B と同じ。まとめの修正（別曲として分ける・統合する）を設定画面から行える。
- **DB**: 変更あり（`charts` に曲 ID を足す、または曲テーブルを作る）。既存データの再計算と、スキャン時の更新が必要。
  破壊的変更の影響は大きく、移行・復旧方法の設計が必要。
- **スキン互換**: 案 B と同じ。
- **作業量**: 大。
- **弱点**: 一覧を組む時に決められる範囲なので、今の段階では効果に対してコストが大きい。案 B で誤判定が実際に問題になってから検討する。

### 比較

| | 案A | 案B | 案C |
|---|---|---|---|
| まとめ条件 | `folder_path` | `folder_path` + 正規化タイトル | 保存した曲 ID |
| 別曲の誤まとめ | あり | 少ない | ほぼ無し（手動修正可） |
| `#DIFFICULTY` 無しの譜面 | 代表になれないと見えない | 「その他」として選べる | 同左 |
| DB 変更 | なし | なし | あり |
| LR2 スキン | 既存参照で動く | 既存参照 + 「その他」 | 同左 |
| JSON / Lua スキン | 代表 1 行のみ | BMZ 拡張参照で拡張可 | 同左 |
| 作業量 | 小 | 中 | 大 |

## 4. おすすめと段階分け

案 B をおすすめします。理由は、(1) DB を変えずに別曲の誤まとめを抑えられる、(2) LR2 のスロット参照を活かせる、
(3) 設定で OFF にすれば今の動きに戻せて、既存ユーザーに影響しない、からです。

段階分け（段階 2 以降。段階 1 はこの記録まで）:

1. **段階 2-1（案 A 相当、小）**: 設定「同曲まとめ」を追加し、通常フォルダと同一曲フォルダで、ALL でも既存の畳み込みを掛ける。
   [controls.md](../../docs/controls.md) と [settings.md](../../docs/settings.md) を更新する。ここで効果と違和感を確かめる。
2. **段階 2-2（正規化とグループ化）**: 難易度表記を剥がすタイトル正規化を `bmz-player`（選曲側）に作り、
   `folder_path` + 正規化タイトルでグループ化する。別曲が混ざるパックと `#DIFFICULTY` 無しの譜面のテストを入れる。
3. **段階 2-3（スキン）**: LR2 の「その他」スロットと、JSON / Lua 向けの BMZ 拡張参照を追加する。
   [skin.md](../../docs/skin.md) と [skin-compatibility.md](../../docs/skin-compatibility.md) を更新する。
   同梱スキン（mz-select）での表示は別 Issue で扱うか、ここで決める。
4. **段階 3（任意）**: 誤判定が実際に問題になったら案 C を検討する。

## 5. 未確認・要確認

- LR2 の実機での動き（まとめの単位、`#DIFFICULTY` が無い譜面の扱い、切替の操作）は、この調査では確認していません。
  上の LR2 の記述は BMZ の仕様書とスキン参照からの整理です。
- beatoraja の `getChildren(mode, containsSameFolder=false)` を呼ぶ箇所は、この master では見つかりませんでした。
  別のブランチや派生では使われている可能性があります。
- `tenP0312-dev/oraja` は今回は読んでいません。
- 実装は行っていません。ビルド・テストは実行していません（文書のみの変更）。
- 運営者に決めてほしい点: (1) 案 A / B / C のどれにするか、(2) 既定を ON と OFF のどちらにするか、
  (3) 難易度表のレベルフォルダでもまとめるか（おすすめは「まとめない」）、(4) ソートで曲行が使う譜面（代表）の選び方。

## 段階2 実装記録（Arena oraja の動きに合わせた版）

運営者の指示で、案Bではなく Arena oraja（`tenP0312-dev/oraja`、GPLv3）の同曲まとめの**動き**に合わせて実装した。
oraja のコードは写さず、`BarManager`（`groupDifficultyBars` / `difficultyGroupKey` / `nextDifficultyBarIndex` /
`filterDifficultyBars`）、`SongBar`、`MusicSelectCommand`、`ContextMenuBar`、`PlayerConfig`、
`BarManagerDifficultyGroupingTest` を読んで挙動を取り出し、BMZ の構造へ Rust で書き直した。

oraja のコードから確認した動き（BMZ での対応先）:

- 設定 `bmsirSelectDifficultyDisplay`（`separate` 既定 / `lr2`）→ `select.difficulty_display`（`separate` / `grouped`）。
  `bmsirSelectDifficultyStage`（1..5、既定1）→ `select.difficulty_stage`。
- まとめる単位は `mode + folder`。フォルダが空の譜面は、譜面ごとに1行のまま。
- まとめる位置は、難易度フィルターの後・スコア読み込みとソートの前。
  `preservesChildSongBars()` が `true` を返すのは `AllChartsBar`（同一曲の全譜面）だけ。
  難易度表のレベルフォルダ・検索・コマンドフォルダなどは、まとめる対象。表のレベル・コメントは譜面ごとに持つ。
- 代表: 段階に合う譜面 → 段階より低い中で最も近い難易度 → 最も低い難易度（先頭）。直前に選んだ譜面（sha256）が行にあれば最優先。
  Issue のコメントは「無ければ最も高い難易度」と書くが、oraja のコードとテスト
  （`lr2StageUsesTheNearestLowerDifficultyThenTheLowestAvailable`）は上の動き。コードに合わせた。
- 切り替え: 並びは難易度（1..5、それ以外は後ろ）→ レベル → タイトル → sha256。末尾の次は先頭。
  切り替えた先が1..5なら段階を更新する。まとめた行は一覧を組み直し、別々表示は同じグループの次の行へ移る。
- 別々表示の `nextDifficultyBarIndex` は、見た目の並びではなく難易度順で同じ曲の次の行へ移る。

BMZ での差分と判断:

- 行の切り替えは、一覧を組み直さずに `select_items[selected_index]` を差し替える（`SelectChartRow.difficulty_group` に全譜面を持つ）。
  スコア・お気に入り・リプレイスロット・置き換え後の譜面情報は、まとめた行の中の全譜面へ同じ更新を掛ける（`for_each_variant_mut`）。
- 難易度のキー・ボタンは既存の「難易度フィルター」（キー0、LR2 button 10、event 309）を使い、まとめた行を選んでいるときだけ
  行の難易度切り替えとして働く。別々表示のキーは従来どおり難易度フィルターのままで、専用の切り替えキーは足していない
  （キーコンフィグ・既定割り当て・移行が増えるため）。別々表示の「難易度順で移動」は、既存の LR2 button 92..96・`act 92..96`
  （`sibling_chart_index`、難易度スロット）が担う。
- 設定UIは `difficulty_display` だけ。`difficulty_stage` は切り替えで更新する値で、画面には出さない。
- ランダム選曲（RANDOM SELECT）の候補は、oraja と同じく行の中の全譜面。

未確認: 実機（GPU・スキン描画・LR2 スキンのスロット表示）での確認は未実施。確認手順は PR 本文に記載。

