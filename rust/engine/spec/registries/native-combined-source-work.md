---
id: native-combined-source-work
kind: registry
target: rust
depends: [native-array-sparse-source-work, native-array-item-attributes, native-sort-s1, native-typed-sort-t1]
affects: [IH-ARR-SOURCE-1, IH-ACC-PROFILE-1, IH-ACC-RECEIPT-1, IH-DLV-WORK-1, IH-DLV-ROLLBACK-1]
---

# Qualify discovery and sorting in one native delivery profile

The [sparse-source baseline](native-array-sparse-source-work.md) found two direct
named-property walks plus a guard whose physical work depends on cache warmth.
The next integrated catalog must select the S1 Array sort schedule, the T1
TypedArray sort schedule and an explicit discovery schedule together.
Bind all three definitions to the catalog used during admission, execution,
publication and private replay.
Require one mixed delivery and one replay to exercise all three under that
identity before claiming integrated coverage.

## Source observations

Maintain the intrinsic iterator and descriptor semantics in
[the source vectors](native-array-item-sources.md).
An explicitly installed accessor can be the intrinsic function itself or can
return that function. Ordinary Get and subsequent call distinguish those cases.
Preserve receiver and call order, prototype shadowing and any change in length.
Preserve sparse early backing admission and capture of all values before
coercing the first one. Identify iterator fallback separately when it collects
an internal list and forwards it to the constructor.

Measure the logical work of iterator readiness, method lookup, eligibility,
shadowing, capture and cleanup separately. Track actual polls across their
boundaries. Check funded, exact and refused conversions on the same durable
seed with the named-property cache cold and warm.
The receipt and the first fuel refusal must agree.
Use the existing sparse and compact seeds at 0, 32, 128 and 512 unrelated
names. Include early hits, misses, large names, and an unrelated object with
the same numeric spelling as the hole.

## Index name classification

A named slot can be an Array index only if its string key spells the canonical
unsigned decimal representation of a value from zero through 4,294,967,294.
The forward entry and reverse symbol lookup must agree on the key ID.
Treat the candidate length as a byte count in the existing encoding.
At most ten bytes can spell a canonical index.
Inspect the stored length before hashing or decoding any name longer than ten
bytes. Check canonical spelling and the numeric limit before doing the reverse
lookup. This bounds the length of the hash input and any text validation for
one classification in both walks.
Table probe count and the number of named slots visited remain separate costs.
Exercise long ASCII and non-ASCII keys, leading zeros, the two unsigned boundary
values, missing and mismatched IDs, and classification after restoring the
same symbol layout.

## Remaining qualification work

Compare authoritative lookup work with the cold cost of cache construction.
A deterministic walk that charges per owner and per examined slot is one
candidate. A faster lookup must still cover its cold work without changing the
receipt with cache warmth.
Keep the declared source length fixed while varying names and prototype depth.

Exercise pending intrinsic installation after runtime property names have been
introduced in the same delivery. Account for name lengths, dependency scans and
the reinstallation work actually reachable through admitted catalogs.
The [ordinary M3 measurements](../../targets/native/evidence/m3/README.md#intrinsic-installation-during-a-sparse-conversion)
establish that this path is reachable after `JSON.parse` on both stores.
Use the computed-property setup as a control for installation that has already
completed by the time the guard runs.
Freeze that accounting before assigning a price to the complete guard.
Specify sparse capture scratch, admission, lifetime during nested coercion,
and cleanup on interruption in the combined catalog.
Measure aggregate scratch and reconstruction reserve across all three features.
