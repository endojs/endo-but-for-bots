---
id: native-allocator-publication-scale
kind: registry
target: rust
depends: [native-large-collection, native-physical-reclamation, native-collection-publication]
affects: [IH-MAP-TRACE-1, IH-MAP-PUBLISH-1, IH-PUB-ATOMIC-1, IH-RECLAIM-EQUIVALENCE-1]
---

# Publishing allocator state after a large collection

The large collection catalog can mark a million-entry live Map. Clearing a 4,097-row
Map, retaining one entry and then collecting exposes a different limit. The collector
finishes, but the publication envelope allows only 4,096 free slot IDs. Its failed
publication preserves the usable predecessor.
The [native measurements](../../targets/native/evidence/m6/large-collection/README.md#operating-limits)
locate the same first refusal after clearing a million-entry Map.
This candidate has 4,000,024 free IDs and 16,000,096 changed packed bytes.

Use the existing packed free-list segments, slot-membership projection and publication
transaction as the starting point. The slot ceiling of 4,194,304 implies up to 16 MiB
of four-byte IDs across 1,024 full segments. Keep the limits on ordinary foreground
writes visible. In a fresh-history trial distinguish these four independently measurable
parts of an explicit collection.

1. Count committed reusable slots and bytes, including unchanged packed segments.
   Preserve the free list's order and the exact next slot allocated after reopen.
2. Count changed, replaced and removed segments and their old and new sizes.
   A small edit to a large existing free list must not rewrite the entire list.
   Report dirty slot records, pages, chunks, edges and small sections separately.
3. Count membership rows and index entries removed and inserted by SQLite, scratch
   bytes held simultaneously, WAL growth and recovery reads. Measure memory-store
   rebuilding of the same membership separately. Include slot IDs moving between
   segments and verify uniqueness against the unchanged segments.
4. Keep each externally visible publication atomic across all internal write batches.
   Reopen after loss of the writer before commit and after loss of a successful reply.
   Inspect the heap, token, allocator order, directory, weak state, input frontier and
   complete ordered output. A failed publication must leave an ordinary delivery usable.

Compare an unchanged large free list, a mostly live million-entry Map, a cleared Map
with a live wrapper, and a dead indexed owner whose slot is reused after publication.
Use actual million-row initial populations for the last two release-scale cases.
Record open, first point, mark and sweep, publication, detach and the next cold point
separately. The consumer requests one exclusive logical collection. Physical storage
batches and slot-index maintenance must not create guest-visible turns or run callbacks.
Compare exact and one-short guest receipts, later separate notification and future
allocation choices on the two stores.

Verify bounds for committed inventory, changed packed bytes, membership operations
and transaction space before adopting a wider policy. Changing a historical catalog's
admission results or requiring an existing store to migrate is a release decision.
The trial can use a fresh history and preserve old readers while those costs are measured.

## Complete SQLite open on paired live Maps

Measure the allocator publication store's normal cold connection open separately from
VM attachment and the selected guest operation.
Start observation before the first schema or publication query on that connection.
Include both validation passes and the intervening locking checks.
Use closed disposable copies of same-schema histories with 1,024 and 1,000,000 current
object-valued entries and independently check the directory and stored frontier.

Use test-only SQLite statement tracing and a progress callback to count approximate
virtual-machine work.
Check the source of every executed statement and exclude Map row bodies, slot record
and page bodies, chunk extents, free-list segments and other heap inventories.
Distinguish preparation of the existing projection point queries from their execution.
Forbid unexpected access during the open even if a query could bypass the virtual-machine
work comparison through a specialized SQLite opcode.
For this pair, expect fewer than 4,096 progress callbacks per open and at most 128
additional callbacks at one million entries.
As a negative control, force a non-short-circuit aggregate over the same Map body table.
The million-row control must exceed the small control by at least a factor of 500.
Also test the authorization boundary with a direct row count and the body-reading
aggregate.

This measurement describes SQLite connection-cold logical work.
Copying or inspecting the fixtures may warm the operating system cache.
Device I/O, pager reads internal to SQLite instructions, and recovery of a nonempty WAL
require separate measurements.

The [paired cold-open evidence](../../targets/native/evidence/m7/sqlite-cold-open.md)
records the measured SQLite statements, callback bounds and body-scan control.
