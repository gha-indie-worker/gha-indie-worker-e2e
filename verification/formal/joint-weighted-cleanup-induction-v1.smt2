; Inductive safety, two slots, arbitrary positive integer weights with sum <= u64 max.
; Integers model checked-u64 values, not bit-vector machine code. Atomic transitions
; and authoritative quiescence/reclamation receipts are assumptions.
(set-logic QF_LIA)
(define-fun max64 () Int 18446744073709551615)
(declare-const w0 Int)
(declare-const w1 Int)
(assert (and (> w0 0) (> w1 0) (<= (+ w0 w1) max64)))
(declare-const epoch Int)
(declare-const issued Int)
(declare-const retired Int)
(declare-const charged Int)
(declare-const published Bool)
(declare-const op Int) ; 0 issue, 1 cancel, 2 quiet, 3 reclaim, 4 publish, 5 restart
(declare-const slot Int)
(declare-const receipt_epoch Int)
(declare-const receipt_id Int)
(declare-const p0 Int) ; 0 registered, 1 active, 2 quiet, 3 reclaimed
(declare-const id0 Int)
(declare-const c0 Bool)
(declare-const p1 Int) ; 0 registered, 1 active, 2 quiet, 3 reclaimed
(declare-const id1 Int)
(declare-const c1 Bool)
(define-fun slot-valid ((p Int) (id Int) (c Bool) (n Int)) Bool
  (and (<= 0 p 3) (ite (= p 0) (= id 0) (and (> id 0) (<= id n))) (=> c (> p 0))))
(define-fun inv ((e Int) (n Int) (r Int) (b Int) (pub Bool) (a Int) (j Int) (x Bool) (d Int) (k Int) (y Bool)) Bool
  (and (<= 1 e max64)
       (slot-valid a j x n) (slot-valid d k y n)
       (= n (+ (ite (= a 0) 0 1) (ite (= d 0) 0 1)))
       (= r (+ (ite (= a 3) 1 0) (ite (= d 3) 1 0)))
       (=> (and (> j 0) (> k 0)) (distinct j k))
       (= b (+ (ite (= a 3) 0 w0) (ite (= d 3) 0 w1)))
       (<= 0 b max64) (<= 0 r n 2)
       (=> pub (and (= b 0) (= r n 2)))))
