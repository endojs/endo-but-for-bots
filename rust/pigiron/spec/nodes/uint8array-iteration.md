---
id: uint8array-iteration
kind: behaviour
target: rust
world: closed
prefix: UINT8ITER
depends: [intrinsic-manifest-v15]
sources: [upstream:ecma262-typed-iterator-validate, upstream:ecma262-typed-iterator-create, upstream:ecma262-typed-iterator-next, upstream:ecma262-typed-iterator-get]
---

# Uint8Array iterable behavior

## Contract

Profile 31 exposes iterator providers for fixed, unshared Uint8Array views
and reuses the existing Array Iterator at all guest and storage boundaries.
The [method, point and work registry](../registries/script-uint8array-iteration.md)
defines the exact observable and representation details.
The [qualification registry](../registries/uint8array-iteration-test262.md)
defines the official inventory and native and browser acceptance.

## Requirements

- **UINT8ITER-CREATE-1** — Check the original receiver's internal Uint8Array brand
  and live fixed backing bounds before allocating an iterator.
- **UINT8ITER-CREATE-2** — Each provider creates a fresh shared Array Iterator
  without fetching elements or copying storage. Inherit its method identities.
- **UINT8ITER-NEXT-1** — Read the active view's internal length and use the inherited
  exhaustion marker. A completed iterator never reacquires a former receiver.
- **UINT8ITER-NEXT-2** — Follow the current index and view offset into the live
  buffer. Keys skip element storage and result and entry objects are fresh.
- **UINT8ITER-PROTOCOL-1** — Observe the default alias and guest overrides through
  existing iterator consumers and completion boundaries.
- **UINT8ITER-STORE-1** — Reuse the inherited Array Iterator point encodings and validate
  bounded points and reference shape. Store the view edge only while active.
- **UINT8ITER-STORE-2** — Preserve pending guest frames, cursor position, aliases,
  home and atomic changes through cold reopen, rollback and native/browser transfer.
- **UINT8ITER-METER-1** — Check each prescribed debit before its work. Bound next
  to the prescribed logical point reads independently of size, cache and storage
  layout. Keep historical tuples and costs.
- **UINT8ITER-QUAL-1** — Pass the recorded native and browser shard, durable controls
  and historical tuples. Preserve the full release inventory and dispositions.

## Vectors

The source vectors in the [method registry](../registries/script-uint8array-iteration.md)
and the SQLite, rollback and compatibility vectors in the
[qualification registry](../registries/uint8array-iteration-test262.md) jointly cover
these requirements.

## Decisions

- [Uint8Array iterator profile](../decisions/uint8array-iteration-profile.md)
  fixes the compatibility boundary and shared cursor design.

## Open questions

None within the fixed, unshared slice.
