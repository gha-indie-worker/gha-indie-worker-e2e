; Fixed FIFO cohort: two initial read grants, one queued writer, one late reader.
; Serialized authenticated abstract operations; no new arrivals in this cohort.
; phase 0 absent, 1 queued, 2 granted, 3 running.
; STOP revokes access and queued/granted authority but retains running lifetime debt.
(set-logic QF_LIA)
(declare-const a Int)
(declare-const b Int)
(declare-const w Int)
(declare-const l Int)
(declare-const closed Bool)
(declare-const op Int)
(declare-const slot Int)
(declare-const auth Bool)
; op: start, cancel, finish, STOP, access
(assert (and (<= 0 op 4) (<= 0 slot 3)))
(define-fun active ((p Int)) Bool (>= p 2))
(define-fun inv ((x Int)(y Int)(z Int)(t Int)(c Bool)) Bool
 (and (or (= x 0) (<= 2 x 3)) (or (= y 0) (<= 2 y 3))
      (<= 0 z 3) (<= 0 t 3)
      (=> (active z) (and (= x 0) (= y 0) (not (active t))))
      (=> (> z 0) (not (active t)))
      (=> (and (not c) (= z 1)) (or (active x) (active y)))
      (=> (and (not c) (= t 1)) (> z 0))
      (=> c (and (or (= x 0) (= x 3)) (or (= y 0) (= y 3))
                 (or (= z 0) (= z 3)) (or (= t 0) (= t 3))))))
(assert (inv a b w l closed))
(define-fun current () Int (ite (= slot 0) a (ite (= slot 1) b (ite (= slot 2) w l))))
(define-fun start () Bool (and (= op 0) auth (not closed) (= current 2)))
(define-fun cancel () Bool (and (= op 1) auth (<= 1 current 2)))
(define-fun finish () Bool (and (= op 2) auth (= current 3)))
(define-fun stop () Bool (and (= op 3) (not closed)))
(define-fun access () Bool (and (= op 4) auth (not closed) (= current 3)))
(define-fun nc () Bool (or closed stop))
(define-fun raw ((p Int)(i Int)) Int
 (ite (and stop (distinct p 3)) 0
  (ite (= slot i) (ite start 3 (ite (or cancel finish) 0 p)) p)))
(define-fun na () Int (raw a 0))
(define-fun nb () Int (raw b 1))
(define-fun rw () Int (raw w 2))
(define-fun rl () Int (raw l 3))
(define-fun nw () Int (ite (and (not nc) (= rw 1) (= na 0) (= nb 0)) 2 rw))
(define-fun nl () Int (ite (and (not nc) (= rl 1) (= nw 0)) 2 rl))
(define-fun count ((x Int)(y Int)(z Int)(t Int)) Int
 (+ (ite (> x 0) 1 0) (ite (> y 0) 1 0) (ite (> z 0) 1 0) (ite (> t 0) 1 0)))
(define-fun debt ((x Int)(y Int)(z Int)(t Int)) Int
 (+ (ite (= x 3) 1 0) (ite (= y 3) 1 0) (ite (= z 3) 1 0) (ite (= t 3) 1 0)))
; 1 initial cohort
(push)
(assert (not (inv 2 2 1 1 false)))
(check-sat)
(pop)
; 2 induction
(push)
(assert (not (inv na nb nw nl nc)))
(check-sat)
(pop)
; 3 exclusive writer
(push)
(assert (and (active nw) (or (active na) (active nb) (active nl))))
(check-sat)
(pop)
; 4 late reader never bypasses a remaining writer
(push)
(assert (and (> nw 0) (active nl)))
(check-sat)
(pop)
; 5 STOP retains exactly running credits
(push)
(assert (and stop (distinct (debt a b w l) (debt na nb nw nl))))
(check-sat)
(pop)
; 6 no authority to start or access after closed
(push)
(assert (and closed (or start access)))
(check-sat)
(pop)
; 7 running receipt cannot be cancelled
(push)
(assert (and (= current 3) cancel))
(check-sat)
(pop)
; 8 unauthenticated operation cannot change state (STOP is trusted control)
(push)
(assert (and (not auth) (distinct op 3)
 (or start cancel finish access (distinct a na) (distinct b nb) (distinct w nw) (distinct l nl))))
(check-sat)
(pop)
; 9 queued writer cannot promote while earlier reader remains
(push)
(assert (and (= rw 1) (or (active na) (active nb)) (= nw 2)))
(check-sat)
(pop)
; 10 successful retirement/cancel decreases outstanding receipt count by exactly one
(push)
(assert (and (or cancel finish) (distinct (count na nb nw nl) (- (count a b w l) 1))))
(check-sat)
(pop)
; 11 closure revokes all nonrunning authority
(push)
(assert (and stop (or (= na 1) (= na 2) (= nb 1) (= nb 2)
                      (= nw 1) (= nw 2) (= nl 1) (= nl 2))))
(check-sat)
(pop)
; 12 no resurrection of closed cohort
(push)
(assert (and closed (or (not nc) (> (count na nb nw nl) (count a b w l)))))
(check-sat)
(pop)
; 13 feasible two simultaneous running readers
(push)
(assert (and start (= slot 1) (= a 3) (= b 2) (= w 1) (= l 1) (= na 3) (= nb 3)))
(check-sat)
(pop)
; 14 feasible last-reader physical completion promotes writer
(push)
(assert (and finish (= slot 0) (= b 0) (= w 1) (= l 1) (= nw 2)))
(check-sat)
(pop)
; 15 feasible writer finish promotes late reader
(push)
(assert (and finish (= slot 2) (= w 3) (= l 1) (= nl 2)))
(check-sat)
(pop)
; 16 feasible STOP retains both readers
(push)
(assert (and stop (= a 3) (= b 3) (= na 3) (= nb 3)))
(check-sat)
(pop)
; 17 feasible final retirement after STOP
(push)
(assert (and closed finish (= slot 0) (= a 3) (= b 0) (= w 0) (= l 0)
 (= (count na nb nw nl) 0)))
(check-sat)
(pop)
; 18 feasible running access before STOP
(push)
(assert access)
(check-sat)
(pop)
