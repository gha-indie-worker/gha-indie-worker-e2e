; Arbitrary finite prefix and ordinary burst budget; urgent safety dispatch
; stutters the rank, hence no wall-clock or unconditional progress guarantee.
; Abstract serialized FIFO with no repeated cooperation deferrals.
(set-logic QF_NIA)
(declare-const k Int)
(declare-const p Int)
(declare-const b Int)
(declare-const op Int)
(declare-const urgent Bool)
(declare-const ordinary Bool)
(assert (and (<= 1 k 65536) (<= 0 p 131071) (<= 0 b k) (<= 0 op 2)))
; op 0 dispatch, 1 append behind target, 2 remove preceding ordinary work
(define-fun u () Bool (and (= op 0) urgent))
(define-fun c () Bool (and (= op 0) (not urgent) ordinary (< b k)))
(define-fun d () Bool (and (= op 0) (not u) (not c)))
(define-fun served () Bool (and d (= p 0)))
(define-fun remove () Bool (and (= op 2) (> p 0)))
(define-fun np () Int (ite (or (and d (> p 0)) remove) (- p 1) p))
(define-fun nb () Int (ite c (+ b 1) (ite d 0 b)))
(define-fun rank ((x Int)(y Int)) Int (- (* (+ k 1) (+ x 1)) y))
(define-fun nr () Int (ite served 0 (rank np nb)))
; 1 inductive bounds
(push)
(assert (or (< np 0) (> np p) (< nb 0) (> nb k)))
(check-sat)
(pop)
; 2 positive rank while pending
(push)
(assert (and (not served) (<= nr 0)))
(check-sat)
(pop)
; 3 urgent priority
(push)
(assert (and (= op 0) urgent (or (not u) c d)))
(check-sat)
(pop)
; 4 ordinary not selected at burst cap
(push)
(assert (and c (= b k)))
(check-sat)
(pop)
; 5 every nonurgent dispatch strictly decreases rank
(push)
(assert (and (= op 0) (not urgent) (>= nr (rank p b))))
(check-sat)
(pop)
; 6 urgent dispatch does not discharge ordinary progress debt
(push)
(assert (and u (or (distinct np p) (distinct nb b) (distinct nr (rank p b)))))
(check-sat)
(pop)
; 7 append behind never increases rank
(push)
(assert (and (= op 1) (> nr (rank p b))))
(check-sat)
(pop)
; 8 removing earlier item lowers rank
(push)
(assert (and remove (>= nr (rank p b))))
(check-sat)
(pop)
; 9 ordinary dispatch never skips FIFO predecessor
(push)
(assert (and c (distinct np p)))
(check-sat)
(pop)
; 10 data dispatch resets burst
(push)
(assert (and d (distinct nb 0)))
(check-sat)
(pop)
; 11 target cannot settle without data dispatch at head
(push)
(assert (and served (or (not d) (distinct p 0))))
(check-sat)
(pop)
; 12 upper bound
(push)
(assert (> (rank p b) (* (+ k 1) (+ p 1))))
(check-sat)
(pop)
; 13 urgent at cap
(push)
(assert (and u (= b k)))
(check-sat)
(pop)
; 14 ordinary while target waits
(push)
(assert (and c (= p 0)))
(check-sat)
(pop)
; 15 forced data at cap
(push)
(assert (and d ordinary (= b k) (> p 0)))
(check-sat)
(pop)
; 16 target settlement
(push)
(assert served)
(check-sat)
(pop)
; 17 appended work while target waits
(push)
(assert (= op 1))
(check-sat)
(pop)
; 18 earlier cancellation
(push)
(assert remove)
(check-sat)
(pop)
