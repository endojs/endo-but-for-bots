---
id: native-checkpoint-primitives
kind: behaviour
target: rust
prefix: IH-NATIVE
depends: [native-delivery-primitives]
---

# Checkpoint and restore an ordinary native heap

## Contract

The caller explicitly commits a quiescent ordinary native heap to SQLite and can
reopen it through the ordinary restore path.

## Requirements

- **IH-NATIVE-CHECKPOINT-1** — At a supported quiescent boundary, an explicit caller
  checkpoint atomically commits the ordinary heap through the native SQLite store.
  A checkpoint that aborts before commit leaves the prior committed heap restorable and
  exposes no partial successor.
  A fresh process can open and restore a committed compatible heap using the ordinary readers.
  Preserve guest state and matching boot, meter and host identity, including a supported boot
  endowment when present.
  Use the existing heap container, row schema and store schema with the current U1 meter.
  Reject incompatible meter identities even when their cost weights match.
  Transfer the owned slot, free-list and chunk vectors into an eager restore without
  cloning the complete arenas.
  Preserve validation of slot counts, free entries and chunk bounds.
  On a lazily restored buffer, a TypedArray or DataView element read needs only
  its backing header and the extents intersecting the element.
  Bounded copies may additionally read their source and destination ranges.
  Preserve typed element conversion, byte order, view offsets and overlap semantics.
  When an existing buffer changes, only extents intersecting the destination range
  of a point or bounded bulk write may become dirty from that write.
  Keep partially overwritten extent contents and the language's overlapping copy order.
  Unrelated allocation, collection or metadata updates may dirty their own rows.
- **IH-NATIVE-ROLLBACK-1** — Execution and checkpoint are separate calls.
  Successful execution changes the live interpreter and leaves the durable heap unchanged
  until the caller explicitly checkpoints.
  After an execution abort or other potentially mutating failure, the caller must discard
  the affected interpreter or restore a known good checkpoint before another input or
  checkpoint.
  The failed run does not restore live state by itself.
  A restored checkpoint excludes guest writes and runnable jobs added by the failed run.
  An execution completed with a guest throw follows the ordinary caller checkpoint policy.

## Vectors

See the [native primitive vectors](../registries/native-primitive-vectors.md).

## Decisions

See the [profile decision](../decisions/native-primitive-boundary.md).

## Open questions

The native target records execution evidence against the named vectors.
