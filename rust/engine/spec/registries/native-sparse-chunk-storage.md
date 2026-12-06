---
id: native-sparse-chunk-storage
kind: registry
target: rust
depends: [native-wake-startup, native-chunk-free-spans, native-indexed-publication-vectors, native-uint8array-harden]
affects: [IH-WAKE-ACCOUNTING-1, IH-WAKE-QUIET-1, IH-DLV-ROLLBACK-1, IH-PUB-ATOMIC-1, IH-PUB-RECONCILE-1, IH-U8H-SEM-1, IH-U8H-WORK-1]
---

# Qualify sparse storage for lazy chunk arenas

The [cold process baseline](../../targets/native/evidence/m4/chunk-residency/README.md)
retained one chunk extent on the 128 MiB attach while malloc owned 128.92 MiB.
The fixed 12-byte append doubled the requested Vec capacity to 268,644,836 bytes
with peak process RSS of 15.08 MiB.
Prefetch raised RSS to about 144 MiB, and evicting all 2,050 extents left RSS and
allocator ownership unchanged.
The allocator grew this large Vec at the original address in the recorded runs.
The baseline establishes a history-sized allocation and reservation, with measured RSS,
extent faults, and allocator calls at separate boundaries.

Qualify an implementation in which attaching and extending a lazy arena for fixed
small work does not allocate or reserve storage in proportion to untouched BLOC bytes
or allocate a directory entry for every untouched extent.
The representation, paging strategy and backing interface remain open.
Preserve the logical chunk length, valid offsets and canonical encoded blocks.
The [free-span registry](native-chunk-free-spans.md) qualifies discovering nonempty
allocator state separately from storing faulted extent bodies.

## Range and alias contract

A chunk header, a selected payload range and an extent row are distinct units.
For each measured read, identify the header bytes and the payload range it needs.
For each measured write, identify the header bytes, the destination range and the
old row bytes needed to preserve the unmodified prefix or suffix.
A range wholly inside the last extent of a large payload uses the extents covering
its header and that range, even when an existing caller obtains a prefix or whole
payload slice before selecting bytes.
A complete new extent or an aligned append can initialize its own storage.
Keep logical admission based on the existing chunk ceiling and address-space limit.
Charge any new temporary storage to its applicable host resource bound, with checked
size arithmetic and a rollback-safe allocation failure path.

The resident arena can keep its contiguous borrow fast path.
The current lazy `ChunkSlice` also dereferences to contiguous bytes.
Some native consumers hold two views at once, and mutable callers currently
receive a direct slice.
A candidate must explain how simultaneous reads remain valid, how fragmented
ranges are consumed, and which operations require staging.
Preflight fallible reads and staging before a staged write can mutate canonical
bytes.
A destructor or other implicit write-back cannot depend on a successful new
backing read or allocation.
If a guest method admits partial writes or invokes guest code mid-operation, keep
its established ordering and validate buffers again where the method already does so.
Recheck allocation and detachment when a coercion or a species constructor can
change the source or target view.

Use an independent byte model with nonuniform data for the following cases.

- Read and write an 8-byte suffix of the 100 MiB backing through a short view.
  Place it wholly within an extent and then across a boundary.
  Add DataView checks with both byte orders for an unaligned multi-byte scalar.
  Use valid record layouts with headers on either side of an extent boundary and
  with a four-byte header split across two extents.
  Hold untouched rows between the header and the selected range.
- Exercise reads with two live operands, including lexicographic comparison of
  two strings where the first difference lies after an extent boundary.
  Include a case where the selected ranges share an extent and one where they
  use distinct cold extents.
- Overlap source and destination views in both directions, including offsets that
  cross different extent boundaries.
  Check same-kind TypedArray `set` and `copyWithin` against their snapshot-equivalent
  overlap behavior.
  Check species `slice` returning an overlapping same-kind view separately.
  Its current ascending byte copy can read bytes already written by the operation.
  Preserve raw same-kind byte patterns, including NaN payloads, where the current
  operation copies bytes.
