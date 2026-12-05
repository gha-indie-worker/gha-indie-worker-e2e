# Actual Java / LLVM multi-pool trace refinement

One independent BigInt accounting oracle, identical operation histories, two actual host ledger adapters. Pins public Java main 4dc3c8b2ff0dbfdba34409e8b571266f5780183b (MultiPoolReservationLedgerV1.java blob 316cf61e29f7dc42355d9d99633d376d560cac5c) and LLVM main bb14ccbc5082c47a5e7a4da04da5522d92661b0c (MultiPoolReservationLedgerV1.hpp blob 88677b213ef1f0fde8b7924d93df7208a49593d5). Stage those files at their original paths, verify their blob SHA, then run:

```sh
node verification/multi-pool-actual-refinement-v1/trace.mjs generate > cases
node verification/multi-pool-actual-refinement-v1/trace.mjs oracle < cases > expected
javac -d classes src/main/java/dev/atto/runtime/memory/MultiPoolReservationLedgerV1.java verification/multi-pool-actual-refinement-v1/MultiPoolTrace.java
java -cp classes MultiPoolTrace < cases > java.trace
c++ -std=c++20 -O2 -pthread -I src/main/cpp/oreslang/runtime verification/multi-pool-actual-refinement-v1/trace.cpp -o trace
./trace < cases > llvm.trace
cmp expected java.trace
cmp expected llvm.trace
```

Exhaust all four-operation sequences over 20 operations and 4,096 seeded six-operation histories, plus four directed sequences. Unsigned maximum capacity, selected zero, all-or-nothing multi-pool reservation, two live receipt slots, foreign/stale/duplicate receipt acknowledgement, exact charge snapshots. The oracle never reuses a history ID. Actual tokens remain opaque and are normalized to the step that issued them. Sequential host differential only, not arbitrary-length histories, global token exhaustion, physical allocator reclamation, real guest execution, or a concurrency/linearizability proof. Separate existing concurrent source-local tests cover controlled overlapping reservations. No private source included.

## Rust, Cranelift and Forge

Rust main cf0747f635d5360332d7c0a65038deea0f8e94d0 and Cranelift main 89ed8e581493e652c6247b4e92d58ea1ba2c9a91 have identical actual ledger source blob a49463e0de0453c58026a7f1129699e468a12c76. Stage each separately at inputs/rs/src/multi_pool_reservation_ledger_v1.rs when compiling trace.rs. Execute both with checked arithmetic in debug and optimized mode. Forge main 3e849ffd6c71bd448e6eb160b66277853cf10fde contains the same header blob as LLVM, at runtime/MultiPoolReservationLedgerV1.hpp; compile the existing C++ adapter independently against that header. Identical implementation blobs are reused code, not independent implementations. All five compare against the original independent oracle; no guest support claimed.
