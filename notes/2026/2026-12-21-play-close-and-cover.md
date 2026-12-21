# Play終了演出: FAILED閉店と全画面の暗転 (Issue #250)

## 原因

- FAILEDは`PlayEndingTransition.failed`のとき、ヘッダー`close`だけ待って結果へ進んでいた
  (`result_flow/ending.rs`)。閉店演出がScene（`scenes[].timer = 3`）で`close`より長いと途中で切れる。
  timer 3の値自体は`failed_elapsed_ms`としてスキンへ渡っている。
  `timer_animation_duration_ms`はdestinationのdst時間しか見ず、Sceneの長さを数えていなかった。
- 判定プラグインのFAILEDも同じ`PlayState::Failed`から同じ経路を通る。
- 画面全体の暗転は、スキン座標をContainで写すとcanvasの外側の帯に届かない。帯にはcanvasより大きい
  部品が見えるため、左右にスキンが残った。

## 変更

- `timer_animation_duration_ms`にSceneの1周（`LoadedScene::cycle_ms`）を含め、FAILEDの待ちを
  `max(close, timer 3の長さ)`にした。
- 画面全体を覆うRect / Imageを帯まで広げた（`CanvasViewport::transform_cover_rect`）。

## 未確認

実機（Mac、1920x1050、BorderlessFullscreen、Arena oraja）の確認は運営者の環境で行う。
