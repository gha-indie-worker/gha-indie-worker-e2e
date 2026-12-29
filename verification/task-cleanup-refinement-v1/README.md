# Actual host task cleanup trace refinement v1

Compare identical deterministic histories against an independent oracle and the real Rust and Wasm host ledger modules. The inputs are the public Rust main `a7565d250d406f62651a69f050b2092b19ae6d70`, `src/actor_task_lifecycle.rs` blob `043db5097e1f85d4bf7f176c517a487b1017789c`, and Wasm main `44d4a2f0ab8c2b7bdf3fb18656fb25c8786746d2`, `src/actor-task-lifecycle.mjs` blob `59f6590decc9dfa86070d3720af43eedd714b543`, `src/cleanup-capture-map.mjs` blob `62c9da9adaa8f56ab7987b39125443bbb2ce25f9`. Stage them under inputs/rs and inputs/wasm using those exact paths and verify Git blob identities. No credentials are needed for these public inputs.

```sh
node verification/task-cleanup-refinement-v1/trace.mjs generate > cases.txt
node verification/task-cleanup-refinement-v1/trace.mjs oracle < cases.txt > expected.txt
node verification/task-cleanup-refinement-v1/trace.mjs wasm < cases.txt > wasm.txt
rustc --edition=2021 -C overflow-checks=yes verification/task-cleanup-refinement-v1/trace.rs -o rust-trace
./rust-trace < cases.txt > rust.txt
cmp expected.txt wasm.txt
cmp expected.txt rust.txt
```

Repeat rustc with -O. The corpus exhausts all four-operation words over 17 operations for two initially completed guest turns with two and one registered captures; adds each cancellation/STOP cut before, within and after 1..64 ordinal drains, quarantine scenarios and explicit mixed controls. Compare normalized success/denial, ordinal, task stage, cancellation, outstanding slots and quiescence. Error taxonomy is deliberately not normalized beyond accept/deny. The ledger methods assume trusted physical scheduler receipts; this is sequential host refinement only, not allocator instrumentation, concurrent scheduling, actual guest execution, authentication or a whole-compiler test. Other backends remain unqualified.

## Mutation controls

Run `node verification/task-cleanup-refinement-v1/mutations.mjs` with the same pinned source inputs. Four isolated fault classes per implementation must compile/run to completion and disagree with the independent oracle. A compilation error, crash, timeout, truncated output or baseline mismatch fails the gate. Only temporary copies are modified; no production source changes. These are bounded semantic test controls, not a comprehensive mutation score.
