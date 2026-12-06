---
id: native-allocator-collection-trial
kind: registry
target: rust
depends: [native-allocator-publication-scale, native-large-collection]
affects: [IH-MAP-TRACE-1, IH-MAP-PUBLISH-1, IH-PUB-ATOMIC-1, IH-DLV-ROLLBACK-1, IH-WAKE-ACCOUNTING-1, IH-RECLAIM-EQUIVALENCE-1]
---

# Native allocator publication after collection

Exercise a fresh `IH-M6A-1` history on memory and SQLite under the default host
allowance. Bind its allocator rules to its catalog and verify the matching store
identity at creation and reopen. Use the existing packed free segments and membership
projection. Preserve the M6G1 and M6G2 admission rules on their existing entry points.
Keep the M6G2 collector, guest fuel and separate notification operation.

## Admission

Let S be the large collection geometry's 4,194,304 slots. The published inventory can
contain up to S free IDs, including segments unchanged by the current publication.
A packed segment holds up to 4,096 four-byte IDs. A complete inventory therefore uses
at most 1,024 segments and 16 MiB of packed data. Bootstrap and reopen check inventory
against admitted geometry before reconstructing the free list.
An empty-store bootstrap may establish the entire admitted inventory. It has no old
memberships. This allowance ends with the initial checkpoint.

For each update, count all old IDs in replaced or removed segments and all new IDs in
replacement or appended segments. Count a segment present on both sides once per side.
Check old segment sizes against the committed predecessor and new sizes against the
candidate. Unchanged segments contribute zero to the change count, but their membership
continues to constrain the result. Preserve uniqueness, range and exact LIFO order.

| Publication | Allocator work allowed | Other write limits |
| --- | --- | --- |
| Ordinary foreground group | Up to 16,384 old plus new membership entries, the cost of replacing two full segments on both sides. | Keep the existing 8 MiB aggregate, including changed packed segments. |
| Group with a successfully staged collection on this predecessor | Up to 2 × S old plus new membership entries and 16 MiB of new packed segments. | Keep the existing 8 MiB budget for nonallocator heap changes and all existing dirty record, page, chunk, Map and journal caps. |

Require the VM's staged collection record to select the collection allowance.
A live indexed owner may release most of a Map's entries after the Map is cleared.
Owner retirement is therefore insufficient evidence to select the allowance.
A failed or rolled-back collection must grant no wider allowance to a later group.
An ordinary delivery staged after a successful collection can publish in that collection's
group. A later foreground-only group uses the ordinary bound.
Publish membership, packed segments, heap, input frontier and output in one transaction.
When slot IDs move, remove memberships in every changed or dropped old segment before
inserting new memberships. Overlap with an untouched segment refuses atomically.

The first 8,192-membership proposal covered one full segment on each side. In the
4,097-entry fixture, subsequent guest allocations crossed a 19-ID tail and an ordinary
publication refused. Segment replacement reindexes retained IDs alongside the changed IDs.
For example, popping three from a list of 4,098 replaces 4,096 memberships with 4,095
and drops the two-entry tail. A1 admits all 8,193 operations. Its 16,384 ceiling covers
two replaced segments on both sides. Compare the unpadded guest fixture and independent
bounds at 16,384 and 16,385. More extensive foreground changes remain bounded.

For recovery, reserve up to four packed bytes per new ID plus the existing 512 work
units per old or new membership. This gives 8,454,144 work units for an ordinary
input and 4,311,744,512 for a collection input in addition to its mark-and-sweep
reserve. Attachment uses the larger inventory ceiling in its own quote.

## Verification

1. Use the same cleared-Map workload that refused at the G2 inventory gate.
   Stage at one-short and exact guest budgets and compare replay and separate notification.
   Check the weak transition and subsequent allocations through guest observations.
2. Measure SQLite packed reads and bytes on reopen, and membership rows removed and
   inserted at publication. Measure the observed WAL file size separately. Include an
   unchanged large inventory and an ordinary tail edit after reopen. Check that the
   edit rewrites only changed segments. Report any eager inventory read during wake.
3. Force a failure before commit after the store has processed a real allocator delta.
   Reopen the predecessor and repeat the operation. After loss of a successful reply,
   recover the new input frontier, exact allocator order and complete output.
4. Exercise the bounds independently at their accepted and first refused values.
   Reserve host work for attachment, recovery and replay before performing the associated
   work. Keep this accounting separate from guest receipts and device measurements.
5. Run the million-entry cleared and dead-owner cases on the native paths and compare
   future allocations. Include the earlier catalogs' refusal, cross-open controls and
   the mostly-live workload. Record each release gap alongside the tests that ran.
