---
id: script-async-generator-successor
kind: registry
target: rust
depends: [async-iteration, intrinsic-manifest-v16, script-async, script-iterators]
affects: [LANG-PROFILE-1, LANG-ASYNC-1, AOT-RESTART-1, HEAP-INTRINSICS-1, REALM-LOCKDOWN-1, TURN-QUIESCENCE-1]
---

# Async generator and async delegation successor

The next async-iteration increment covers async generator declarations and expressions,
object and class methods (including static and private), async yield and yield-star, and
for-await-of within async generators. Include async generator request sequencing and
completion, delegation with sync fallbacks, queued next/return/throw requests, and
awaiting yielded or returned values per the pinned edition.
The closed profile 40 loop composes with ordinary async functions and awaits.
Async generators remain pending work in the wider strict Script contract.

Specify the branded generator, request FIFO, executing/awaiting/live states, ownership,
wire verification, durable resumption, metering and exact Test262 inventory in the
successor before enablement. Reuse the async acquisition and close operations as
appropriate. Async delegation needs the adaptor's optional-argument and throw dispatch.
The successor must provide a generated intrinsic manifest successor for the now reachable
AsyncIteratorPrototype, its well-known-symbol identity method, async generator function
and object prototypes, their next/return/throw functions, and the inert dynamic
constructor subject to the inherited policy.
Use byte-sorted canonical IDs, exact descriptor order, predecessor projection and
independent checks for each added identity and edge.
The async-from-sync wrapper and its prototype remain abstract internal roles.

The [profile 41 proposal](../nodes/async-generators.md) provides this contract.
The official inventory consumes the frozen successor IDs without changing
profile 40's classification or source files.
