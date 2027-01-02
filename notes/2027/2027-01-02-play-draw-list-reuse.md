# プレイ画面の描画リストの再利用

実施日: 2027-01-02。基準 commit: `a52c581b`。

## 背景

プレイ画面では毎フレーム、`DrawCommand` と `SkinRenderItem` の数十 KB の `Vec` を確保して解放していました。Windows のヒープではこの大きさの確保が遅い経路に入り、描画スレッドの時間を使っていました。

## 変更

- 前のフレームの `Vec` を thread local に残して使い回します（新しい `frame_buffers.rs`）。個数と容量に上限を付け、異常に大きいフレームのメモリは残しません。
- スキンの value は、準備済みの計画の番号で引きます（名前の検索を省く）。計画がないときは従来どおり名前で探します。
- 所有している item は複製せずに移します。キャッシュされた item は従来どおり複製します。
- 描画の内容と順序、callback の評価回数は変えていません。

## 条件

- Windows 11、Vulkan、Windowed 1280×720、Immediate（VSync なし）、release build。
- 外部の Lua 製 7K スキン、同じ高密度譜面の autoplay、IR 送信なし。
- 基準は main `a52c581b`。比較するバイナリを交互に実行した中央値。CPU は 1 コア = 100%。

## 結果

| FPS 制限なし（3 回） | FPS |
|---|---:|
| この変更の前（※） | 1,715 |
| この変更の後（※） | 1,889（約 +10%） |

※ Lua の state 関数の再利用と、描画条件の分割キャッシュ（別 PR）を重ねた状態で、この変更の有無を比べた値です。この PR 単独の FPS は測っていません。

## 検証と未確認事項

- `cargo fmt --check`、`cargo clippy --workspace -- -D warnings`、`cargo clippy -p bmz-render --all-targets -- -D warnings` 成功。
- `cargo test -p bmz-render` 成功。追加: 容量が戻ること、個数と容量の上限。
- 未確認: 排他全画面、手動プレイ、他の GPU・OS での効果。
