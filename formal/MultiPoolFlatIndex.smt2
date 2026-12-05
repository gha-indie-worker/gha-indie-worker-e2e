; Managed ledger flat charge storage: mathematical indexing, not CLR allocation proof.
(set-logic QF_NIA)
(declare-const pools Int)
(declare-const slots Int)
(declare-const i Int)
(declare-const j Int)
(declare-const p Int)
(declare-const q Int)
(define-fun size () Int (* pools slots))
(define-fun idx ((s Int) (k Int)) Int (+ (* s pools) k))
(assert (and (<= 1 pools) (<= pools 64) (<= 1 slots) (<= slots 65536) (<= size 1048576)))
(assert (and (<= 0 i) (< i slots) (<= 0 j) (< j slots) (<= 0 p) (< p pools) (<= 0 q) (< q pools)))
; 1 every flattened index in range, including Int32 bounds.
(push)(assert (or (< (idx i p) 0) (>= (idx i p) size) (> (idx i p) 2147483647)))(check-sat)(pop)
; 2 distinct rows cannot overlap.
(push)(assert (< i j))(assert (>= (idx i p) (idx j q)))(check-sat)(pop)
; 3 distinct columns in same row cannot overlap.
(push)(assert (< p q))(assert (= (idx i p) (idx i q)))(check-sat)(pop)
; 4 admitted dimensions imply int-sized array allocation arithmetic.
(push)(assert (or (< size 1) (> size 2147483647)))(check-sat)(pop)
; 5 maximum admitted product feasible.
(push)(assert (= pools 64))(assert (= slots 16384))(assert (= i 16383))(assert (= p 63))(assert (= (idx i p) 1048575))(check-sat)(pop)
; 6 wrong stride (pools-1) aliases adjacent rows.
(push)(assert (= pools 2))(assert (= slots 2))(assert (= i 0))(assert (= j 1))(assert (= p 1))(assert (= q 0))(assert (= (+ (* i (- pools 1)) p) (+ (* j (- pools 1)) q)))(check-sat)(pop)
