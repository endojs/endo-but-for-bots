---
id: heap-reclamation
kind: behaviour
prefix: RECLAIM
depends: [heap, store, turn, sqlite, vat-wake, workload-measurement]
---

# Bounded native heap reclamation

## Contract

The trusted consumer may request a native maintenance slice at a resolved, committed boundary
with exclusive vat ownership and no private delivery group.
The consumer runs one operation at a time per vat.
Private maintenance work may span slices, with no intervening guest input required.
One pass covers the entire finite inventory at its bound source, including dead records
that never had a durable root. A key range or record family alone cannot certify a pass.
An explicit logical GC still runs to completion or failure as one replayable input.
Maintenance grants never split that input or authorize a guest callback.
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
export type MaintenanceProgress = "deferred" | "more" | "awaiting-publication" | "complete";
```

`Deferred` means insufficient allowance and no certified progress in this call.
`More` means the call advanced a certified position and work remains.
`Complete` certifies that the authoritative result meets RECLAIM-DEAD-1 for this pass.
Private staging, mark completion and a submitted publication alone cannot certify it.
`Awaiting-publication` means further progress needs consumer publication authority.
Waiting alone supplies no progress. The consumer may withhold authorization indefinitely.
Each result identifies the covered source, charged work, any changed head and any
attempted publication marker with its outcome. Report failed attempts' work too.
With zero allowance, perform no probes and distinguish the caller's expected
source from verified coverage.
Distinguish unsupported maintenance, stale source, invalid evidence, corrupt records,
contention and storage failure from progress. An uncertain publication requires
reconciliation under the [store contract](store.md), even after process loss.
The [native root and edge registry](../registries/native-reclamation-roots.md) defines the
inventory. The [native qualification registry](../registries/native-reclamation-checks.md)
defines the accounting and fixtures.
Qualifying native tuples use the [GC store query contract](gc-store-queries.md) to supply
this inventory, point validation, and scoped removal paths.

## Requirements

- **RECLAIM-LIVE-1** — Compute semantic liveness for one coherent authoritative graph from its
  complete root inventory.
  Close the set over strong references and, in any admitted weak collection profile, apply
  the WeakMap ephemeron rule to a fixed point.
  Only logical GC can clear targets or create eligibility in a profile that
  admits [finalizers](finalization-registry.md). Consumption and unregister can
  still remove registrations.
  Preserve live identity, aliasing, ordering, brands, authority and all
  profile-specific invariants.
  Reachability follows typed record roles across namespaces, including references in keys
  or derived indexes. Unknown roles or malformed data encountered before proving safety
  prevent destructive progress based on those data.
- **RECLAIM-RETAIN-1** — Separately compute the least set of records needed to preserve
  semantic liveness, outstanding authorized operations and the selected format's
  validation obligations. Include pending finalizers even when their owners have
  since lost their last guest path. Close over everything those operations can
  observe, including strong and conditional paths, and required owned companions
  under the [retention rules](../registries/native-reclamation-roots.md#storage-retention-between-logical-inputs).
  Preserve active weak references and their required evidence until their authorized
  removal. A storage obligation alone cannot mark an identity in logical GC.
  Reevaluate obligations after consumption, unregister, logical GC and other edits.
  Require an independent reason to keep each shared companion after its last owner dies.
- **RECLAIM-DEAD-1** — Once a full maintenance pass completes against an unchanged finite
  guest graph, all heap and execution records outside RECLAIM-RETAIN-1 and their
  exclusively owned index points are absent from the authoritative inventory.
  This includes pre-existing unreachable cycles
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
  advance or complete on a stable valid checkpoint when no operational failure occurs
  and the necessary publication authority is available.
  Document native index and decode bounds in terms of charged operations, bytes and index
  depth. A single statement or packed row cannot hide a scan or uncharged logical work.
  Long scans, large families and cycles must allow interruption between bounded quanta.
  Stop before either counter would overflow or exceed its allowance.
  Reserve work to settle or safely invalidate a partial step before issuing it.
  Count private indexes, cursor updates, discarded work and cleanup of obsolete scratch.
  A bounded visibility change cannot hide uncharged work on another path.
- **RECLAIM-PROGRESS-1** — Given a finite stable guest graph, sufficient grants,
  authorization for each needed publication and no further faults, finish in finitely
  many slices. Give a per-phase advancing bound and a finite measure of remaining work
  across phases, including preparation and retirement of obsolete private state
  once independent readers release their snapshots.
  Identify what each successful slice covers. No empty cursor churn counts as progress.
  A pass's own maintenance publications preserve this guarantee. Account for their
  removals and rebind remaining work to the new head before further use.
  A restarted or invalidated pass cannot claim another pass's coverage.
  Report work repeated after interruption. A stable window suffices for this guarantee.
  Separately qualify [reuse across guest edits](gc-store-queries.md#requirements).
- **RECLAIM-RACE-1** — A destructive action requires a proof still valid for the revision
  against which it is installed. If a consumer publishes between slices, reconcile or
  invalidate carried work before using it, including changes to pins, roots, edges,
  admissions, and allocations. A stale expected head yields a conflict or stale outcome
  without changing guest state.
  Bind coverage to the authoritative lineage, checkpoint instance, complete head, layout,
  execution tuple, classifier version and private workspace generation.
  Recheck that binding atomically with publication.
  Equal labels, paths or serialized heads alone cannot reattach an old proof.
  After reopen, continue only from verified contiguous progress on the same source
  or a certified transition under [the query contract](gc-store-queries.md).
  Otherwise discard its authority and start fresh. A lost process-local pin expires.
  A proof from an older snapshot alone gives no authority to remove records from the head.
- **RECLAIM-DURABLE-1** — Reclamation is atomic with respect to each exposed snapshot.
  Use the existing expected-head and marker rules and a consumer-authorized unique
  publication identity when changing the authoritative logical inventory. Private progress
  may leave the head unchanged. A maintenance publication advances the opaque store
  revision, publishes zero deliveries, preserves compatibility tuple, frontier, consumer
  bytes and every retained output batch and creates no output or retirement.
  The head and inventory changes are visible to the trusted store consumer. The consumer
  retains sole authority over output dispatch and durable disposition.
  After an indeterminate publication the exclusive driver or its recovery successor
  must ensure the original attempt can no longer publish and reconcile its marker.
  Reconcile by the unique attempt identity even when the old and new frontiers and
  consumer bytes are identical. Until resolved, do not retry the attempt, advance
  the head or infer output disposition from it.
  A private scratch transaction cannot settle an authoritative commit.
  Install certified progress with its changes or recover it from the confirmed head.
  Never resume past an unconfirmed deletion.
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
- **RECLAIM-FUEL-1** — For a tuple combining logical GC and reclamation, define the
  canonical debit sequence and logical quota inputs independently of physical retention.
  Charge each input for tracking its own allocations and edits as they occur.
  Charge logical GC for its remaining deterministic work without rebilling those updates.
  Identical delivery history with and without maintenance must produce identical charges
  in order, including the first unfunded debit, remaining balance and resource outcomes.
  This applies to subsequent GC and cleanup as well as ordinary execution.
  Bound all data-dependent work under the [metering contract](meter.md), including
  validation of records left behind when maintenance is disabled.
  Charge private maintenance to its own allowances. Evicting its caches must preserve
  the logical sequence. A change to the fuel schedule requires a new execution profile.
- **RECLAIM-WAKE-1** — Ordinary open, wake, delivery, point update, commit, output read and
  close require no collection slice, inventory, rebuild, catch-up or wait for pending
  collection work under the embedding's scheduling.
  The [point wake and publication bounds](vat-wake.md) apply with eligible or interrupted
  maintenance present. Changes to track reclamation in foreground delivery or publication,
  if any, have bounded cost in affected records and bytes, independent of untouched durable
  state. The consumer can leave collection disabled indefinitely.
  Between grants release any writer lock that would block ordinary execution.
  Bound or separately retire abandoned scratch, private versions and snapshot pins
  without forcing a foreground scan or unbounded WAL retention by the collector.
- **RECLAIM-COMPAT-1** — Apply removal only to explicitly supported native format and
  layout combinations with a complete record-role classifier for the admitted tuple.
  Existing admitted checkpoints still open, run and transfer under their current compatibility
  rules. Opening an older checkpoint does not automatically scan or upgrade it.
  If collection support needs persistent compatibility metadata or an upgrade, recognize it
  separately with the existing atomic format checks, preserving the execution tuple,
  authorized state, frontier and output retention.
  Unsupported maintenance leaves the checkpoint usable under its existing execution contract.
  A read-only inventory, a positive mark or a demonstration on a closed record family
  never establishes general reclamation support.
  [Profile 69](finalization-native69-cleanup.md) charges a full logical inventory
  and rejects destructive maintenance. Its tariff cannot simply be applied to fewer
  stored rows after a sweep.

## Vectors

| Requirement | Native Rust probe and result |
| --- | --- |
| RECLAIM-LIVE-1 | Test every owner and edge family in the root registry using sole-path live witnesses and otherwise identical dead companions. Cold wake reads live witnesses through the original authority with exact identity and order. Include ephemeron chains and self-retaining value/key cycles when weak collections are admitted. |
| RECLAIM-RETAIN-1 | Drop an eligible registry's last guest path, sweep, then reopen. Direct cleanup can observe a held key's original WeakMap value. In a separate run a logical GC before cleanup retires that owner and invalidates the dead key. See the [paired fixture](../registries/native-reclamation-checks.md#pending-callback-and-weak-identity). |
| RECLAIM-DEAD-1 | Run the 8- and 16-input history fixture, reclaim before and after settlement, and independently inventory all attributable heap and execution subrecords. Pending captures remain before settlement, and dead cycles and settled captures have zero remaining records after coverage completes. |
| RECLAIM-BOUNDS-1 | Give zero, undersized and sufficient allowances to graphs with unrelated live growth, a high-fanout object, and a large dead strongly connected component. An independent counter shows every slice within both limits. Sufficient grants reach completion on a stable graph. |
| RECLAIM-PROGRESS-1 | Fund a pass in minimum advancing grants. Withhold publication at a prepared change, then permit multiple maintenance revisions on the same guest graph. Verify finite completion, including obsolete scratch retirement. No withheld or ambiguous change contributes a published removal. |
| RECLAIM-RACE-1 | Interrupt between proof and removal, then pin, repoint or admit through an authorized path, or allocate into the coverage range. Old work cannot sweep resulting live state. Compare fresh and stale expected heads. |
| RECLAIM-DURABLE-1 | Fault the native adapter before, during and after maintenance publication. Reconcile any lost acknowledgement. Probe old snapshots and native export/import after every durable step in a dead cross-referenced graph. Continue guest delivery from each recovered head. |
| RECLAIM-INVISIBLE-1 | Compare disabled, sliced, cold and crash/retry schedules using exact and one-short guest budgets. Their fuel, rollback, frontier, output disposition and identity observations agree. Previously published IDs remain unchanged across maintenance. |
| RECLAIM-FUEL-1 | Create, mutate and drop a large cycle. Verify the tracking debits in those deliveries. Physically sweep in only one of two otherwise identical histories. Run two logical GCs and a cleanup at exact and one-short budgets. Compare the entire transcript, exhaustion, rollback and retry after reopen. Reject charging for remaining physical rows or billing old tracking work again. |
| RECLAIM-WAKE-1 | Run the native small and million-entry Map hit, miss and point mutation probes with maintenance pending or interrupted. Keep every existing wake limit, including the independently metered seek path and the absence of decoded unrelated value records. |
| RECLAIM-COMPAT-1 | Reopen a historical layout and both plain and resolver-capable profiles. Compare authorized deliveries and transfer against controls. Exercise explicit compatible enrollment if needed, and verify unsupported maintenance leaves the head unchanged. |

## Decisions

- [Consumer-controlled native maintenance](../decisions/native-reclamation-boundary.md)
- [Store authority](../decisions/store-authority.md)
- [Commit boundary](../decisions/commit-boundary.md)
- [Logical GC accounting after reclamation](../decisions/reclamation-gc-accounting.md)

## Open questions

The [weak reclamation qualification gap](../holes/weak-reclamation-certification.md)
remains open. The [profile 61 candidate](../registries/native-reclamation-profile-61.md)
has separate inventory evidence.
An exact tariff implementing the [accounting decision](../decisions/reclamation-gc-accounting.md)
remains to be qualified for a combined profile.
