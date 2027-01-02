# main_state 関数の再利用

実施日: 2027-01-02。基準 commit: `a52c581b`。

## 背景

`LuaRuntimeStateScope::with_state` は、呼ばれるたびに `Lua::scope` で `main_state` の関数を作ります。この関数は finalizer 付きの userdata を残すため、フレーム数に比例して溜まり、GC がまとめて片付けるときに描画スレッドが数 ms 止まっていました。

## 変更

- `main_state` の関数を VM ごとに 1 回だけ作り、使い回します。呼び出し中の state は `with_state` の間だけ結び付けます。
- 入れ子・エラー・panic のどの場合も、外側の state へ戻します。`with_state` の外から呼ぶと Lua のエラーになります。
- 各操作の処理内容は変えていません。差分の多くは字下げの変更なので、空白を無視した表示が読みやすいです。

## 条件

- Windows 11、Vulkan、Windowed 1280×720、Immediate（VSync なし）、release build。
- 外部の Lua 製 7K スキン、同じ高密度譜面の autoplay、IR 送信なし。
- 基準は main `a52c581b`。比較するバイナリを交互に実行した中央値。CPU は 1 コア = 100%。

## 結果

| 1440FPS 制限、55 秒 × 各 2 回 | main | この変更 |
|---|---:|---:|
| 2ms を超えたフレーム（1 分あたり） | 5.4 / 4.4 | 0 / 3.3 |
| 3ms を超えたフレーム（1 分あたり） | 1.1 / 1.1 | 0 / 0 |
| 最長のフレーム | 4.9 / 3.6ms | 1.7 / 2.4ms |
| 平均 FPS | 1,330 / 1,324 | 1,328 / 1,331 |

main では約 16 秒ごとに長いフレームが出ていました。この変更の後は、その周期が見られません。平均 FPS は変わりません。

## 検証と未確認事項

- `cargo fmt --check`、`cargo clippy --workspace -- -D warnings`、`cargo clippy -p bmz-skin --all-targets -- -D warnings` 成功。
- `cargo test -p bmz-skin` 成功。追加: GC を止めて 5,000 フレーム評価しても Lua のメモリがほぼ増えないこと、panic の後に state が外れていること。
- **`unsafe` を 1 か所使います。** 借用した state へのポインタを `AtomicPtr` で渡すためです。ポインタは `with_state` の stack 上の値を指し、VM の lock を持っている間だけ有効で、戻る前（unwind を含む）に前の値へ戻します。根拠は `SAFETY` コメントに書きました。ここを重点的に見てください。
- 未確認: 排他全画面、手動プレイ、他の GPU・OS での効果。
