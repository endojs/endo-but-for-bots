---
id: async-iteration-profile
kind: decision
target: rust
status: convention
affects: [ASYNCITER-GRAMMAR-1, ASYNCITER-REALM-1, ASYNCITER-VERIFY-1, ASYNCITER-RESTART-1, ASYNCITER-METER-1, ASYNCITER-COMPAT-1, ASYNCITER-QUAL-1]
sources: [upstream:ecma262-async-iteration-get, upstream:ecma262-async-iteration-prototypes]
---

# Native asynchronous iteration profile

## Decision

Propose one cumulative Script row, profile 40, with wire 2 and Realm manifest v16.
Include all three inherited loop head forms and both iterator acquisition branches.
Use private native adaptor roles and typed await sites in the overlapping scope,
iterator and protected-region proof. Reuse the Promise machinery's existing Then
and Resume records. Profile selection follows independent review and native qualification.

The locked Symbol constructor already exposes the canonical asyncIterator well-known
symbol. In this slice the adaptor instance and its prototype are internal, and
no admitted object inherits from their abstract prototype chain.
The VM can represent each internal adaptor with a discriminated iterator record.
Its internal callbacks need the bounded state described in the ABI registry.
This representation extends the runtime point registry without changing the generated
Promise scheduler, its codecs, or any v16 observable descriptor.

The [linked successor](../registries/script-async-generator-successor.md) covers async
generators and async delegation. Its publicly reachable intrinsics require a manifest
successor. Keep the wider strict Script and intrinsics requirements open meanwhile.

## Alternatives

Public wrapper objects would add guest identity and property traversal beyond the pinned
protocol. Synchronous close would skip required Await jobs and reverse observable
completion precedence. Speculative replay would repeat a getter, method, or setter.
A separate scheduler would add ordering and persistence machinery where the inherited
FIFO and typed callbacks already express the transitions.
