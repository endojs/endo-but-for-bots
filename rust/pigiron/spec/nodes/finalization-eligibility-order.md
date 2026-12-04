---
id: finalization-eligibility-order
kind: behaviour
target: rust
world: closed
prefix: ELIGORDER
depends: []
---

# Finalization eligibility ordering kernel

## Contract

The kernel implements the selection order of FINALIZE-ORDER-1 and FINALIZE-DELIVER-1
using the two indexed eligibility scopes in FINDISC-INDEX-1 and FINDISC-SELECT-1.
The caller supplies access to a complete current view of registered eligible cells
on live owners, prepared by the certified clearing and admission path.
The kernel receives no target, token, held value, liveness proof, or guest callable.
It neither clears targets nor authorizes delivery.
The caller binds admission and every query to the appropriate authenticated delivery view.
The authority and physical index layout are part of the storage and consumer contracts.

## Requirements

- **ELIGORDER-KEY-1** — Order eligible registrations by positive unsigned 64-bit logical
  clearing-input position, then by positive unsigned 64-bit vat-wide registration ordinal.
  The vat key encodes these fields in order as two eight-byte big-endian words.
  The owner key prepends the positive unsigned 64-bit owner in the same encoding.
  Decode only exact-width canonical keys with positive fields.
  Duplicate ordinals and mismatched companion rows are storage verification errors.
- **ELIGORDER-ADMIT-1** — Given a positive callback limit and an inclusive maximum order,
  use one vat-wide first seek at or below that order.
  Choose the returned cell's owner for the entire job.
  Only a successful miss from the supplied index means no eligible work.
  Reject a row outside the supplied scope and propagate a failed lookup.
- **ELIGORDER-NEXT-1** — When a callback remains available, use one first or strict successor
  seek for the selected owner, at or below the admission order.
  The lookup uses the current delivery overlay every time.
  A deleted cursor is still a valid exclusive order bound.
  A successful hit returns the cell and a new continuation with one fewer callback
  and the cell's order as cursor.
  Reject rows for another owner or outside the requested order range.
  A failed or empty lookup yields no advancement.
  An exhausted limit returns without an index lookup.
- **ELIGORDER-RESUME-1** — Round-trip the logical job continuation through an exact 50-byte
  representation: version byte 1, owner (8), inclusive admission order (16), remaining
  callback count (8), cursor-present byte (1), and cursor (16).
  An absent cursor uses tag zero, a zero-filled cursor field, and a positive remaining count.
  A present cursor uses tag one and an order at or below the admission order.
  Reject all other encodings.
  The caller installs continuation advancement together with the matching consumption and
  index edits inside the delivery transaction.
  A decoded continuation conveys order and progress, with its authority supplied by the
  caller's authenticated job state.

## Vectors

- Encode positions and ordinals across a byte boundary and near the unsigned maximum.
  Numeric tuple comparison agrees with unsigned-byte ordering in each key scope.
  Zero fields and truncated or overlong encodings fail.
- With A, B, A, B registered in that order and cleared in one input, selecting one callback
  first chooses A.
  After removal, a later admission chooses B before A's remaining cell.
  Earlier clearing order wins even when the earlier registration has a larger ordinal.
- In one multi-callback job, consume its first cell and remove the next cell via unregister.
  Resume after the deleted first key and choose the next surviving cell of the same owner.
  A cell beyond the admission boundary remains excluded.
  Verify requested scopes and that a spent limit invokes no query.
- Round-trip continuation after a selection, resume in the current overlay, and reject
  malformed versions, tags, cursors, and lengths.
  Inject an index error and an out-of-scope row and verify that neither advances the job.

## Decisions

The [explicit cleanup delivery](../decisions/finalization-delivery.md) and
[indexed GC storage](../decisions/indexed-gc-store.md) decisions define the authority
boundary and required storage access paths.

## Open questions

The successor checkpoint tuple, physical indexes and complete guest cleanup job
representation remain outside this kernel.
