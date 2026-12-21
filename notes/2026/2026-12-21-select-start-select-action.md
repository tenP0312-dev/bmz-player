# 選曲のSTART / SELECT短押しの割り当て（Issue #246）

Arena oraja（`tenP0312-dev/oraja`、GPLv3）の `PlayerConfig` の `bmsirStartButtonAction` / `bmsirSelectButtonAction`、
`MusicSelectInputProcessor`、`PlayConfigurationView` を読み、動きだけを取り出して BMZ の構造へ Rust で書き直した（コードは写していない）。

## oraja の動き（仕様として取り出した点）

- 値は `option`（既定）/ `difficulty` / `key_mode`。START・SELECTで別々に持つ。
- 判別は `SelectHoldDetector`。押した時刻を覚え、350ms以上押していれば長押し（オプションパネル）、それより短く離せば短押し。
  割り当てが `option` のボタンは、押した瞬間に長押し扱い（従来どおり即オプション）。
- START+SELECT 同時押しは、離すまで両方の短押し・長押し判別を止める。START+鍵盤は従来どおり即オプションで、短押しにならない。
- 短押しの動作が実際に切り替わったときだけ OPTION_CHANGE 音を鳴らす。
- 難易度切替: まとめ表示は行の難易度を回し（切替先が1..5なら難易度段階を更新）、別々表示は `nextDifficultyBarIndex`（難易度順で同じ曲の次の行）。
- キー切替: 設定済みのキーモードを順に回し、一覧が空になるモードは飛ばす。

## BMZ での対応

- 設定: `select.start_button_action` / `select.select_button_action`（`SelectButtonAction`: `option` / `difficulty` / `key_mode`）。
  未指定のprofileは `option`。設定UI（BMZ メニュー・選曲の設定フォルダ）と6言語の文言を追加。
- 判別: `app/select_flow/button_action.rs`。長押し判定は350ms。押下状態の変化ごと（`update_select_option_panel`）と毎フレームで進める。
  オプションパネルへ渡す押下状態だけを差し替え、その他のE1/E2の用途（E1+E3等）は生の押下状態のまま。
- 難易度切替: まとめた行は `cycle_selected_difficulty_group`（#224）、別々表示は `next_difficulty_chart_index`
  （`select_support/difficulty_group.rs`。曲フォルダ＋鍵盤モードが同じ譜面を難易度→レベル→タイトルで並べ、次へ。末尾の次は先頭）。
- キー切替: 既存の鍵盤モードフィルター（`cycle_select_mode_filter`）。BMZでは一覧が空のモードの自動送りもそこで行う。
- 詳細オプション（実験）を使うスキンは、E1/E2の押し方が別系統なので対象外（従来のまま）。

未確認: 実機（キーボード・コントローラー・LR2/BMZスキンでの操作感）は未実施。確認手順はPR本文に記載。
