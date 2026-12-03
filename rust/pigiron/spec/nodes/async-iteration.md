---
id: async-iteration
kind: behaviour
target: rust
world: closed
prefix: ASYNCITER
depends: [optional-chains-and-logical-assignment, promise-jobs, promise-codec, intrinsic-manifest-v16]
sources: [upstream:ecma262-async-iteration-get, upstream:ecma262-async-iteration-close, upstream:ecma262-async-iteration-loop, upstream:ecma262-async-iteration-body, upstream:ecma262-async-iteration-prototypes, upstream:ecma262-async-iteration-assignment-head]
---

# Persistent native asynchronous iteration

## Contract

Profile 40 admits strict for-await-of in the inherited async function contexts.
The [language and protocol registry](../registries/script-async-iteration.md),
[ABI registry](../registries/script-async-iteration-abi.md), and
[native qualification registry](../registries/async-iteration-test262.md) define the slice.
The [async-generator successor](../registries/script-async-generator-successor.md)
tracks the remaining async iteration syntax and publicly reachable intrinsics.

## Requirements

- **ASYNCITER-GRAMMAR-1** — Parse assignment, var and lexical heads, including destructuring
  and the inherited identifier, public, super and private targets. Check async context, lexical
  conflicts, labels, and target classification in dead as well as executable Code.
- **ASYNCITER-PROTOCOL-1** — Select and cache the correct iterator and next Value. Await
  every successful async step and implement the async-from-sync Promise continuation
  with the exact observable access, value and reaction order.
- **ASYNCITER-CLOSE-1** — Close after abrupt head initialization and outward transfer.
  Preserve the specified completion through any asynchronous close and nested unwind.
- **ASYNCITER-REALM-1** — Use intrinsic identity, ordinary receiver semantics, and native
  internal adaptors and Promise handlers. Resolve the well-known symbol through v16.
- **ASYNCITER-VERIFY-1** — Derive acquisition, repeat, step resume and close resume proofs
  from verified Code, including all trim bases, legal targets and ordered owners.
- **ASYNCITER-RESTART-1** — Consume verified step and close continuations once after a
  validated wake or transfer. Preserve the exact iterator, next, completion and authority.
- **ASYNCITER-METER-1** — Bound and meter the protocol, record and verification work.
  Use the inherited FIFO, transaction and quiescence model.
- **ASYNCITER-COMPAT-1** — Preserve prior tuples and reject cross-profile execution,
  persisted references and transfer before effects.
- **ASYNCITER-QUAL-1** — Require independent native semantic, durable, proof and metering
  evidence and a case-by-case qualification against the pinned Test262 inventory.

## Vectors

| Requirement | Probe |
| --- | --- |
| ASYNCITER-GRAMMAR-1 | Parse admitted and invalid heads in every body role, including dead Code. |
| ASYNCITER-PROTOCOL-1 | Compare getter, receiver, result and reaction ordering for genuine and adapted iterators. |
| ASYNCITER-CLOSE-1 | Preserve a pending Throw across a rejecting close, and replace a pending Return with that rejection. |
| ASYNCITER-REALM-1 | Compare v16 symbol identity and descriptors and inspect native result and iterator shapes. |
| ASYNCITER-VERIFY-1 | Reject forged opcodes, offsets, resume modes, sink paths and point roles. |
| ASYNCITER-RESTART-1 | Restart with active step, unwrap, body and close states and compare warm and cold results. |
| ASYNCITER-METER-1 | Reproduce exact and one-short budgets and bound visits independently of unrelated data. |
| ASYNCITER-COMPAT-1 | Play original artifacts unchanged and reject cross-profile installation and transfer. |
| ASYNCITER-QUAL-1 | Reconcile every frozen strict case and compare the full native predecessor report. |

## Decisions

[Profile 40](../decisions/async-iteration-profile.md) proposes one cumulative runtime
row. No generated manifest successor or new standalone generated leaf is needed for
the native loop.

## Open questions

None for the loop slice. The linked successor needs its own ABI and qualification review.
