---
id: native-wake-startup
kind: registry
target: rust
depends: [native-selective-wake, native-publication]
affects: [IH-WAKE-FIXTURE-1, IH-WAKE-POINT-1, IH-WAKE-ACCOUNTING-1, IH-WAKE-QUIET-1, IH-WAKE-RELEASE-1]
---

# Account for ordinary work during selective wake

The [object Map observations][object] show a constant direct slot count across two sizes.
The idle control reads 1,041 slots and transfers 164,264 logical bytes.
These totals span attachment through the proof read.
They do not measure the exclusive cost of startup.
The [Number pilot][number] attributed 697 cold slot reads to native-name owner checks
on that earlier profile. Measure this contribution anew for each profile.

[object]: ../../targets/native/evidence/m4/README.md#object-keys-and-values
[number]: ../../targets/native/evidence/m4/README.md#native-sqlite-numeric-trial

## First observation

Before changing startup, reproduce the arithmetic, first hit, fresh miss, edit and
alias-only cases on fresh copies of the same two seeds.
Separate each of the following phases.

1. Acquire the writer, recover the database and validate the profile and head.
2. Open the sections and free list and create the arenas.
3. Restore globals, prototypes, native names, side tables and host services.
   Record a subtotal for each, including final descriptor validation.
4. Run the authorized delivery and drain its jobs.
5. Prepare and publish dirty state, read the selected proof and release the writer.
6. Observe deferred work, close and recovery after interrupted publication.

Reconcile the trace with the existing counters over the same interval.
Count distinct cold records, repeated acquisitions, cached validation steps, bytes
copied or expanded, directory initialization and visits, allocation and peak memory.
Charge opaque page transfers in full, identifying the payloads actually interpreted.
Account for SQLite pager and WAL work independently of logical row reads.
A fast clock reading, a single SQL result or an unchanged resident memory reading
does not establish a bound.

### SQLite pager observation

Use the locked SQLite build and both M4R1 fixture sizes.
Run the original guest probes on fresh attachments in both ordinary and observed builds.
Match the selected markers, receipts, committed output and original Map counters before
comparing storage work.
Keep the seed writer, offline oracle and measured writer distinguishable.
The alias case must inherit the committed edit made by its own build.

Record the scope and units of each SQLite counter.
Report connection cache hits, misses, writes and spills separately from reads and
writes requested of the SQLite virtual file system.
For file requests, distinguish the main database, WAL and other observed files.
Include last-connection close and its checkpoint in the observation interval.
Identify any interval or operation outside the probes, including memory-mapped reads.
A request served by the operating system cache still counts at the file interface.
Actual storage-device traffic requires independent evidence.

Retain raw observations and derive the published totals from them.
Check phase attribution and complete runs at both fixture sizes.
Whole-connection cache totals alone cannot attribute costs to a phase or file.
These observations supplement the per-row traces and preserve the frozen wake limits.

### Observer boundary

Keep the original M4R1 report. Use a separately versioned observation stream.
Record the build, case, scale, seed lineage, source instance and an ordered sequence of
scope entry, event and exit records. Reject gaps, overflow, unmatched scopes or a missing
end record. Preserve repeated visits across phases.
Record each acquisition at the innermost active phase and derive parent totals by addition.
Include the existing adapter trace interval as an independently reconciled subtotal.
Start the outer observer before opening the connection and finish after close.
Separate the harness metadata reads, publication's own reconciliation, session drop and
external proof read. Preserve the exclusive writer through connection close.

Instrumented builds must use the original consensus settings.
Keep instrumentation absent from normal builds.
Bind the instrumented source and feature set to the evidence and use fresh seed histories.
The native schedule includes VM source bytes, so even a tracing-only source edit can
change the compatible history.
Compare guest observations and fuel with an uninstrumented build.
Track recorder memory separately. Missing pager or allocator coverage remains an explicit
gap and cannot be reported as zero.

Count point-cache hits within the slot arena separately from store transfers.
For chunk data, distinguish a hit inside a temporary header reader from an arena-resident
payload and a fresh backing read. Record requested lengths and copied bytes separately.
Preserve the original SQL counters for their documented statements.
Additional manifest, free-list, output, proof, WAL and close work needs independent counts.
Use safe Rust throughout. Do not invoke operations that load a record solely to identify it.

## Inspection points

- Snapshot `open_indexed_publication_state` checks the framed small-state length after
  `read_small_state`. On the native indexed SQLite path, `check_indexed_layout` also
  checks the row count and total framed width using SQL lengths before transferring
  section payloads. Open checks again after acquiring the exclusive connection.
  Count these checks, the subsequent payload transfer, decoding, free-list reads and
  re-encoding separately. Check the equivalent bound for each admitted backend.
- VM `restore_snapshot_state` walks the global chain, then reconstructs the fast
  property index. Inspect `rebuild_boot_accessors` and the descriptor checks at
  the end of restore. Check long prototype and global property chains separately.
