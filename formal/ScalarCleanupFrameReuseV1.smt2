; Abstract serialized three-slot scalar cleanup and recycle reference.
; One observed slot and arbitrary selected slot; two captures 11 then 22.
; Epoch is uint32 as in the restricted compiled Wasm task ABI.
; No proof of emitted code, allocator free-list structure, or weak memory.
(set-logic QF_LIA)
(define-fun M () Int 4294967295)
(declare-const slot Int)
(declare-const target Int)
(declare-const op Int)
(declare-const token Int)
(declare-const gen Int)
(declare-const stage Int)
(declare-const count Int)
(declare-const dirty Bool)
; stage 0 closed/free, 1 unstarted, 2 first suspension,
; 3 second suspension, 4 completed. op 0 alloc, 1 resume,
; 2 close, 3 request, 4 result. A completed frame has no active
; captures but may retain payload until close.
(assert (and (<= 0 slot 2) (<= 0 target 2) (<= 0 op 4) (<= 0 token M)))
(define-fun inv ((g Int)(s Int)(n Int)(d Bool)) Bool
 (and (<= 0 g M) (<= 0 s 4) (=> (> s 0) (> g 0))
      (= n (ite (= s 2) 1 (ite (= s 3) 2 0)))
      (=> (<= s 1) (not d)) (=> (or (= s 2) (= s 3)) d)))
(assert (inv gen stage count dirty))
(define-fun selected () Bool (= slot target))
(define-fun auth () Bool (and (> token 0) (= token gen)))
(define-fun allocate () Bool (and selected (= op 0) (= stage 0) (< gen M)))
(define-fun resume () Bool (and selected (= op 1) auth (<= 1 stage 3)))
(define-fun close () Bool (and selected (= op 2) auth (<= 1 stage 4)))
(define-fun request () Bool (and selected (= op 3) auth (<= 2 stage 3)))
(define-fun result () Bool (and selected (= op 4) auth (= stage 4)))
(define-fun accepted () Bool (or allocate resume close request result))
(define-fun ng () Int (ite allocate (+ gen 1) gen))
(define-fun ns () Int (ite allocate 1 (ite resume (+ stage 1) (ite close 0 stage))))
(define-fun nn () Int
 (ite close 0 (ite resume (ite (= stage 3) 0 (+ count 1)) count)))
(define-fun nd () Bool (ite close false (ite allocate false (or dirty resume))))
(define-fun drains () Bool (or close (and resume (= stage 3))))
(define-fun emitted () Int (ite drains count 0))
(define-fun first () Int (ite (= emitted 2) 22 (ite (= emitted 1) 11 0)))
(define-fun second () Int (ite (= emitted 2) 11 0))
; 1 base
(push)
(assert (not (inv 0 0 0 false)))
(check-sat)
(pop)
; 2 inductive preservation
(push)
(assert (not (inv ng ns nn nd)))
(check-sat)
(pop)
; 3 non-target peer byte-state projection stutters; no cleanup
(push)
(assert (and (not selected) (or accepted (distinct ng gen) (distinct ns stage)
             (distinct nn count) (distinct nd dirty) (distinct emitted 0))))
(check-sat)
(pop)
; 4 stale handles cannot resume, close or query
(push)
(assert (and (>= op 1) (not auth) accepted))
(check-sat)
(pop)
; 5 ordinary denial leaves modeled frame and output unchanged
(push)
(assert (and (not accepted) (or (distinct ng gen) (distinct ns stage)
             (distinct nn count) (distinct nd dirty) (distinct emitted 0))))
(check-sat)
(pop)
; 6 accepted allocation increments exactly once without wrap
(push)
(assert (and allocate (or (distinct ng (+ gen 1)) (> ng M) (<= ng gen))))
(check-sat)
(pop)
; 7 saturation denies reuse
(push)
(assert (and (= gen M) allocate))
(check-sat)
(pop)
; 8 close scrubs all modeled payload and obligations
(push)
(assert (and close (or (distinct ns 0) (distinct nn 0) nd)))
(check-sat)
(pop)
; 9 cleanup exact count and LIFO
(push)
(assert (and drains (or (distinct emitted count)
             (and (= count 2) (or (distinct first 22) (distinct second 11)))
             (and (= count 1) (or (distinct first 11) (distinct second 0)))
             (and (= count 0) (or (distinct first 0) (distinct second 0))))))
(check-sat)
(pop)
; 10 resume to DONE consumes captures exactly once
(push)
(assert (and resume (= stage 3) (or (distinct ns 4) (distinct nn 0) (distinct emitted 2))))
(check-sat)
(pop)
; 11 closed/completed or denied cleanup cannot emit
(push)
(assert (and (or (= stage 0) (= stage 4) (not drains)) (distinct emitted 0)))
(check-sat)
(pop)
; 12 a prior generation cannot authorize the newly allocated handle
(push)
(assert (and allocate (= token gen) (= token ng)))
(check-sat)
(pop)
; 13 feasible immediate reuse while another slot is addressed by model
(push)
(assert (and allocate (> gen 0) (< gen M)))
(check-sat)
(pop)
; 14 feasible close after first suspension
(push)
(assert (and close (= stage 2) (= emitted 1)))
(check-sat)
(pop)
; 15 feasible complete after second suspension
(push)
(assert (and resume (= stage 3) (= emitted 2)))
(check-sat)
(pop)
; 16 feasible completed close without duplicate cleanup
(push)
(assert (and close (= stage 4) (= emitted 0)))
(check-sat)
(pop)
; 17 feasible max epoch still permits terminal close
(push)
(assert (and (= gen M) close))
(check-sat)
(pop)
; 18 feasible rejected stale close of a live successor
(push)
(assert (and selected (= op 2) (= stage 2) (> token 0) (< token gen) (not accepted)))
(check-sat)
(pop)
