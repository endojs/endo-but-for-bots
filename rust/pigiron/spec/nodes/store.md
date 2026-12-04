---
id: store
kind: behaviour
depends: []
---

# Checkpoint store

## Contract

The logical store exposes a checkpoint identifier, keyed roots, versioned metadata, and point
records addressed by opaque identities. It also exposes the committed input frontier, ordered
syscall batches, and any consumer transaction data published with the checkpoint.
One authoritative head describes all these parts. The consumer exclusively owns execution
for the vat. The checkpoint comparison protects publication against a stale expected head.

The adapter can stream private writes in an abortable transaction or prepare versions for
atomic publication. Streaming preserves the delivery rollback boundary inside a checkpoint group.
The same logical interface applies to native and browser WebAssembly embeddings.
[Native heap maintenance](heap-reclamation.md) uses the same snapshot and expected-head
publication contract at a resolved committed boundary.

```ts
export interface Checkpoint {
  readonly revision: string;
  readonly formatVersion: string;
}

export type RecordRead<Record> =
  | { readonly status: 'found'; readonly record: Record }
  | { readonly status: 'absent' | 'stale' | 'corrupt' | 'contention' | 'storage-error' };

export type Publication =
  | { readonly status: 'committed'; readonly checkpoint: Checkpoint }
  | { readonly status: 'conflict' | 'contention' | 'failed' | 'indeterminate' };
```

## Requirements

- **STORE-SNAPSHOT-1** — Every successful read through a snapshot belongs to that snapshot.
  An adapter can retain older snapshots or report stale when a revision is unavailable.
  Distinguish absence within the requested snapshot from stale or unavailable snapshots,
  corruption, contention, and storage errors. Point reads require no enumeration.
- **STORE-COMMIT-1** — Compare the expected checkpoint and atomically publish one new head.
  The transition includes metadata, roots, allocation state, heap and execution deltas, the
  consumed input frontier, the stable ordered syscall batch, and consumer marker or opaque
  consumer transaction data. An equivalent composition must have the same recovery semantics.
  Physical writes may stage a partial delta privately. A delivery-level rollback removes all
  staged parts of that delivery while preserving the earlier staged prefix.
  Readers and recovery observe only complete committed checkpoints.
  Publishing from a stale expected head cannot replace a newer checkpoint.
- **STORE-FAILURE-1** — Abort of a group or known publication failure exposes none of its
  changes or outputs. A crash recovers a complete old or new checkpoint.
  After an indeterminate result the consumer waits until the original publication has settled
  or can no longer publish. It then reads the authoritative head and compares the attempted
  publication's unique marker or equivalent checkpoint identity.
  A matching marker confirms publication. An unchanged expected head confirms nonpublication
  once the attempt can no longer publish. Any unresolved or inaccessible state blocks retry
  and dispatch of the attempted batch.
  A recovered committed batch retains the same IDs, payloads and order, subject to the
  [consumer retention contract](../decisions/output-retention.md).
- **STORE-COMPATIBILITY-1** — Distinguish fresh storage from valid, unsupported, and corrupted
  checkpoints. Check version metadata before supplying a snapshot.
  Reject unknown formats unless a supported upgrade explicitly applies.
  Upgrades have the same atomic and recovery guarantees as checkpoint publication.
  Validate point records when loading them.
- **STORE-POINT-LOOKUP-1** — Support keyed reads and deltas for collection metadata, entries,
  and index records in the same snapshot as roots and object records.
  Address the index directly by collection identity and lookup key, including after a cold
  reopen. Persist metadata, entries, and index updates atomically with the checkpoint.
  The layout allows bounded result records and index traversal proportional to index depth.
  Collection-sized blobs, scans, and index rebuilds are excluded from this path.

- **STORE-GC-QUERIES-1** — A tuple claiming release GC query support supplies the
  [typed GC store query contract](gc-store-queries.md), including the bound on ordered
  successors, the exact private pre-delivery overlay, and atomic authoritative indexes
  or certified projections. Maintain expected-head publication for any destructive
  result. Apply the same logical access and work requirements to pluggable adapters.

## Vectors

- **STORE-SNAPSHOT-1** — Capture a read snapshot and publish changes to two records under the
  exclusive writer. Reading the second record through the old snapshot gives the old value or
  stale. A fresh snapshot distinguishes an absent key from a malformed record.
- **STORE-COMMIT-1** — Stage dirty records while executing a group and inspect from a separate
  reader. Then publish its roots, input frontier, outbound batch and consumer marker.
  The reader observes one complete revision. A stale expected head cannot overwrite it.
- **STORE-FAILURE-1** — Fail while staging a dirty record, crash after staging output but before
  publishing, and lose acknowledgement after publishing. The first two restore the old frontier,
  state and outputs. In the third, recover the new frontier and original batch and skip those
  inputs. Simulate a timeout while publication may still be running. An old head observed
  before that attempt settles is insufficient to retry. An unavailable reconciliation read
  permits neither dispatch of the attempted batch nor execution retry.
- **STORE-COMPATIBILITY-1** — Open fresh, valid, unsupported and malformed stores.
  Where an upgrade exists, interrupt it. Recovery exposes a complete old or new format.
- **STORE-POINT-LOOKUP-1** — Cold-open a million-entry checkpoint, read a root, one entry and its
  value, then publish an output and replace one entry. Access only the selected records, index
  paths and required bookkeeping. Interleave the point reads with a new publication to verify
  coherence or explicit staleness. Crash while staging an entry replacement and verify that
  both the old entry and old index remain authoritative.

- **STORE-GC-QUERIES-1** — Run the [GC access, continuation and authority vectors](gc-store-queries.md#vectors)
  against each qualifying adapter, including committed and private pre-delivery views.

## Registry

The [checkpoint-store registry](../registries/checkpoint-store.md) defines the first
conformance operations and exact transaction, retry, and publication fault fixtures.

## Decisions

- [Commit boundary](../decisions/commit-boundary.md)
- [Output retention](../decisions/output-retention.md)
- [Store authority](../decisions/store-authority.md)

## Open questions

- Which format upgrades, if any, belong to the first format's compatibility policy?
