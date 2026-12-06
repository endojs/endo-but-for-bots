---
id: native-selective-wake
kind: behaviour
target: rust
prefix: IH-WAKE
depends: [native-publication, native-delivery-accounting]
---

# Select one durable Map value on native wake

## Contract

The measured wake begins before opening the store in a fresh process.
Its only inputs are the committed database and required recovery files, the admitted
compatibility tuple and one authorized input.
Engine, collection, object, code and adapter caches start empty.
The filesystem cache may be warm.
Keep the built-in Map dispatch, existing interpreter, slot identities and memory path.
The collection operation resolves a point row through the snapshot's HeapStore seam.
A bounded wrapper/header and thin kind and identity metadata can validate a reference.
Resolving the selected object's marker can fetch and decode its body independently.
The collector may still work in slot pages if this point path independently selects bodies.

The complete wake uses the writable, writer-excluded successor consumer and its reopen
and prefix restoration routes. Lookup leaves collection state clean while publication can
commit frontier and output. An isolated point API or the historical non-publication lazy
route can supply only pilot evidence. See the [implementation seams](../registries/native-map-review.md).

## Requirements

- **IH-WAKE-FIXTURE-1** — Commit and close equivalent 1,024- and 1,000,000-entry datasets.
  Retain the native Map on the root compartment global and keep key width and marker shape
  fixed within each key family. Seed distinct ordinary object values with own unsigned
  32-bit markers independently from the keys. Save expected markers outside the vat.
  The harness can select its probe after the seeder closes.
- **IH-WAKE-POINT-1** — Perform exactly one logical Map search per hit or miss delivery.
  Hits decode at most the selected value body. Misses decode no value body. Both examine
  zero unrelated key or value bodies at either layer, execute zero full-scan steps, and
  attempt zero collection staging or writes through recovery, deferred work and close,
  including headers, point/order rows, generations and derived indexes and attempts
  suppressed by dirty/digest checks. Inspect, copy for logical analysis, expand or decode
  zero unrelated payloads, including co-located slots, extents and SQLite records.
  Charge opaque physical transfers in full. Classify their untouched contents separately
  from logical payload access. Count reference materialization, body acquisition and
  decoding separately. An unregistered identity miss still counts as one logical attempt
  when it avoids a physical seek. Bounded neighboring
  index keys and references may be inspected. Check selected row and reference integrity
  within those bounds. Stale or corrupt state and operational failures refuse delivery
  through the engine or store boundary. A successful miss yields undefined.
- **IH-WAKE-ACCOUNTING-1** — Record logical probes, keys examined, decoded bodies, full
  scans, reads, writes, expanded bytes, allocation and peak memory from before open
  through release, deferred work and final close. Count repeated cached acquisitions and
  repeated processing. Attribute all collection-dependent work even in validation, root
  discovery, attachment, deferred preload or checkpoint. At 4 KiB pages the provisional
  collection index limits are 48 visits and 196,608 bytes at 1,024 entries and 84 visits
  and 344,064 bytes at 1,000,000 entries, or a verified trace-equivalent bound.
  Enumerate fixed independent budgets for the fixture entry point, roots, selected body
  and publication/output records across both scales. Apply the same index ceilings to
  fixed-width identity probes and the pin search. Budget authorized key-root and pin data
  separately. Before running, freeze a fixed trace envelope for pin reopen, which
  performs zero Map searches, and equivalent adapter page/expanded-byte bounds when
  using non-4 KiB traces. Timing is descriptive.
- **IH-WAKE-QUIET-1** — A cold arithmetic-only delivery or small ordinary write with a
  million-entry Map idle performs bounded foreground allocation and metadata work. A
  small Map beside a million ordinary objects meets the same condition.
  Directory and scratch initialization, free-row validation, dirty-bit scans and
  close cannot sweep idle entries or heap metadata. Independently vary free-list and
  tracked dirty-directory extent with constant live population and a fixed small set
  of actually dirty rows. Preserve intrinsic identity and
  leave immutable intrinsic payloads and unrelated ordinary slots clean. Attribute
  their reads and writes separately.
- **IH-WAKE-RELEASE-1** — The hit stages one marker syscall with four little-endian
  bytes. The miss stages one one-byte zero payload. Confirm both from the authoritative
  committed [publication](native-publication.md) after the usual quiescence checks.
  Return values and staged state do not authorize dispatch. An authorized committed
  pin or export participates in the same transaction and recovers only with the existing
  authorized consumer operation after commit. This authority resolves a real
  guest identity; marker bytes are ordinary outbox data. Reopen using the committed authority and recover that same identity and marker
  without performing the search again. Account for the follow-up read independently.

## Vectors

The [vectors](../registries/native-map-vectors.md) distinguish a fixed-width Number
pilot from the complete wake. Full wake includes the identity-key matrix in
[native Map mutation](native-durable-map.md), the committed output and root witness,
and every wake accounting limit and sensitivity control. A scalar return and a one-row
point trace can support a pilot observation.

## Decisions

The [format and cursor decision](../decisions/native-map-format.md) covers layout isolation,
the trial's admitting compatibility tuple and provisional accounting.

## Open questions

Which adapter counters or equivalent trace bounds can cover WAL, pager and deferred
work on the selected build? Freeze layout-derived fixed record budgets before a run.
