# 変わらない Skin Scene mesh の encode と転送の省略

実施日: 2026-12-31。基準 commit: `bb1dad8`。作業ブランチ: `claude/gpu-profile-mesh-reuse`。
[描画計画の軽量化](2026-12-31-play-plan-cpu.md)で見送った、renderer 側の再利用を実装した記録。

## 条件

- GPU のないクラウド VM（4 vCPU）、rustc 1.100.1、release build、wgpu の Vulkan は lavapipe（ソフトウェア）。
- `play_plan_profile` を一時的に改変し、1920x1080 の offscreen へ描いて `RenderFrameTimings` を平均した
  （改変は commit していない）。`data/skins/Tsubaki/play7.luaskin`、7K、64ノーツ、
  `BMZ_PLAN_PROFILE_READY=1`、warmup 300 + 計測 3000 フレーム。
- 変更前後のバイナリを交互に5回ずつ実行した中央値（最小〜最大）。

mesh は平均 4692 頂点（約 312KiB）/フレームで、そのうち 2547 頂点は前フレームと同じ頂点バッファだった。

## 結果（1フレームの CPU 時間の平均、µs）

| 項目 | 変更前 | 変更後 |
|---|---:|---:|
| `geometry_us` | 113.8（110.2〜120.2） | 66.4（62.3〜72.0） |
| `upload_us` | 63.2（56.1〜64.6） | 39.8（37.4〜43.8） |
| `encode_us` | 95.5（93.0〜98.5） | 92.7（90.1〜96.4） |

`queue_us`（約 10.7ms）は lavapipe の描画が大半で、差は出ていない。標準の play7 は mesh が無く、対象外。
同じ計測で描画計画の p50 も 166 → 82µs になったが、今回は描画計画のコードを変えていないため、
原因を確認しておらず、効果には数えない。

実機（GPU あり、Windows の DX12 / Vulkan）の時間と FPS は測っていない。

## 方法

- `PlanGeometry::meshes` を frame をまたいで持つ。同じ `Arc<MeshVertices>`・範囲・viewport の mesh が
  同じ byte 位置に来る場合は encode せず、mesh buffer へは書き換わった範囲だけを `write_buffer` する。
- 識別は `Arc` を持ち続けて行う。持っている間は評価側の `Arc::get_mut` が失敗するため、内容は変わらず、
  address も再利用されない。
- viewport・canvas の変更は viewport の比較で、スキンの入れ替えは別の頂点バッファになることで encode し直す。
  buffer の作り直し（容量の拡大）は全体を書き直す。device の作り直しは renderer ごと新しくなる。
  surface の再設定では device と buffer が残る。

## 一致の確認

`crates/bmz-render/src/renderer/tests/mesh_reuse.rs`。差し替え、長さの変化、viewport の変更、並べ替え、
全削除、buffer の拡大を続けて encode し、毎回の byte 列が作り直した場合と一致することと、
書き換え範囲だけを写した buffer が一致することを確認する。GPU テストは同じ列を描き、
新しい renderer の画素と比べる（lavapipe で成功。転送を省く不具合を入れると失敗することを確認）。
