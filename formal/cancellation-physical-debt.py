"""Bounded reference for physical hook debt; not a runtime refinement.
Two slots, two owner epochs, serialized transitions. A close racing an
already-running callback cannot certify its physical exit. A late revoker
that never acquires resources is outside this stored-hook model.
"""
from collections import deque
from itertools import product

UNUSED, ATTACHED, CAPTURED, RUNNING, DONE, CLOSED = range(6)
LIVE = (ATTACHED, CAPTURED, RUNNING)
# epoch, stopping, physically retired, debt, per-slot status
INITIAL = (1, False, False, 0, (UNUSED, UNUSED))
ACTIONS = tuple((op, g, i) for op, g, i in product(
    ('admit', 'capture', 'start', 'close', 'finish'), (1, 2), (0, 1))) + (
    ('stop', 0, 0), ('publish', 0, 0), ('restart', 0, 0))


def step(s, action, mutant=None):
    epoch, stopping, retired, debt, slots = s
    op, g, i = action
    if op == 'stop':
        return epoch, True, retired, debt, slots
    if op == 'publish':
        if stopping and not retired and (debt == 0 or mutant == 'early-publication'):
            return epoch, stopping, True, debt, slots
        return s
    if op == 'restart':
        if retired and epoch == 1:
            return 2, False, False, 0, (UNUSED, UNUSED)
        return s
    if retired or (g != epoch and not (mutant == 'omit-finish-epoch' and op == 'finish' and g < epoch)):
        return s
    v = slots[i]
    t = list(slots)
    if op == 'admit' and not stopping and v == UNUSED:
        t[i] = ATTACHED
        debt += 1
    elif op == 'capture' and stopping and v == ATTACHED:
        t[i] = CAPTURED
    elif op == 'start' and v == CAPTURED:
        t[i] = RUNNING
        if mutant == 'refund-on-start':
            debt -= 1
    elif op == 'close' and (v in (ATTACHED, CAPTURED) or (mutant == 'close-running' and v == RUNNING)):
        t[i] = CLOSED
        debt -= 1
    elif op == 'finish' and v == RUNNING:
        t[i] = DONE
        debt -= 1
    else:
        return s
    return epoch, stopping, retired, debt, tuple(t)


def violation(s, t, action):
    epoch, stopping, retired, debt, slots = t
    op, g, i = action
    if g and g != s[0] and t != s:
        return 'stale-epoch-effect'
    if op == 'close' and s[4][i] == RUNNING and t != s:
        return 'running-close-consumed-debt'
    if debt != sum(v in LIVE for v in slots):
        return 'debt-not-conserved'
    if retired and (not stopping or any(v in LIVE for v in slots)):
        return 'publication-with-live-debt'
    if epoch == s[0] and s[1] and not stopping:
        return 'reopened-admission'
    if epoch == s[0] and s[2] and t != s:
        return 'post-retirement-effect'
    return None


def explore(mutant=None):
    seen = {INITIAL: None}
    pending = deque([INITIAL])
    attempts = changes = 0
    predecessors = {}
    while pending:
        s = pending.popleft()
        for a in ACTIONS:
            t = step(s, a, mutant)
            attempts += 1
            changes += t != s
            error = violation(s, t, a)
            if error:
                trace = [a]
                while seen[s] is not None:
                    s, previous = seen[s]
                    trace.append(previous)
                return {'mutant': mutant, 'violation': error, 'trace': list(reversed(trace))}
            if s != t:
                predecessors.setdefault(t, set()).add(s)
            if t not in seen:
                seen[t] = (s, a)
                pending.append(t)
    # Existence of a settlement path, not fairness or universal liveness.
    quiet = {s for s in seen if s[2]}
    reachable = set(quiet)
    pending = deque(quiet)
    while pending:
        for pred in predecessors.get(pending.popleft(), ()):
            if pred not in reachable:
                reachable.add(pred)
                pending.append(pred)
    if not all(s in reachable for s in seen if s[1]):
        raise RuntimeError('stopped state cannot settle')
    if not any(s[0] == 2 and s[4] == (RUNNING, RUNNING) for s in seen):
        raise RuntimeError('missing concurrent debt witness')
    return {'states': len(seen), 'attempts': attempts, 'changes': changes,
            'stopped': sum(s[1] for s in seen), 'quiet': len(quiet)}


if __name__ == '__main__':
    result = explore()
    print(result)
    if result != {'states': 108, 'attempts': 2484, 'changes': 189, 'stopped': 90, 'quiet': 18}:
        raise RuntimeError('unexpected baseline')
    # Genuine completed epoch-1 receipt replayed while epoch 2 runs the same slot.
    prefix = [('admit', 1, 0), ('stop', 0, 0), ('capture', 1, 0),
              ('start', 1, 0), ('finish', 1, 0), ('publish', 0, 0),
              ('restart', 0, 0), ('admit', 2, 0), ('stop', 0, 0),
              ('capture', 2, 0), ('start', 2, 0)]
    state = INITIAL
    for action in prefix:
        next_state = step(state, action)
        if next_state == state or violation(state, next_state, action):
            raise RuntimeError('invalid replay fixture')
        state = next_state
    stale = ('finish', 1, 0)
    if step(state, stale) != state or step(state, ('publish', 0, 0)) != state:
        raise RuntimeError('old receipt changed new owner or allowed publication')
    if step(state, stale, 'omit-finish-epoch') == state:
        raise RuntimeError('missing genuine replay negative control')
    expected = {'early-publication': 'publication-with-live-debt',
                'refund-on-start': 'debt-not-conserved',
                'close-running': 'running-close-consumed-debt',
                'omit-finish-epoch': 'stale-epoch-effect'}
    for mutant, error in expected.items():
        witness = explore(mutant)
        if witness.get('violation') != error:
            raise RuntimeError(str(witness))
        print(witness)
    print('PHYSICAL_HOOK_DEBT_PASS 108 states 2484 attempts 189 changes 90 stopped 18 quiet 4 mutants')