- Include an output copy through a short view with a nonzero offset, following the
  [native delivery output vectors](native-delivery-vectors.md#e1--exact-view-bytes-and-invalid-input).
  Preserve validation and budget refusal before consuming the output bytes.
- Apply the existing [Uint8Array hardening vectors](native-uint8array-harden-vectors.md)
  to fixed full views and overlapping short views of the 100 MiB backing.
  Check identity, descriptors, accessor counters, endpoint aliases and post-harden
  writes through both views.
  With identical ordinary graphs, keep the hardening receipt unchanged and scratch bounded
  across lengths and populations.
  During harden itself there are no indexed payload reads, indexed name
  materializations or backing-sized allocations.
  Report backing allocation, fixture population and alias checks in their own phases.

## Wake and memory matrix

Use fresh processes with 1, 16 and 128 MiB of ordinary retained history.
Keep the selected old bytes, new payload, live ordinary object population, outputs
and relevant free-space state fixed as history grows.
Pair filled historical rows with ranges that attach cold, prefetched copies and
prefetched-then-evicted copies.
Use a no-VM storage-open control and a freshly resident oracle.
For the native cold matrix use the [existing indexed SQLite probe](../../targets/native/evidence/m4/chunk-residency/probe.rs)
or pin an equivalent fixture and the oracle before testing a candidate.
Record attach, capacity preflight, first selected read, first append, warm repeat,
eviction, re-fault, dirty export, commit acknowledgment and close separately.
Keep the summary-present small append distinct from a summary miss, which still
owes the historical discovery work until independently qualified.

Freeze a numeric envelope before candidate execution.
State it in terms of the maximum explicitly selected extent count, new extent
count, simultaneously held byte ranges, and a fixed allowance for directory and
scratch bookkeeping.
Record the per-extent and per-operation constants and justify them from the chosen
representation and operation limits.
For fixed work, the same envelope applies at all three history sizes.
A candidate may account for a bounded height of a sparse directory, with visits,
node width and allocation charged to the envelope.
It cannot use the persisted chunk length or the count of all possible historical
extents as a term for fixed-work allocation, zeroing, reservation or directory scans.
Prove a logical bound on retained and transient storage as well as reporting
observed usage.
An uncommitted address reservation can have low RSS while still violating the bound.

Capture requested allocator bytes, allocator-owned usable bytes, retained extent
bytes, simultaneous scratch, allocation and realloc events, and touched or copied
bytes separately.
Report sampled and peak metrics according to what the measuring API actually
observes.
Record task virtual size and peak RSS in a fresh child, with the allocator and
OS identified.
Account for allocator-retained memory, SQLite pager activity and OS cache effects
separately from VM-owned live storage.
A per-extent eviction releasing its buffer may leave OS RSS unchanged.
The acceptance condition for that eviction is release of the arena's ownership,
with unchanged canonical data on a subsequent checked fault.
A low-RSS result alone cannot prove sparse arena ownership.

## Commit, fault and eviction vectors

Run matched resident and SQLite histories from the same canonical seed.
Use both exact and one-short fuel while keeping the selected operation and
declared resource ceilings fixed.
Compare ordered effects, completion, raw and whole receipts, authoritative frontier
and canonical successor bytes.
If a proposed implementation changes logical charges or interruption points, bind
a reviewed schedule identity before using independent receipt predictions.

- Evict untouched and clean faulted rows, then re-read and compare bytes.
  Refuse eviction of dirty rows and of rows held by a live read view.
  After successful paired publication, evict and read the committed successor row.
  For a commit to a twin, preserve locally authoritative bytes until the actual
  backing carries them.
- Make a two-extent partial write with distinct sentinels outside its destination.
  Inject a fault after an earlier extent was read and before the later extent is
  available.
  Compare the published head and all sentinels with the untouched oracle.
  Retry with the fault removed and require the same output and dirty-set boundary.
  Inject an allocation refusal into required staging and check the corresponding
  host fault and rollback.
- Stage a successful append and then refuse a successor.
  Require a reconstructed prefix at the authoritative head and the same effects
  after retry.
  Cover a failed commit before completion, a lost successful reply, an old writer
  attempting publication, and reopen of the resulting authoritative generation.
  Verify absence of partially committed chunk rows and consistency of the free
  summary, or the selected fallback, with those rows.
- Cover shrink or truncation where allowed, a later grow and overwrite of the old
  tail, export after repeated writes to the same extent, and a clean checkpoint.
  Compare dirty row IDs, encoded lengths and exact bytes with the oracle.
  Compare a no-move collection with one that relocates a live chunk to distinguish
  collection work from ordinary attach and first allocation.

Keep explicit full snapshot or container export, detach materialization, initial
seed construction, format conversion, allocator index reconstruction, and full or
local compaction in separately labeled phases.
Validate their resulting bytes, references and dirty geometry with the existing
vectors even when their work legitimately scales with retained history.
Ordinary attachment, incremental write, publication and replay cannot move
their small-work cost into one of those operations implicitly.

Use the existing pinned publication and compatibility rules.
An unchanged row/snapshot encoding can keep its historical readers while a new
physical arena implementation demonstrates the same choices and outputs.
A proposed persistent encoding change needs an explicit format and history
compatibility decision.
Resource or receipt changes visible to the consumer belong in admission and
profile review.

## Short view in a published vat

Use the [frozen ordinary wake envelope](../../targets/native/evidence/m4/chunk-sparse/envelope.json)
for the fixed small allocation. The following guest control covers a different access pattern.
Create a 1 MiB or 100 MiB ArrayBuffer, two eight-byte Uint8Array aliases over its final
eight bytes, and a DataView over the same range.
Seed the first byte of the buffer and both ends of the selected view with distinct sentinels.
Record the backing offset of the long buffer from its committed buffer row before tracing.
Harden one short view, update its bytes through both other aliases, and emit the hardened view.
The output must include the surviving sentinels and the expected big-endian scalar.
Refuse a later delivery, reconstruct the staged prefix, publish it, then reopen and read
the aliases again. Compare the fuel receipt and output on the memory and SQLite profiles.
Cold attachment, the modifying delivery, private replay and post-publication read must
fetch zero chunk rows wholly inside the large backing between its header and selected tail.
