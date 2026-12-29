# Oreslang

Oreslang is a statically typed GraalVM/Truffle language with nominal typing by default, explicit structural-call opt-ins, actor-oriented concurrency, hot-loadable code generations, and deny-by-default isolate capabilities.

This repository contains the Java/Truffle reference implementation.

The language is intentionally opinionated:

- static nominal typing by default, with explicit structural compatibility at selected call boundaries;
- private functions by default (`fnc`), with `pub` for exported functions;
- class methods omit `fnc` and have an implicit `self` receiver;
- one return value only (tuples/arrays/records are ordinary single values);
- `val`, `const`, and `let` are the only variable declarations;
- actor heaps are isolated: mutable values are never shared between actors;
- immutable/sendable values may be message-passed, and explicitly frozen regions may be shared read-only;
- isolates are stricter security boundaries for FaaS/mobile workloads, with host access denied and Oreslang APIs capability-gated by default;
- JIT, AOT/interpreter, and AOT-host + guest-JIT hybrid execution profiles;
- file-granular incremental compilation with stable code-unit/package identities and reverse-dependency invalidation;
- flat optional file namespaces and flat modules (neither may nest);
- class-level `static fnc` functions separated from receiver methods;
- first-class function aliases/types and block-only `|args| -> { ... }` lambdas;
- lexical closures with persistent captured environments;
- affine ownership, move checking, borrows, immutable-by-default parameters, and `Type mut name` owned-mutation syntax - see [ft borrow, ft copy, ft take, ft share]
- hot reload creates a fresh versioned guest context/generation without requiring FFI or dynamic native libraries;
- direct method calls reuse shared class method definitions; instance/actor methods are direct-call-only, and callbacks use explicit lambdas instead of implicit bound-method values;
- multiple named modules may appear in one source file;
- explicit `return` statements;
- generics, tuples, arrays, complex numbers, futures/`await`, lambdas, `defer`, and `try/catch/finally` are language-level features.

The first implementation is developed on a feature branch and will land with an executable Truffle skeleton, grammar/specification, examples, tests, and CI.
# ores-zen-infra

Infrastructure and provider-ingress security boundary for ORES Zen.

## Current implementation status

This repository now contains executable, CI-tested ingress components; it is no longer documentation-only. It is **not yet a complete production deployment**.

Implemented and tested:

- `edge/worker.mjs`: thin public callback edge with reviewed route allowlisting, bounded streaming body reads, exact-byte forwarding, fail-closed private service binding, and removal of every caller-supplied `x-ores-*` header.
- `src/lib.rs`: provider-verification core for Slack raw-body `v0` HMAC verification, Zendesk timestamp + raw-body HMAC verification, replay-window checks, Google OIDC verified-claim policy, route-bound private-hop v2 HMAC minting, and canonical internal-header checks.
- committed `Cargo.lock`, strict rustfmt/check/Clippy/tests/RustSec gates, pinned GitHub Actions, and Node edge tests.
- database-side routing authority in `ores-zen-orm-core.integration_routes`, which makes provider route identities globally unambiguous and provider/integration constrained.

Still required before production callback traffic:

1. a private verifier service adapter that resolves `integration_routes` plus per-integration secret references and calls the verification core;
2. cryptographic Google JWT/OIDC signature verification against current Google keys/JWKS **before** `validate_verified_google_oidc_claims` is called;
3. secret-store/broker integration with current + previous private-hop key rotation and provider-secret rotation;
4. private API service binding/network policy proving the verifier and API are not directly Internet-routable;
5. deployment configuration for public edge + private verifier, with environment separation and least-privilege identities;
6. end-to-end fixtures proving wrong account/audience/body/provider/route, stale/replayed requests, forged/duplicate internal headers and oversized requests fail closed;
7. `ores-otel` integration that records only safe route templates/digests/outcomes and never tokens, signatures, raw bodies or provider secrets.

The API-side route-bound v2 assertion consumer is implemented in `ores-zen-api-server.rs`. API issue #4 tracks the remaining defense-in-depth work to reject duplicate/unknown private `x-ores-*` headers and remove Slack `api_app_id` as a routing fallback.

See [SECURITY.md](SECURITY.md) for security invariants and [TOPOLOGY.md](TOPOLOGY.md) for deployment boundaries.
