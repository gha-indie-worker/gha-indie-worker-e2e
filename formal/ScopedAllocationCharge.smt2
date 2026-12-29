; One pool projection of the scoped allocator. Serialized events; successful
; allocate/free reports are trusted; peer charges fixed during this transition.
(set-logic QF_LIA)
(declare-const cap Int)
(declare-const peer Int)
(declare-const n Int)
(declare-const held Bool)
(declare-const backed Bool)
(declare-const op Int) ; reserve, allocate, free, refund
(define-fun used ((h Bool)) Int (+ peer (ite h n 0)))
(define-fun inv ((h Bool) (b Bool)) Bool (and (=> b h) (<= (used h) cap)))
(assert (and (<= 0 peer) (<= 1 n) (<= cap 18446744073709551615) (<= 0 op) (<= op 3) (inv held backed)))
(define-fun reserve () Bool (and (= op 0) (not held) (<= n (- cap peer))))
(define-fun allocate () Bool (and (= op 1) held (not backed)))
(define-fun release () Bool (and (= op 2) backed))
(define-fun refund () Bool (and (= op 3) held (not backed)))
(define-fun nh () Bool (or reserve (and held (not refund))))
(define-fun nb () Bool (or allocate (and backed (not release))))
; Induction: live backing implies charge, and charge fits capacity.
(push)(assert (not (inv nh nb)))(check-sat)(pop)
; Backing release alone cannot refund.
(push)(assert release)(assert (distinct (used nh) (used held)))(check-sat)(pop)
; Refund releases exactly this reservation, not peer debt.
(push)(assert refund)(assert (distinct (- (used held) (used nh)) n))(check-sat)(pop)
; Rejection leaves state unchanged.
(push)(assert (not (or reserve allocate release refund)))(assert (or (distinct held nh) (distinct backed nb)))(check-sat)(pop)
; Incorrect early refund would leave live backing uncharged.
(push)(assert held)(assert backed)(assert (= op 3))(assert (not (inv false backed)))(check-sat)(pop)
; Nonvacuity: refund after failed/no allocation at full charge.
(push)(assert refund)(assert (= (used held) cap))(check-sat)(pop)
