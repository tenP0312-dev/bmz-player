# 描画条件と Lua 用テキストの再利用

実施日: 2027-01-02。基準 commit: `a52c581b`。

## 背景

スキンの描画条件の文字列は毎フレーム同じですが、そのたびに `||` / `&&` / `or` / `and` で分割し、プロパティ名を引いていました。Lua へ渡すテキストの表も、内容が同じでも毎フレーム作り直していました。

## 変更

- 条件の文字列を分割した結果を thread local に残します（上限 8,192 件）。**残すのは分割の結果だけで、各項の評価は毎回行います。** stateful callback の評価は省きません。
- `lua_main_state_text_values` は、参照 ID と内容が前回と同じなら前回の `Arc` を返します。テキスト自体は毎回求めて比べます。
- 有効オプションは、計算済みの計画のものを使います。

## 条件

- Windows 11、Vulkan、Windowed 1280×720、Immediate（VSync なし）、release build。
- 外部の Lua 製 7K スキン、同じ高密度譜面の autoplay、IR 送信なし。
- 基準は main `a52c581b`。比較するバイナリを交互に実行した中央値。CPU は 1 コア = 100%。

## 結果

| FPS 制限なし（3 回） | FPS |
|---|---:|
| この変更の前（※） | 1,678 |
| この変更の後（※） | 1,715（約 +2%） |

※ Lua の state 関数の再利用（別 PR）を重ねた状態で、この変更の有無を比べた値です。この PR 単独の FPS は測っていません。効果は小さめです。

## 検証と未確認事項

- `cargo fmt --check`、`cargo clippy --workspace -- -D warnings`、`cargo clippy -p bmz-render --all-targets -- -D warnings` 成功。
- `cargo test -p bmz-render` 成功（既存のテストのみ。条件の評価結果は変わりません）。
- 未確認: 排他全画面、手動プレイ、他の GPU・OS での効果。
