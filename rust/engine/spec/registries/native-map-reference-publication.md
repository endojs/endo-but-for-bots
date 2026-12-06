---
id: native-map-reference-publication
kind: registry
target: rust
depends: [native-durable-map, native-publication, native-selective-wake]
affects: [IH-MAP-KEY-1, IH-MAP-EDIT-1, IH-MAP-ITER-1, IH-MAP-PUBLISH-1, IH-MAP-TRACE-1, IH-MAP-FORMAT-1, IH-DLV-ROLLBACK-1, IH-ACC-PROFILE-1, IH-WAKE-POINT-1, IH-WAKE-FIXTURE-1, IH-WAKE-ACCOUNTING-1, IH-WAKE-RELEASE-1]
---

# M4R1 mutable Map references

Follow the [mutation convention](../decisions/native-map-mutation.md) and the
[cursor profile](native-map-cursor-publication.md) for one offline-selected Map.
Extend both the point and ordered paths to Number and object keys and fixed-width
primitive or object values. Do not enable collection through this change.
Preserve the release-six row declarations and use the existing M4C1 iterator codec.

## Admission

Use `Program::compile_reference(scripts, tag, initializer)`,
`MemoryStore::new_reference_publication()` and SQLite
`create_reference_publication(path, profile)` or `open_reference_publication(path, profile)`.
Bind SQLite ID `M4R1`, schema 38, signature `IH-M4R-1/<profile hex>`, the complete M4C1
contract and this packet into a separate trial identity.
Use fresh histories, the exact catalog and build, and existing indexed delivery APIs.
Require explicit reference, cursor, mutable and indexed slot support for this profile.
Reject cross-mode creation, resume, reopen or commit even for scalar-only rows.
Keep the existing M4C1, M4P2, M4P1 and ordinary, portable and experimental paths intact.
Do not activate or convert an earlier history.

Use the established fixed-width key tags. Tag zero carries canonical Number bits,
including a common NaN and positive zero for both signs of zero.
Tag one carries the zero-extended u32 object slot index as a big-endian u64.
Reject high bits, the null sentinel, unsupported tags and mismatched inline keys.
Slot zero can be the global object. A live new guest object can miss without registration.
No property access, comparison by shape, conversion hooks or proxy traps are needed.
Keys and values use the existing detached 20-byte Slot format.
Preserve signed zero in values, alias identity, cycles, self keys and self values.
Presence of undefined differs from absence. Strings, BigInts and symbols retain separate gates.
Do not change the admission or charges of unselected collections.

## Lifetime proof and validation

Within this trial a guest object has a stable slot index for its lifetime.
Ordinary property removal can free a property slot, not the instance it names.
Keep exact sweep, reuse of collected instances, and migration disabled on this path.
Discard unpublished identities on reset. Do not accept old generation rows, stale leases,
foreign epochs, transient metadata or unsupported reference payloads.
A correctly formed substitution of one live object for another in a trusted store
needs additional integrity evidence beyond locator validation. Make no claim to detect it.

- Validate the private seed against its complete candidate heap before activation.
  Check key and value references independently, using live instance geometry.
- For each selected base row, validate each locator against the immutable committed
  slot count, free set and instance kind, including before replacement or deletion.
  Perform at most one bounded kind/free lookup per reference position.
  Do not fetch either object body merely to compare keys or return a reference.
  Count thin projections separately. A failed check is an operational fault.
  Never return a miss, yield an entry, advance or exhaust a cursor on such a fault.
- Staged values come from the live VM. They can refer to newly allocated slots,
  including ones outside the old geometry or formerly free.
  Validate published puts against the candidate geometry, dirty slots and resulting
  free state inside verified publication. An old-head-only check is insufficient.
  Validate before mutating the resident store or roll back the SQLite transaction.
  Maintain the same logical outcome on both backends and preserve old state on refusal.
  Do not scan unchanged entries on a read, write, clean checkpoint or clear.
