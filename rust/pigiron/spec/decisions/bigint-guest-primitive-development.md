---
id: bigint-guest-primitive-development
kind: decision
target: rust
status: convention
affects: [BIGINT-GUEST-LEX-1, BIGINT-GUEST-CODE-1, BIGINT-GUEST-PRIMITIVE-1, BIGINT-GUEST-COERCION-1, BIGINT-GUEST-BOUNDARY-1, BIGINT-GUEST-STATE-1, BIGINT-GUEST-BOUNDS-1, BIGINT-GUEST-QUAL-1]
sources: [upstream:ecma262, upstream:ecma262-bigint-arithmetic]
---

# Native BigInt primitive development boundary

## Decision

The [guest contract](../nodes/bigint-guest-primitive.md) is open-world because the
compiler, verifier, store and VM receive untrusted input at existing admission
boundaries.
Assign the [candidate profile 46 tuple](../registries/script-bigint-primitive.md)
to opt-in native development.
Version the Code and Value additions together with storage, transfer and work.
Reuse the v19 intrinsic manifest and keep the ECMAScript 2025 release gates and
browser qualification in the [integration roadmap](../nodes/bigint-integration-roadmap.md).
Preserve standard lexical and evaluation semantics for admitted operations
under the [pinned ECMAScript edition](https://262.ecma-international.org/16.0/).
Report originally published tests and directed development evidence using the
[qualification inventory](../registries/bigint-primitive-test262.md).

## Alternatives

A cumulative 8 MiB BigInt byte counter would reject repeated bounded work
independently of its deterministic fuel debit and actual live footprint.
A larger fuel budget on replay would leave the same counter failure, even for
read-only deliveries that promptly discard each selected body.
Use the per-operation bounds, inherited capacity rules and per-occurrence fuel
debits instead.
Qualification must still confirm that inherited limits cover each new live and
staged location. Any additional aggregate capacity required for retained state
needs an explicit lifetime and a separate qualification boundary.
