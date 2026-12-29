; Sequential abstract drain protocol, assuming each admitted callback eventually settles.
; No fairness, wall-clock, concurrent execution, or implementation claim.
(set-logic QF_LIA)
(declare-const total Int)
(declare-const bound Int)
(declare-const r Int)
(declare-const d Int)
(declare-const i Int)
(declare-const a Bool)
(declare-const p Bool)
(declare-const op Int)
(define-fun inv ((rem Int) (done Int) (issued Int) (active Bool) (published Bool)) Bool
 (and (<= 0 total) (<= total bound) (<= 0 rem) (<= 0 done)
      (= (+ rem done) total) (= issued (+ done (ite active 1 0)))
      (<= 0 issued) (<= issued bound)
      (=> active (> rem 0)) (=> published (and (= rem 0) (not active)))))
(define-fun rank ((rem Int) (active Bool) (published Bool)) Int
 (ite published 0 (+ (* 2 rem) (ite active 0 1))))
(define-fun admit () Bool (and (= op 0) (not p) (not a) (> r 0) (< i bound)))
(define-fun settle () Bool (and (= op 1) (not p) a))
(define-fun publish () Bool (and (= op 2) (not p) (not a) (= r 0)))
(define-fun accepted () Bool (or admit settle publish))
(define-fun r2 () Int (ite settle (- r 1) r))
(define-fun d2 () Int (ite settle (+ d 1) d))
(define-fun i2 () Int (ite admit (+ i 1) i))
(define-fun a2 () Bool (or admit (and a (not settle))))
(define-fun p2 () Bool (or p publish))
; Establish the base case without assuming a pre-state invariant.
(push)(assert (<= 0 total))(assert (<= total bound))(assert (not (inv total 0 0 false false)))(check-sat)(pop)
(assert (inv r d i a p))
; Invariant, nonnegative ranking, exact descent per admitted action.
(push)(assert (not (inv r2 d2 i2 a2 p2)))(check-sat)(pop)
(push)(assert (< (rank r a p) 0))(check-sat)(pop)
(push)(assert accepted)(assert (distinct (rank r2 a2 p2) (- (rank r a p) 1)))(check-sat)(pop)
; Stuttering must not masquerade as progress.
(push)(assert (not accepted))(assert (distinct (rank r2 a2 p2) (rank r a p)))(check-sat)(pop)
; Budget sufficient for whole initialized inventory.
(push)(assert (not p))(assert (not a))(assert (> r 0))(assert (>= i bound))(check-sat)(pop)
; Exactly one progress class exists before publication; terminal rank iff published.
(push)(assert (not p))(assert (not (or a (and (not a) (> r 0) (< i bound)) (and (not a) (= r 0)))))(check-sat)(pop)
(push)(assert (distinct (= (rank r a p) 0) p))(check-sat)(pop)
(push)(assert p)(assert accepted)(check-sat)(pop)
; Initial rank 2*total+1, exact drain length under non-stuttering progress.
(push)(assert (= r total))(assert (= d 0))(assert (not a))(assert (not p))(assert (distinct (rank r a p) (+ (* 2 total) 1)))(check-sat)(pop)
; Nonvacuity: admission, settlement, publication and indefinite stutter are possible.
(push)(assert admit)(check-sat)(pop)
(push)(assert settle)(check-sat)(pop)
(push)(assert publish)(check-sat)(pop)
(push)(assert (not p))(assert (not accepted))(check-sat)(pop)