- Preserve one-owner checks, generation fences, masks and monotone ordinals.
  No fall-through to a retired entry. No cached last result.
  Keep iterator source and externally retained pairs as separate edges.

Retain the fixed-width logical prices and limits of M4C1 including the separate
4,096 mutation attempts, 2,048 row actions, 96 KiB Map writes and 4 MiB private budget.
Keep the heap and output limits, including the 1 MiB small-state bound.
A selected point or inclusive row may validate two reference positions.
Reserve five 512-byte projections per possible replay operation, covering that
selection, two reference checks and two strict ordinal neighbors on a base deletion.
Use the maximum of dispatches and gross raw debit divided by 16,384 rounded up.
A published put adds at most two candidate locator checks per row outside replay.
Account for attempted checks including misses and failures.
Keep physical bytes, pages, WAL, startup, tracing and maintenance costs distinct.

## Paired delivery vectors

Use the [native delivery harness](native-delivery-harness.md) at tag 7.
The strict private initializer is

```js
globalThis.k = { id: 1 };
globalThis.twin = { id: 1 };
globalThis.v = { marker: 41 };
globalThis.m = new Map([[k, v], [1, v], [twin, undefined]]);
```

Start each case with frontier zero, empty consumer data and no pending effects.
The first ordinal is 1. Use `emit(new Uint8Array(bytes))` and block-scoped declarations.
Reopen the same history in a fresh VM and close SQLite between attachments.
Each standalone case imports `use super::checks::{Harness, ResultOfInput, Scripts, State};`
and supplies a `pub fn NAME(h: &mut impl Harness)` plus a shared `pub fn scripts() -> Scripts`.
Match the submitted inputs, exact outputs and receipts across backends.

1. `identity_and_presence` distinguishes equivalent-looking objects, a fresh miss,
   stored undefined, Number keys and aliases. Mutate the shared marker through one
   path and observe it on the other after publication and reopen.
2. `cycles_and_fresh_objects` installs a fresh key and value with a cycle through
   the Map, uses the Map itself as a key and value and confirms identity after reopen.
3. `ordered_reference_edits` retains a pair and an active iterator over deletion,
   replacement, reinsertion and clear. Verify old aliases and current order after restart.
4. `no_key_coercion` uses throwing conversion hooks and distinct object identities.
   Observe that no hook ran.
5. `failed_suffix_retry` stages A creating and emitting a fresh identity's marker.
   B advances a cursor and changes a reference, emits and queues a costly suffix.
   Probe funded, abort, restage, fail B one short and retry only B at exact fuel.
   Publish once and verify the retained aliases, cursor and ordered effects on reopen.
6. `aborted_references` verifies an unpublished replacement and new object key
   disappear together with their effects after abort and reopen.

## Additional qualification

Exercise selected corruption, invalid candidate locators, stale mode, failed commit
and lost acknowledgement. Keep the original primitive rejection cases.
Run the cold fixture at 1,024 and 1,000,000 distinct same-shaped object keys and
distinct ordinary values, with marker bytes generated independently of key identity.
Use a fixed number of authorized aliases, including first, middle, last and a sample.
Use a fresh writer process per probe. The external oracle alone enumerates the
closed seed and classifies object slots. Exercise a fresh same-shaped miss and idle
arithmetic. Require one row per hit, zero per miss, no unrelated body reads,
no Map writes, no scans and no tracing. Confirm committed little-endian markers.
Count key and value kind projections separately from bodies.
Compare a selected mutation and a subsequent alias-only read after close and reopen.
Keep the Number-to-object cold path as an independent control.

The [full wake contract](../nodes/native-selective-wake.md) still governs physical
and startup bounds. The guest identity follow-up uses an ordinary persisted alias.
Exact tracing of current reachable rows on clean copies and atomic collection with
slot reuse require separate gates before qualification.
The [clean mark experiment](native-map-clean-mark.md) defines the first M4R1
fixture and its independent reachability oracle.
