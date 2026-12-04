---
id: heap-reclamation
kind: behaviour
prefix: RECLAIM
depends: [heap, store, turn, sqlite, vat-wake, workload-measurement]
---

# Bounded native heap reclamation

## Contract

The trusted consumer may request a native maintenance slice at a resolved, committed boundary
with exclusive vat ownership and no private group.
The consumer chooses whether and when to grant a slice and authorize any publication.
A slice takes the expected head and caller-supplied `u64` limits on record operations and
logical bytes. It reports actual work within both limits.
The Rust embedding may expose the following outcome vocabulary through its existing store
types. These variants describe semantics and leave the embedding entry point open.

```ts
export interface MaintenanceBudget {
  readonly recordOperations: bigint;
  readonly logicalBytes: bigint;
}
export type MaintenanceProgress = "deferred" | "more" | "complete";
```

`Deferred` means that the supplied allowance cannot cover the next safe quantum.
`More` means the slice advanced and work remains against its coverage boundary.
`Complete` certifies completion for that boundary.
A reply reports any resulting committed head or attempted publication identity under the
existing store contract. Existing store outcomes cover operational failures and publication reconciliation.
The [native root and edge registry](../registries/native-reclamation-roots.md) defines the
inventory. The [native qualification registry](../registries/native-reclamation-checks.md)
defines the accounting and fixtures.
Qualifying native tuples use the [GC store query contract](gc-store-queries.md) to supply
this inventory, point validation, and scoped removal paths.

## Requirements

- **RECLAIM-LIVE-1** — Compute the live set for one coherent authoritative graph from its
  complete root inventory.
  Close the set over strong references and, in any admitted weak collection profile, apply
  the WeakMap ephemeron rule to a fixed point.
  A retained point includes any validation, dispatch or index companion needed to operate
  on the live state. Preserve live identity, aliasing, ordering, brands, authority and all
  profile-specific invariants.
  Reachability follows typed record roles across namespaces, including references in keys
  or derived indexes. Unknown roles or malformed data encountered before proving safety
  prevent destructive progress based on those data.
- **RECLAIM-DEAD-1** — Once a full collection completes against an unchanged finite graph,
  its unreachable heap and execution records and their dead owned index points are absent
  from the current logical record inventory, including pre-existing unreachable cycles
  and allocations that never became durably rooted.
  Retired artifacts become reclaimable only after all authority and execution paths to them
  are gone. Byte-only output and opaque consumer data retain no heap state.
  Keep monotone committed allocation and issuance state under its existing rules.
  The logical guarantee permits an adapter to retain older coherent snapshots and defer
  physical page reuse or file shrinking.
- **RECLAIM-BOUNDS-1** — Charge each logical record read, write and delete attempt, including
  probes, scans, maintenance metadata and staging, and the logical key and value bytes
  processed, to the slice before exceeding either supplied limit.
  Count revisits and cache-served records. Budget includes initialization, verification,
  restart, retry and publication work performed by the slice. Reclaimed record and byte
  inventory is a separate measurement.
  Each supported tuple and layout documents an operation allowance sufficient for the next
  advancing quantum, independent of graph size, owner fanout and cycle size. It also
  documents a sufficient byte allowance for that quantum. Where valid encoded records can
  exceed a fixed byte allowance, bound and resume their processing by charged chunks or
  specify how the caller can supply a sufficient allowance based on the largest indivisible
  record, including publication metadata. Any work to determine that allowance is charged.
  A zero allowance on either dimension returns `Deferred` with zero charged work. Smaller
  positive allowances may defer, but an allowance meeting both documented conditions must
  advance or complete on a stable valid checkpoint when no operational failure occurs.
  Document native index and decode bounds in terms of charged operations, bytes and index
  depth. A single statement or packed row cannot hide a scan or uncharged logical work.
  Long scans, large families and cycles must allow interruption between bounded quanta.
  A finite unchanged valid checkpoint completes after finitely many successful slices
  supplied the documented allowances. Successful slices cannot indefinitely repeat the
  same work. An interrupted attempt may repeat its unfinished work.
- **RECLAIM-RACE-1** — A destructive action requires a proof still valid for the revision
  against which it is installed. If a consumer publishes between slices, reconcile or
  invalidate carried work before using it, including changes to pins, roots, edges,
  admissions, and allocations. A stale expected head yields a conflict or stale outcome
  without changing guest state.
  A proof from an older snapshot alone gives no authority to remove records from the head.
- **RECLAIM-DURABLE-1** — Reclamation is atomic with respect to each exposed snapshot.
  Use the existing expected-head and marker rules and a consumer-authorized unique
  publication identity when changing the authoritative logical inventory. Private progress
  may leave the head unchanged. A maintenance publication advances the opaque store
  revision, publishes zero deliveries, preserves compatibility tuple, frontier, consumer
  bytes and every retained output batch and creates no output or retirement.
  The head and inventory changes are visible to the trusted store consumer. The consumer
  retains sole authority over output dispatch and durable disposition.
  Release exclusive ownership or retry an indeterminate publication only after the original
  attempt can no longer publish and the consumer reconciles its marker.
  An old snapshot reads a coherent old view or yields stale.
  Every published intermediate view independently passes the admitted checkpoint and transfer
  invariants, even where dead records have cross-references.
  If local validation rules require many dead points to disappear together, prepare
  bounded private work and install a bounded visibility change, or prove that each
  incremental removal leaves a valid view.
  Transfer freezes the existing authoritative boundary. Destination correctness is independent
  of private maintenance progress, which does not transfer as guest state.
