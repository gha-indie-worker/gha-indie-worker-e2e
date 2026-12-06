; Research algebra for finite resolved call graphs, per origin and effect bit.
; Direct facts and origin-mapped call edges are assumed complete/authentic.
; Not a proof of the compiler graph extractor, alias census, or guest semantics.
(set-logic QF_LIA)
(declare-const caller Bool)
(declare-const callee Bool)
(declare-const direct Bool)
(declare-const reach-caller Bool)
(declare-const reach-callee Bool)
(declare-const closed-caller Bool)
(declare-const closed-callee Bool)
(define-fun step () Bool (or caller callee))
; 1. An edge relaxation never removes an already-known effect.
(push)(assert caller)(assert (not step))(check-sat)(pop)
; 2. Initial direct facts are included in the collecting reachability solution.
(push)(assert (=> direct reach-caller))(assert direct)(assert (not reach-caller))(check-sat)(pop)
; 3. Soundness invariant: propagate only effects with a reachable witness.
; For a real edge caller -> callee, every callee witness extends to caller.
(push)
(assert (=> caller reach-caller))(assert (=> callee reach-callee))
(assert (=> reach-callee reach-caller))(assert step)(assert (not reach-caller))
(check-sat)(pop)
; 4. Least solution invariant: any closed upper bound remains an upper bound.
(push)
(assert (=> caller closed-caller))(assert (=> callee closed-callee))
(assert (=> closed-callee closed-caller))(assert step)(assert (not closed-caller))
(check-sat)(pop)
; 5. Completeness path induction: a closed solution containing the final
; direct fact includes that fact at every predecessor on its finite path.
(push)(assert closed-callee)(assert (=> closed-callee closed-caller))
(assert (not closed-caller))(check-sat)(pop)
; 6. A strict monotone two-bit update consumes at least one rank unit.
(declare-const w Bool)(declare-const u Bool)
(declare-const x Bool)(declare-const y Bool)
(define-fun rank ((a Bool)(b Bool)) Int (+ (ite a 1 0) (ite b 1 0)))
(push)(assert (=> w x))(assert (=> u y))
(assert (or (distinct w x) (distinct u y)))
(assert (<= (rank x y) (rank w u)))(check-sat)(pop)
; 7. For P nodes the sum of ranks is <= 2P; induction bounds strict updates.
(declare-const count Int)(declare-const potential Int)
(declare-const next Int)(declare-const cap Int)
(push)(assert (and (<= 0 count) (<= count potential) (<= potential cap)))
(assert (and (< potential next) (<= next cap)))
(assert (> (+ count 1) next))(check-sat)(pop)
; 8. Unknown is never permitted as a read-only effect.
(declare-const mut Bool)(declare-const writable Bool)(declare-const conflict Bool)
(define-fun grant () Bool (and (not u) (or (not w) (and mut writable)) (not conflict)))
(push)(assert u)(assert grant)(check-sat)(pop)
; 9. Known write requires explicit mutable request and writable authority.
(push)(assert w)(assert (or (not mut) (not writable)))(assert grant)(check-sat)(pop)
; 10. Negative control: a direct-only caller misses a transitive write.
(push)(assert (not caller))(assert (not direct))(assert callee)(assert step)(check-sat)(pop)
; 11. Nonvacuity: a known write with explicit, conflict-free authority is permitted.
(push)(assert w)(assert (not u))(assert mut)(assert writable)(assert (not conflict))
(assert grant)(check-sat)(pop)
