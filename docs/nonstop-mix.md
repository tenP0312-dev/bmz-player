# ノンストップミックス

曲をDJセットのようにつなぎ、曲間のロードや個別リザルトを挟まずに通しで遊ぶ機能の仕様です。
運営者のArena oraja（`docs/NONSTOP_MIX.md`）の動きを参考に、BMZの構成で作り直しています。
Issue [#162](https://github.com/tenP0312-dev/bmz-player/issues/162) の段階1（つないで遊ぶ仕組み）を扱います。
編集画面（段階2）とおまかせ生成（段階3）は含みません。

## 実装状況

| 内容 | 状態 | 場所 |
|---|---|---|
| セットの形・検査・JSON読み書き | 実装済み | `crates/bmz-nonstop` の `plan` / `store` |
| 合成（曲ごとの譜面を1本へ） | 実装済み | 同 `compile` |
| 曲ごとの音量（つなぎ4種のカーブ）を音声へ毎フレーム伝える仕組み | 実装済み（PR 2） | `bmz-nonstop::MixGains`、`bmz-gameplay::session::mix`、`bmz-audio` |
| ライブラリから読む → 合成 → 音源の準備 → セッション（通しプレイ） | 実装済み（PR 2。画面なし） | `bmz-player` の `screens/play_session/nonstop.rs` |
| 曲ごとの内訳、専用の記録 | 実装済み（PR 2。保存・読み出しまで） | `bmz-nonstop::breakdown` / `record` |
| ウィンドウでの通しプレイの起動（`--boot-nonstop`）、セット全体のリザルトと曲ごとの内訳の表示、専用の記録の保存 | 実装済み（PR 3。実機の確認は運営者） | `bmz-player` の `app/play_flow/nonstop.rs`、`screens/play_finish.rs`、`ui/auxiliary_panels/result.rs` |
| モード選択の入口、保存済みセットの一覧 → 準備 → 開始（コントローラーだけ）、遊べない理由の表示、Arena接続中は不可の表示 | 未実装（次のPR） | `bmz-player` |

合成・音量・通しプレイ・記録は自動テストで確認しています（ヘッドレスでオート再生を最後まで通す
テストを含みます）。音のつながり・フェードの実機確認は、ウィンドウで遊べるようになってから行います。

## 保存場所

`<プロファイル>/nonstopmix/` に置きます。

| パス | 内容 |
|---|---|
| `sets/<id>.json` | 保存したセット。ファイル名の `<id>` と中の `id` は同じにします |
| `records/` | セット専用の記録（PR 2）。通常の `score.db` には入れません |

`<id>` はASCIIの英数字・`_`・`-` で64文字までです。ほかの名前のファイルは一覧に出しません。
`id` と違う名前へコピーしたファイルは読み込みを断ります（別のセットとして扱いません）。
1ファイルは1MiBまでです。

## セットのJSON

```json
{
  "format_version": 1,
  "id": "night-run",
  "name": "夜通しミックス",
  "key_mode": "K7",
  "judge": "normal",
  "total_scale": 1.0,
  "no_bga": false,
  "tracks": [
    {
      "sha256": "<1曲目の譜面ファイルのsha256（64桁の16進）>",
      "title": "Song A",
      "in_ms": 0,
      "out_ms": 90000,
      "gain_db": 0.0
    },
    {
      "sha256": "<2曲目の譜面ファイルのsha256>",
      "title": "Song B",
      "in_ms": 16000,
      "out_ms": null,
      "gain_db": -2.0
    }
  ],
  "transitions": [
    { "type": "blend", "curve": "equal_power", "overlap_ms": 8000, "handoff_ms": 4000 }
  ]
}
```

`sha256` は譜面ファイルそのもののsha256です（`sha256sum chart.bms`）。ほかの項目は省けます。
省いた項目は下表の既定値になります。知らない項目名は、書き間違いを見逃さないよう読み込みを断ります。
`format_version` が新しすぎるファイルも断ります。

### セット

| 項目 | 既定 | 内容 |
|---|---|---|
| `format_version` | `1` | |
| `id` | 必須 | 保存名。上記の文字だけ |
| `name` / `description` / `author` | 空 | 表示用 |
| `key_mode` | `K7` | セット全体の鍵盤モード。違う曲は入れられません |
| `judge` | `normal` | `very_easy` / `easy` / `normal` / `hard` / `very_hard` / `average` / `strictest` |
| `total_scale` | `1.0` | セット全体のノーツ数から決めた既定TOTALへの倍率（0より大きく10まで） |
| `no_bga` | `false` | BGA・レイヤー・背景画像を使わない。記録は同じセットとして残る |
| `origin` | `manual` | 最初の案を作った生成器の名前 |
| `created_at` / `updated_at` | `0` | Unix時間（ms）。一覧は `updated_at` の新しい順 |
| `tracks` | 必須 | 1〜64曲 |
| `transitions` | 空 | 曲 `i` と `i+1` のつなぎ。空なら全て既定値、書くなら「曲数 − 1」個 |

判定はセット全体で1つです（主ルールのみ。判定プラグインは使いません）。
`average` / `strictest` は各曲の `#RANK` から決めます。`#DEFEXRANK` とBMSONの指定は換算せず
NORMALとして数え、警告を出します。

### 曲（`tracks[]`）

| 項目 | 既定 | 内容 |
|---|---|---|
| `sha256` | 必須 | 譜面の識別。読み込んだ譜面と一致しなければ合成を断ります |
| `md5` | 空 | 空か32桁の16進 |
| `title` / `subtitle` / `artist` / `genre` / `bpm` / `level` | 空・0 | 編集画面の表示用 |
| `in_ms` | `0` | 使う区間の開始（その曲の譜面内の時刻） |
| `out_ms` | `null` | 使う区間の終了。`null` は譜面の最後まで。`in_ms` より大きく |
| `gain_db` | `0` | 曲ごとの音量補正（−48〜+24） |
| `random` | `null` | 固定する `#RANDOM` の分岐 |
| `path` | なし | 譜面ファイルの場所（この環境だけの手がかり。共有時は書き出さない） |
| `lock_song` / `lock_range` | `false` | おまかせ生成が変えない（段階3） |

### つなぎ（`transitions[]`）

| `type` | 音 | 譜面 |
|---|---|---|
| `blend` | 2曲を重ね、音量を入れ替える | 重なりの中の `handoff_ms` で次の曲に替わる |
| `cut` | 前の曲を止めて次の曲をすぐ始める（80msの短い減衰つき） | つなぎ目で替わる |
| `fade_out` | 前の曲を `overlap_ms` かけて下げてから次の曲 | 次の曲の頭で替わる |
| `fade_in` | 前の曲を止め、次の曲を `overlap_ms` かけて上げる | 次の曲の頭で替わる |

| 項目 | 既定 | 内容 |
|---|---|---|
| `curve` | `equal_power` | `linear` / `equal_power` / `late`（前の曲を終盤まで大きく）/ `early`（次の曲を早く上げる） |
| `overlap_ms` | `8000` | blend: 重ねる長さ。fade: 下げる・上げる長さ（0〜60000） |
| `handoff_ms` | `4000` | blend: 次の曲の頭から数えた譜面交代位置（0〜`overlap_ms`） |
| `gap_ms` | `0` | cut・fade: 曲の間に入れる無音（0〜60000） |
| `locked` | `false` | おまかせ生成が変えない（段階3） |

テンポは合わせません（伸縮なし）。各曲は自分のBPMのまま流れます。

## 合成の規則

`bmz_nonstop::compile` が、読み込み済みの譜面（`PlayableChart`）とセットから、通常の譜面として遊べる
1本の譜面を作ります。判定・ゲージ・スキン・結果画面はこの譜面にそのまま働きます。

- **時刻**: セット時刻 = 譜面時刻 + 曲ごとのずれ。最初の曲が頭から始まらないときは2秒の助走を付けます。
  つなぎは前の曲の頭より前へは戻れません。
- **鍵盤を持つ曲**: 2つの譜面交代位置の間にいる1曲だけです。交代位置ちょうどの音符は次の曲に属します。
- **背景音**: 鍵盤を持たない曲の叩くノーツは、同じ時刻の背景音（BGM）に移します。
  どのキー音も1回だけ鳴り、二重にはなりません。地雷・不可視ノーツなどは鍵盤を持つ曲のものだけ残します。
- **音源**: 各曲の音源は、その曲の `SoundAssetRef` のまま（書庫内なら `pack.zip!/entry` の仮想パス）持ち越します。
  書庫は展開しません。音のIDは曲ごとに連続した範囲へずらし、`CompiledMix::track_of_sound` で曲に戻せます。
- **ロングノーツ**: 対の始点・終点が、1曲が鍵盤を持つ区間と使う区間の中にそろっているときだけ叩く対にします。
  交代位置・使う区間の端をまたぐときは、黙って削らずエラーにし、プレイを始めません。
  どちらの端も鍵盤を持たない曲のロングノーツは、始点の音だけを背景音にします。
  使う区間を広げるか、つなぎの位置を動かして避けてください。
- **終わりを開けた曲**（`out_ms: null`）: 最後の音までを使います。
- **見た目の速さ**: 合成後のtickは、鍵盤を持つ曲のBPM・STOP・SCROLL・SPEEDを窓ごとにつなぎ直して保ちます。
  交代位置には、その曲のその時点のBPMと、STOPの途中なら残りを入れます。小節線も交代位置に引きます。
- **BGA**: 鍵盤を持つ曲のBGAを出します。交代位置では、その曲がその時点で映しているものを引き継ぎます。
  `no_bga` のときはBGA・レイヤー・背景画像を持ち込みません。
- **音量**: 曲ごとの `gain_db` と `#VOLWAV` を `CompiledTrack::static_gain` に、つなぎの減衰を
  `CompiledMix::gain(track, set_ms)` に出します。再生側が鳴らし始めと鳴っている音の両方へ毎フレーム掛けます。
- **識別**: `CompiledMix::identity` は、遊ぶ内容（曲・区間・音量補正・つなぎ・判定・鍵盤モード・TOTAL倍率）の
  sha256です。名前・説明・作者・日時・`no_bga`・ロックは含めません。記録はこの単位で分けます。

使えないもの（エラー）: 鍵盤モードの違う曲、読み込んだ譜面とsha256が違う曲、スクラッチのフリーゾーンを
使う区間に含む曲、条件付き譜面（`#CONDITIONAL`）、叩けるノーツが1つもないセット。

合成後の譜面に持ち込まないもの: 曲ごとの判定ランク変更・BGM/KEY音量・テキスト・BGA不透明度/色・SWBGA・
keybound BGA。曲ごとの設定がセット全体へ漏れないようにしています。
`#TOTAL` はセット側に任せ（`metadata.total` は空）、倍率 `total_scale` は再生側がゲージ計算で掛けます。

## 曲ごとの音量（再生側）

つなぎの音量は、曲ごとの係数として音声側へ渡します。

- `CompiledMix::gains()` が、スレッドをまたいで共有できる音量表 `MixGains` を返します。
  `gain(曲, セット時刻ms)` は、曲ごとの固定の音量にフェード・カット・入れ替えのカーブを掛けた値です。
- `bmz-gameplay` の `GameSession::mix_gains`（`MixGainRuntime`）が、gameplayスレッドの更新ごとに
  譜面時刻の係数を求め、変わった曲だけ `AudioScheduler::set_track_gain` で送ります
  （差が0.002未満なら送りません）。
- `bmz-audio` は、曲ごとの音の範囲（`AudioEngine::set_mix_tracks`）に入る音へ、出力バッファごとに
  その係数を掛けます。鳴らし始める音にも鳴っている音にも同じように効くので、音ごとの音量や
  音量変更のコマンドを曲の全ての音へ送りません。audio callbackは係数の配列を読むだけで、
  待機・確保を増やしません。command queueでは同じ曲の更新を1つにまとめます。
- 係数は譜面時刻（＝セット時刻）で決まるので、一時停止中は動かず、リトライでは送り直します。
  リトライで音声エンジンを作り直したときは、`set_mix_tracks` も呼び直します。

## 通しプレイ（アプリ側）

`screens/play_session/nonstop.rs` が、通常のプレイと同じ経路へつなぎます。

1. `load_nonstop_mix(library_db, plan, options, on_progress)`: 各曲を `sha256` でライブラリから探して読み
   （`random` を指定した曲は `#RANDOM` を固定）、合成し、配置オプションなどをセット全体へかけ、
   全曲の音源をまとめて読み込みます。曲が無い・読めない・合成できない・使えないオプションのときは、
   `NonstopLoadError` で理由を返し、プレイを始めません。
2. `build_nonstop_play_session(loaded, profile, options, input_backend)`: 通常と同じセッションを作り、
   曲ごとの音量を付けます。
3. `nonstop_record(plan, compiled, session, played_at, options)`: 終わったセッションから、セット全体の結果と
   曲ごとの内訳を持つ記録を作ります。

ミックスでは次を固定します。
- 判定は主ルールのみで、判定プラグインは使いません。
- 通常の `score.db`・IR には保存しません（`score_save_disabled` を常に立てます）。
- 使えないオプション（理由を `nonstop_option_problems` が返します）: FREQ・再生速度、鍵盤数の変換
  （7K→9Kなど）、練習・対戦、リプレイ。配置オプション（RANDOMなど）はセット全体にかかります。
- 曲ごとの音量の解析（ラウドネス正規化）は使いません。
- 開始の余白（最初のノーツの前に足す時間）は足しません。セット側が助走を持ちます。

読み込みは、開始時に全曲の音源をまとめて読む方式です。曲数が多いとメモリを多く使い、開始まで時間が
かかります。

## 記録

専用の記録は `<プロファイル>/nonstopmix/records/<識別>.jsonl` に、1行1プレイで追記します。
識別は `MixPlan::identity_hash`（セットの内容）なので、曲・区間・つなぎ・判定・TOTAL倍率を変えると
別の記録になります。名前の変更では分かれません。

| 項目 | 内容 |
|---|---|
| `ex_score` / `max_ex_score` / `max_combo` | セット全体の結果 |
| `clear` / `clear_rank` / `gauge` / `gauge_value` | クリアの種類・強さの順位・使ったゲージ・終了時のゲージ |
| `total` / `tracks[]` | 判定の数と、曲ごとの内訳（その曲が鍵盤を持っていた間の判定。コンボは曲の頭で数え直す） |
| `options` | 配置オプションなどの覚え書き |

自己ベストはEXスコア、同じならクリアの強さ、それも同じなら新しいプレイです。壊れた行・新しすぎる版・
別の識別の行は読み飛ばし、読み飛ばした数を返します。通常の `score.db` には入れず、IRへも送りません
（[score-persistence.md](score-persistence.md)）。

## 遊ぶ（現在の入口）

モード選択の入口ができるまでは、コマンドラインから始めます。

1. 曲を曲フォルダへ入れてスキャンし、ライブラリへ登録します。
2. セットのJSONを `<プロファイル>/nonstopmix/sets/<id>.json` に置きます。`sha256` は譜面ファイルの
   `sha256sum` です。鍵盤モード（`key_mode`）は全曲で同じにします。
3. `bmz-player --boot-nonstop <id>` で始めます。`-a` を付けるとオートで通し再生します。

```bash
bmz-player --boot-nonstop night-run      # 通しプレイ
bmz-player --boot-nonstop night-run -a   # オートで通し再生
```

読み込めない・遊べないセット（曲がライブラリに無い、鍵盤モードの違い、ロングノーツが交代位置をまたぐ、
使えないオプションなど）は、理由を出してプレイを始めません。プレイ後は通常のリザルト画面の右側のパネルに、
セット全体の結果と曲ごとの内訳（PG・GR・GD・BD・PR・EX%・コンボ）、前回までの自己ベストが出ます。
結果は `nonstopmix/records/` に保存し、通常の記録・IRには入りません。
リザルト画面のリトライは、曲を読み直して同じセットを頭から始めます。

## 検証

```bash
cargo fmt --check
cargo clippy -p bmz-nonstop --all-targets --locked -- -D warnings
cargo test -p bmz-nonstop --locked
```

```bash
cargo test -p bmz-nonstop -p bmz-audio -p bmz-gameplay --locked
cargo test -p bmz-player --locked nonstop
```

テストは、時刻のずれ・背景音化・交代位置・ロングノーツがまたぐときのエラー・鍵盤モード違いの拒否・
tickと時刻の一致・つなぎごとの音量・JSONの読み書き・曲ごとの内訳・記録の読み書きに加えて、
3曲のセットをライブラリから読み、オートで最後まで通して、結果・内訳・曲ごとの音量を確認します。
結果の確定は、アプリが使う関数を通して、`score.db` に何も入らず、専用の記録だけが作られることを確認します。
ウィンドウでの表示・READYからの流れ・音のつながりは、実機で確認します。
