---
id: async-generators
kind: behaviour
target: rust
world: closed
prefix: ASYNCGEN
depends: [async-iteration, intrinsic-manifest-v17]
sources: [upstream:ecma262-async-generator-grammar, upstream:ecma262-async-generator-method, upstream:ecma262-async-generator-delegation, upstream:ecma262-async-generator-yield, upstream:ecma262-async-generator-return, upstream:ecma262-async-generator-function, upstream:ecma262-async-generator-objects, upstream:ecma262-async-generator-iterator]
---

# Native async generators

## Contract

Strict Script profile 41 adds source async generators, including delegation
and async loops in their bodies. Its [language](../registries/script-async-generators.md),
[ABI](../registries/script-async-generators-abi.md) and
[qualification](../registries/async-generators-test262.md) registries define the slice.

## Requirements

- **ASYNCGEN-GRAMMAR-1** — Admit the pinned Script forms and enforce their inherited
  context, binding, method and static-semantics rules before execution.
- **ASYNCGEN-REQUEST-1** — Implement branded next, return and throw with distinct
  capabilities, exact FIFO and reentrant guest ordering, and the specified Await and
  completion behavior.
- **ASYNCGEN-DELEGATION-1** — Preserve branch-specific arguments, results, and errors,
  including abstract async-from-sync roles and the missing-throw close.
- **ASYNCGEN-REALM-1** — Expose the locked v17 graph and preserve home and active
  context in every body, native method, and reaction.
- **ASYNCGEN-VERIFY-1** — Prove all suspension consumers, ordered live roles and
  unwind paths from Code. Validate every persisted owner before dispatch.
- **ASYNCGEN-RESTART-1** — Persist exactly one continuation or local execution owner,
  and preserve request and callback identity, order and transaction atomicity.
- **ASYNCGEN-METER-1** — Bound and charge queue, record, verification and dispatch
  work using the inherited work-event and rollback contracts.
- **ASYNCGEN-COMPAT-1** — Preserve all historical tuples and reject mismatched
  admission, reopen or transfer before effects.
- **ASYNCGEN-QUAL-1** — Require independent native semantic, manifest, record,
  lifecycle and official conformance evidence before supplementary Wasm.

## Decisions

[Proposed Script profile 41](../decisions/async-generator-profile.md).
Selection requires independent review and qualification.

## Vectors

| Requirement | Independent observation |
| --- | --- |
| ASYNCGEN-GRAMMAR-1 | Parse every function role and reject invalid names, restricted formals and contexts. |
| ASYNCGEN-REQUEST-1 | Order results, caught rejection and reentrant requests around a blocked head. |
| ASYNCGEN-DELEGATION-1 | Compare genuine and adapted receivers, argument counts, done/value getters and close outcomes. |
| ASYNCGEN-REALM-1 | Traverse generator prototypes and compare shared identities and separate home authority. |
| ASYNCGEN-VERIFY-1 | Reject malformed artifacts, callback edges, owners, modes and frame slots. |
| ASYNCGEN-RESTART-1 | Compare uninterrupted, cold resume and rollback/retry checkpoints from each suspension mode. |
| ASYNCGEN-METER-1 | Compare exact-fuel and one-short results and count bounded point reads. |
| ASYNCGEN-COMPAT-1 | Replay recorded profile 40 tuples and exercise incompatible tuples in both directions. |
| ASYNCGEN-QUAL-1 | Reconcile every frozen strict official ID and preserve separately attributed diagnostics. |

## Open questions

The explicit profile is implemented. Its
[native conformance and storage evidence](../registries/async-generators-test262.md)
records the tested surface, inherited harness outcomes and restart costs.
Default-profile selection follows the existing release gates.
