;; 一般的な「決まった幅で判定するだけ」のテスト用プラグイン（ABI v0）。
;;
;; Press: 未判定の候補のうち |delta| がいちばん小さいもの（同じなら古い方）を選び、
;;        |delta| が 20ms 以内 PG / 50ms GR / 100ms GD / 150ms BAD。それより外は何もしない。
;; Miss : POOR にして候補 0 を消す。
;; ほかの出来事は何もしない（callback_mask で Press と Miss だけ呼ばれる）。
(module
  (memory (export "memory") 1)

  (func (export "bmz_abi_version") (result i32) i32.const 0)
  (func (export "bmz_io_ptr") (result i32) i32.const 1024)
  (func (export "bmz_io_len") (result i32) i32.const 2048)

  ;; 答えの領域（2048）にプロファイルの語を書く。
  (func $w (param $i i32) (param $v i32)
    (i32.store
      (i32.add (i32.const 2048) (i32.mul (local.get $i) (i32.const 4)))
      (local.get $v)))

  (func (export "bmz_init") (result i32)
    (call $w (i32.const 1) (i32.const 1))        ;; rule_revision
    (call $w (i32.const 2) (i32.const 20))       ;; callback_mask = Press(4) | Miss(16)
    (call $w (i32.const 8) (i32.const 150000))   ;; candidate_early_us
    (call $w (i32.const 9) (i32.const 150000))   ;; candidate_late_us
    (call $w (i32.const 10) (i32.const 4))       ;; candidate_max
    (call $w (i32.const 13) (i32.const 1))       ;; early_bad_consumes
    ;; windows: PG GR GD BAD POOR(未使用)
    (call $w (i32.const 16) (i32.const 20000))  (call $w (i32.const 17) (i32.const 20000))
    (call $w (i32.const 18) (i32.const 50000))  (call $w (i32.const 19) (i32.const 50000))
    (call $w (i32.const 20) (i32.const 100000)) (call $w (i32.const 21) (i32.const 100000))
    (call $w (i32.const 22) (i32.const 150000)) (call $w (i32.const 23) (i32.const 150000))
    ;; gauge_delta: PG GR GD BAD POOR EPR（1/10000）
    (call $w (i32.const 36) (i32.const 100))
    (call $w (i32.const 37) (i32.const 100))
    (call $w (i32.const 38) (i32.const 50))
    (call $w (i32.const 39) (i32.const -200))
    (call $w (i32.const 40) (i32.const -400))
    (call $w (i32.const 41) (i32.const -100))
    (call $w (i32.const 42) (i32.const 2000))    ;; gauge_initial
    (call $w (i32.const 43) (i32.const 0))       ;; gauge_min
    (call $w (i32.const 44) (i32.const 10000))   ;; gauge_max
    (call $w (i32.const 45) (i32.const 8000))    ;; gauge_border
    ;; score_table（1/1000 点）
    (call $w (i32.const 48) (i32.const 1000))
    (call $w (i32.const 49) (i32.const 700))
    (call $w (i32.const 50) (i32.const 400))
    (call $w (i32.const 54) (i32.const 56))      ;; combo_break_mask = BAD | POOR | EPR
    i32.const 0)

  (func (export "bmz_event") (result i32)
    (local $kind i32) (local $n i32) (local $i i32) (local $best i32)
    (local $bestabs i32) (local $d i32) (local $c i32) (local $judge i32)
    ;; 答えの先頭 64 バイトを 0 にして、next_deadline を -1（なし）にする。
    (memory.fill (i32.const 2048) (i32.const 0) (i32.const 64))
    (i64.store (i32.const 2088) (i64.const -1))
    (local.set $kind (i32.load (i32.const 1024)))

    ;; Miss
    (if (i32.eq (local.get $kind) (i32.const 4)) (then
      (i32.store (i32.const 2048) (i32.const 1))   ;; action = Judge
      (i32.store (i32.const 2052) (i32.const 0))   ;; candidate 0
      (i32.store (i32.const 2056) (i32.const 4))   ;; POOR
      (i32.store (i32.const 2064) (i32.const 1))   ;; Consume
      (return (i32.const 0))))

    (if (i32.ne (local.get $kind) (i32.const 2)) (then (return (i32.const 0))))

    ;; Press: 未判定でいちばん近い候補を探す。
    (local.set $n (i32.load (i32.const 1076)))
    (local.set $best (i32.const -1))
    (local.set $bestabs (i32.const 2147483647))
    (block $done (loop $lp
      (br_if $done (i32.ge_u (local.get $i) (local.get $n)))
      (local.set $c (i32.add (i32.const 1088) (i32.mul (local.get $i) (i32.const 32))))
      (if (i32.eqz (i32.load offset=4 (local.get $c))) (then
        (local.set $d (i32.load offset=24 (local.get $c)))
        (if (i32.lt_s (local.get $d) (i32.const 0)) (then
          (local.set $d (i32.sub (i32.const 0) (local.get $d)))))
        (if (i32.lt_s (local.get $d) (local.get $bestabs)) (then
          (local.set $bestabs (local.get $d))
          (local.set $best (local.get $i))))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lp)))

    (if (i32.lt_s (local.get $best) (i32.const 0)) (then (return (i32.const 0))))
    (if (i32.gt_s (local.get $bestabs) (i32.const 150000)) (then (return (i32.const 0))))

    (local.set $judge (i32.const 3))
    (if (i32.le_s (local.get $bestabs) (i32.const 100000)) (then (local.set $judge (i32.const 2))))
    (if (i32.le_s (local.get $bestabs) (i32.const 50000)) (then (local.set $judge (i32.const 1))))
    (if (i32.le_s (local.get $bestabs) (i32.const 20000)) (then (local.set $judge (i32.const 0))))

    (i32.store (i32.const 2048) (i32.const 1))
    (i32.store (i32.const 2052) (local.get $best))
    (i32.store (i32.const 2056) (local.get $judge))
    ;; PG 以外は FAST(1) / SLOW(2) を付ける。
    (if (i32.ne (local.get $judge) (i32.const 0)) (then
      (local.set $c (i32.add (i32.const 1088) (i32.mul (local.get $best) (i32.const 32))))
      (i32.store (i32.const 2060)
        (select (i32.const 1) (i32.const 2)
          (i32.lt_s (i32.load offset=24 (local.get $c)) (i32.const 0))))))
    (i32.store (i32.const 2064) (i32.const 1))     ;; Consume
    i32.const 0)
)