- VM `native_names_are_valid` checks owner identities, validates chunk offsets
  and reads payload lengths. Count repeated extent reads, including header walks.
  Check that unrelated large prefixes cannot make a selected length check linear.
- VM `ChunkArena::lazy_from_parts` reserves snapshot-length placeholder storage
  and initializes per-extent resident and backing state.
  The historical dirty bitmap scanned the whole directory.
  In the indexed-allocator trial, dirty export enumerates only recorded edits.
  Measure cold creation, first allocation, repeated writes, dirty export and close
  as independent functions of tracked length and touched extent count.

## Sensitivity and acceptance

Keep the [frozen numeric envelopes](../../targets/native/map/budgets.json),
[accounting rules](native-map-vectors.md) and original failures.
The root and entry classes each allow 16 visits, 65,536 charged bytes, 32 metadata rows
and 32 events and keys. Keep the independent directory and scratch limits.
Vary collection size, ordinary object population, free-list length, previously dirty
directory span, chunk high-water mark and global chain length independently.
Hold the requested operation and live payload fixed whenever varying storage history.
Include a small Map beside a million ordinary objects, a small append at a page boundary,
one dirty property in an old page and a clean close.
Use arithmetic-only, small ordinary write, selected hit, fresh miss and authorized
recovery with no Map access.
Check exact receipts, head, committed output and guest identity on the resident oracle.

Run negative controls that prefetch unrelated bodies, defer a directory scan until
the first property access, rescan free rows at close or reread an unchanged extent.
The observer must distinguish these paths, including a warm cache hit.
A template or derived index must preserve guest property order, mutations, deletions,
aliases and reclaimed or reassigned owners.
Check a missing, stale or mismatched override, a changed prototype, nondefault native
names and a failed publication before admitting such a representation.
Preserve the old reader and the complete validation it performs on historical images.

## First allocation after a cold wake

The [chunk history probe](../../targets/native/evidence/m4/chunk-history/README.md)
holds the selected data and allocation size fixed as prior chunk history grows.
It distinguishes the one-extent header reader from resident arena payloads.
Qualify the first allocation and its capacity preflight across cold open, abort and
private replay. Measure clean publication separately from dirty export and clearing.

A successor must preserve allocator selection and the resulting bytes on every admitted
history, including exact fits, split remainders, address limits, and equal-size holes at
different addresses. Compare selected offsets, admission outcomes, retained aliases,
guest effects and fuel with the resident allocator.
Vary the header count at fixed high-water length and the high-water length at fixed
header count. Include no holes, one reusable hole and many differently sized holes.
A history with zero reusable blocks should not fetch every unrelated extent to establish
that fact at first use.

If a backend supplies an allocation index or an empty-index summary, tie its observations
to the same published chunk generation. Exercise splitting, coalescing, append, rollback,
commit with a lost reply and cold reopen. A failed delivery may leave an older private
prefix whose allocator must still choose the same offsets on replay.
Verify selection against the original encoded free markers with an independent oracle.
Account for building, updating and consulting any derived metadata.
Include physical cost at close or publication if a change moves work out of first use.
Keep the existing reader for historical stores and qualify any conversion separately.

### Native empty free-space summary

A paired indexed session may report that the committed chunk arena contains no encoded
reusable spans when its allocator already has a complete empty free-space index.
Querying that fact at publication must perform no header scan.
An unbuilt index, a partially rebuilt index, a nonempty index and an arbitrary public
checkpoint batch carry no assertion of emptiness.
Publish the optional summary in the same transaction as the chunk rows, bound to the
epoch, commit token and chunk length.
An indexed attachment may use it only for that exact head under its exclusive lease.
Capture the result at attachment so a later publication cannot change an older arena's
initial view.
Absence, an obsolete generation or an unrecognized encoding selects ordinary discovery.
Readers for historical formats may ignore this derived information.

With a matching summary the first capacity check and allocation must skip the header walk.
An append beside a partially filled last extent still reads that extent to preserve its bytes.
With real holes, choose the original smallest fitting span and lowest address, including
the existing split and remainder rules.
Exercise bootstrap, publication, failed delivery, private replay, and fresh store reopen.
Check marker introduction by local compaction, removal by full compaction, and loss or
replacement of the summary on an unproved write.
Compare bounded dirty export and clear against the actual touched extents, including clean
export, repeated writes, truncation and eviction after commit.

For nonempty allocator state, the [lookup qualification](native-chunk-free-spans.md)
defines the admitted selection, transaction and recovery checks.
The [cold process observations](../../targets/native/evidence/m4/chunk-residency/README.md)
measure the owned allocation and resident cost of the current contiguous backing.
The [sparse storage qualification](native-sparse-chunk-storage.md) sets acceptance
criteria for bounding that allocation while preserving contiguous guest view behavior.
