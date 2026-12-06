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