- **RECLAIM-INVISIBLE-1** — Maintenance executes no guest instructions, syscalls, hooks,
  Promise reactions or cleanup callbacks.
  In an admitting [FinalizationRegistry profile](finalization-registry.md), the trusted consumer
  submits logical GC and cleanup as separate ordered, replayable deliveries.
  Logical GC runs to completion and atomically changes guest-visible clearing and eligibility.
  Cleanup runs guest finalizers from the current eligible index.
  Private physical reclamation has no authority to perform either operation, change their outcome,
  or append to the consumer's external input queues.
  Maintenance imposes no replay credits and leaves all deterministic delivery resource,
  rollback and credit outcomes unchanged for the same logical inputs, budgets and
  admitted checkpoint.
  After reopening, guest delivery observes the same authorized state, identities, order and
  pending execution as before maintenance under the same logical GC and cleanup input history.
  A consumer can distinguish store revisions and
  absent dead points through its trusted store operations.
  Copying or holding host bytes grants no authority. Reclamation cannot reactivate a retired
  pin or expose an unpublished identity.
- **RECLAIM-WAKE-1** — Ordinary open, wake, delivery, point update, commit, output read and
  close require no collection slice, inventory, rebuild, catch-up or wait for pending
  collection work under the embedding's scheduling.
  The [point wake and publication bounds](vat-wake.md) apply with eligible or interrupted
  maintenance present. Changes to track reclamation in foreground delivery or publication,
  if any, have bounded cost in affected records and bytes, independent of untouched durable
  state. The consumer can leave collection disabled indefinitely.
- **RECLAIM-COMPAT-1** — Apply removal only to explicitly supported native format and
  layout combinations with a complete record-role classifier for the admitted tuple.
  Existing admitted checkpoints still open, run and transfer under their current compatibility
  rules. Opening an older checkpoint does not automatically scan or upgrade it.
  If collection support needs persistent compatibility metadata or an upgrade, recognize it
  separately with the existing atomic format checks, preserving the execution tuple,
  authorized state, frontier and output retention.
  Unsupported maintenance leaves the checkpoint usable under its existing execution contract.

## Vectors

| Requirement | Native Rust probe and result |
| --- | --- |
| RECLAIM-LIVE-1 | Test every owner and edge family in the root registry using sole-path live witnesses and otherwise identical dead companions. Cold wake reads live witnesses through the original authority with exact identity and order. Include ephemeron chains and self-retaining value/key cycles when weak collections are admitted. |
| RECLAIM-DEAD-1 | Run the 8- and 16-input history fixture, reclaim before and after settlement, and independently inventory all attributable heap and execution subrecords. Pending captures remain before settlement, and dead cycles and settled captures have zero remaining records after coverage completes. |
| RECLAIM-BOUNDS-1 | Give zero, undersized and sufficient allowances to graphs with unrelated live growth, a high-fanout object, and a large dead strongly connected component. An independent counter shows every slice within both limits. Sufficient grants reach completion on a stable graph. |
| RECLAIM-RACE-1 | Interrupt between proof and removal, then pin, repoint or admit through an authorized path, or allocate into the coverage range. Old work cannot sweep resulting live state. Compare fresh and stale expected heads. |
| RECLAIM-DURABLE-1 | Fault the native adapter before, during and after maintenance publication. Reconcile any lost acknowledgement. Probe old snapshots and native export/import after every durable step in a dead cross-referenced graph. Continue guest delivery from each recovered head. |
| RECLAIM-INVISIBLE-1 | Compare disabled, sliced, cold and crash/retry schedules using exact and one-short guest budgets. Their fuel, rollback, frontier, output disposition and identity observations agree. Previously published IDs remain unchanged across maintenance. |
| RECLAIM-WAKE-1 | Run the native small and million-entry Map hit, miss and point mutation probes with maintenance pending or interrupted. Keep every existing wake limit, including the independently metered seek path and the absence of decoded unrelated value records. |
| RECLAIM-COMPAT-1 | Reopen a historical layout and both plain and resolver-capable profiles. Compare authorized deliveries and transfer against controls. Exercise explicit compatible enrollment if needed, and verify unsupported maintenance leaves the head unchanged. |

## Decisions

- [Consumer-controlled native maintenance](../decisions/native-reclamation-boundary.md)
- [Store authority](../decisions/store-authority.md)
- [Commit boundary](../decisions/commit-boundary.md)

## Open questions

The first native implementation will identify which checkpoint formats have complete
root and edge coverage. Each supported format requires its own qualification evidence.
