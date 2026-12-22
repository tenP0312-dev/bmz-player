# 開発用フォルダ（target）の容量の測定

[Issue #309](https://github.com/tenP0312-dev/bmz-player/issues/309)。確定した手順は
[開発環境と動作確認](../../docs/development.md#ディスク使用量と片付け)にあります。

## 条件

- 2026-12-22、main `57dab85`、Rust 1.97.0、FFmpeg 6.1、Linux x86_64（4 CPU、15GB、クラウドの作業環境）。
- **macOSの値ではありません。** macOSは開発ビルドのデバッグ情報の置き方（split-debuginfo）が違うため、
  大きさも効果の割合もMacで変わります。
- 条件ごとに空の`target`を使い、`-p bmz-player --locked`でビルドしました。時間は1回の値で、
  同じ条件の再測定で1割ほど揺れます。GBは1024^3バイトです。
- 「直して再ビルド」は、`crates/bmz-player/src/lib.rs`の末尾に関数を1つ足してから測りました。

## release

| 項目 | 値 |
|---|---|
| 空からのビルド | 12分18秒、2.2GB |
| 直して再ビルド | 5分12秒、2.2GB |
| 実行ファイル | 106MB |

内訳は`deps`の`.rlib`が約1.2GB、`.rmeta`が約0.7GBです。
実行ファイルから記号を除く（`strip -s`）と80MBになりますが、`target`全体の約1%で、
配布物の記号とbacktraceの関数名が変わるため、設定は変えていません。

## 開発とテスト

「テストまで」は`cargo build`のあとの`cargo test --no-run`を含みます。
「直したあと」は、そこからさらに両方を作り直した時点の`target`です。

| 設定 | ビルド | テストまで | 直したあと | 実行ファイル | 時間（build / test） | 直して再ビルド（build / test） |
|---|---|---|---|---|---|---|
| 変更前 | 9.5GB | 16.4GB | 18.5GB | 1346MB | 668秒 / 251秒 | 49秒 / 56秒 |
| 変更前（再測定） | 9.5GB | 16.4GB | 18.5GB | 1346MB | 607秒 / 227秒 | 38秒 / 45秒 |
| 行番号だけ（全crate） | 5.3GB | 8.3GB | 10.2GB | 469MB | 535秒 / 186秒 | 28秒 / 38秒 |
| 依存crateは無し（自分のcrateは全部） | 7.1GB | 12.1GB | 14.2GB | 724MB | 529秒 / 286秒 | 48秒 / 54秒 |
| **両方（採用）** | 4.3GB | 6.8GB | 8.7GB | 297MB | 544秒 / 186秒 | 27秒 / 37秒 |

テストまでの内訳（大きい順）:

| 場所 | 変更前 | 採用後 |
|---|---|---|
| `debug/incremental` | 5.8GB | 3.5GB |
| `debug/deps` | 5.4GB | 2.2GB |
| `debug/examples` | 2.3GB | 0.3GB |
| `debug/build` | 0.4GB | 0.1GB |

incrementalを切る設定は、差分ビルドが遅くなるため試していません。

## 設定を入れたあとの確認

- releaseの実行ファイルは111,092,752バイトから111,091,456バイトで、実質同じです。
- 確認用の複製で`main`にpanicを差し込み、releaseとdevの両方で、自分のcodeと依存crate
  （`serde_json`）のpanicの表示にファイル名と行番号が出ることを確認しました。
  devのbacktraceでは、workspaceのcodeのframeにも行番号が出ます。
  releaseのframeに行番号が無いのは、変更前と同じくデバッグ情報が無いためです。
- main `a12da8d`を取り込んだ状態で、`cargo fmt --check`と
  `cargo clippy --workspace --all-targets --locked -- -D warnings`は成功しました。
  `cargo test --workspace --locked --no-fail-fast`は8403件成功、28件失敗、172件ignoreです。
  失敗はすべて、初期化していないスキンsubmodule（Luxez-Flat・mz-select）を読む`skin_loader`のテストです。
- 片付け用のscriptは、Linuxで表示と`--clean-debug`を実行しました。
  `--clean-all`とmacOSでは実行していません。