(define-fun restart () Bool (and (= op 5) published (< epoch max64)))
(define-fun publish () Bool (and (= op 4) (not published) (= retired 2) (= charged 0)))
(define-fun select0 () Bool (and (not published) (= slot 0)))
(define-fun match0 () Bool (and select0 (= receipt_epoch epoch) (= receipt_id id0)))
(define-fun issue0 () Bool (and (= op 0) select0 (= p0 0)))
(define-fun cancel0 () Bool (and (= op 1) match0 (= p0 1)))
(define-fun quiet0 () Bool (and (= op 2) match0 (= p0 1)))
(define-fun reclaim0 () Bool (and (= op 3) match0 (= p0 2)))
(define-fun p0n () Int (ite restart 0 (ite issue0 1 (ite quiet0 2 (ite reclaim0 3 p0)))))
(define-fun id0n () Int (ite restart 0 (ite issue0 (+ issued 1) id0)))
(define-fun c0n () Bool (and (not restart) (or c0 cancel0)))
(define-fun select1 () Bool (and (not published) (= slot 1)))
(define-fun match1 () Bool (and select1 (= receipt_epoch epoch) (= receipt_id id1)))
(define-fun issue1 () Bool (and (= op 0) select1 (= p1 0)))
(define-fun cancel1 () Bool (and (= op 1) match1 (= p1 1)))
(define-fun quiet1 () Bool (and (= op 2) match1 (= p1 1)))
(define-fun reclaim1 () Bool (and (= op 3) match1 (= p1 2)))
(define-fun p1n () Int (ite restart 0 (ite issue1 1 (ite quiet1 2 (ite reclaim1 3 p1)))))
(define-fun id1n () Int (ite restart 0 (ite issue1 (+ issued 1) id1)))
(define-fun c1n () Bool (and (not restart) (or c1 cancel1)))
(define-fun en () Int (ite restart (+ epoch 1) epoch))
(define-fun nn () Int (ite restart 0 (+ issued (ite (or issue0 issue1) 1 0))))
(define-fun rn () Int (ite restart 0 (+ retired (ite (or reclaim0 reclaim1) 1 0))))
(define-fun bn () Int (ite restart (+ w0 w1) (- charged (ite reclaim0 w0 0) (ite reclaim1 w1 0))))
(define-fun pubn () Bool (or publish (and published (not restart))))
(define-fun same () Bool (and (= en epoch) (= nn issued) (= rn retired) (= bn charged) (= pubn published) (= p0n p0) (= p1n p1) (= id0n id0) (= id1n id1) (= c0n c0) (= c1n c1)))
; Initialization, independent of predecessor.
(push)(assert (not (inv 1 0 0 (+ w0 w1) false 0 0 false 0 0 false)))(check-sat)(pop)
(assert (inv epoch issued retired charged published p0 id0 c0 p1 id1 c1))
; Inductive preservation for arbitrary transition sequence length.
(push)(assert (not (inv en nn rn bn pubn p0n id0n c0n p1n id1n c1n)))(check-sat)(pop)
; Cancellation or logical quiescence cannot refund or retire.
(push)(assert (or cancel0 cancel1 quiet0 quiet1))(assert (or (distinct bn charged) (distinct rn retired)))(check-sat)(pop)
; Stale receipt, including wrong slot identity, must not mutate anything.
(push)(assert (<= 1 op 3))(assert (or (distinct receipt_epoch epoch) (and (= slot 0) (distinct receipt_id id0)) (and (= slot 1) (distinct receipt_id id1))))(assert (not same))(check-sat)(pop)
; No reclaim of active or already reclaimed resource.
(push)(assert (= op 3))(assert (or (and (= slot 0) (distinct p0 2)) (and (= slot 1) (distinct p1 2))))(assert (not same))(check-sat)(pop)
; Exact weighted refund and one retirement per reclaim.
(push)(assert (or reclaim0 reclaim1))(assert (or (distinct rn (+ retired 1)) (distinct bn (- charged (ite reclaim0 w0 w1)))))(check-sat)(pop)
; No early publication, no epoch wrap and no duplicate publication.
(push)(assert publish)(assert (or (> charged 0) (distinct issued retired) (distinct retired 2)))(check-sat)(pop)
(push)(assert restart)(assert (or (<= en epoch) (> en max64) (distinct nn 0) (distinct rn 0)))(check-sat)(pop)
(push)(assert published)(assert (= op 4))(assert (not same))(check-sat)(pop)
; Positive witnesses: arbitrary invariant-state transition feasibility (not reachability).
(push)(assert issue0)(check-sat)(pop)
(push)(assert cancel1)(check-sat)(pop)
(push)(assert quiet0)(check-sat)(pop)
(push)(assert reclaim1)(assert (= (+ w0 w1) max64))(check-sat)(pop)
(push)(assert publish)(check-sat)(pop)
(push)(assert restart)(check-sat)(pop)
; Explicit counterexamples to incorrect variants of the guards/updates.
(push)(assert cancel0)(assert (not (inv en nn rn (- charged w0) pubn p0n id0n c0n p1n id1n c1n)))(check-sat)(pop)
(push)(assert quiet1)(assert (not (inv en nn rn (- charged w1) pubn p0n id0n c0n p1n id1n c1n)))(check-sat)(pop)
(push)(assert (= op 3))(assert select0)(assert (= p0 2))(assert (= receipt_id id0))(assert (distinct receipt_epoch epoch))(assert (not reclaim0))(check-sat)(pop)
(push)(assert (= op 4))(assert (not published))(assert (> charged 0))(assert (not publish))(check-sat)(pop)
