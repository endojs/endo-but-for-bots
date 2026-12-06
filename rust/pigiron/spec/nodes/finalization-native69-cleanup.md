---
id: finalization-native69-cleanup
kind: behaviour
target: rust
world: open
prefix: CLEANUP69
depends: [finalization-native68-cells, finalization-indexed-discovery, finalization-eligibility-order, finalization-native-reachability, ephemeron-mark, promise-jobs]
---

# Native logical GC and finalizer delivery

## Contract

The consumer owns the external message queue and chooses when to make each call.
Logical GC runs to completion and makes eligible registrations available for a later
finalizer call. GC never executes guest code. The consumer may publish, reopen, make
ordinary deliveries or run another GC before calling finalizers.
Both operations follow the [registry](finalization-registry.md), [turn](turn.md),
[metering](meter.md) and [store](store.md) contracts.

```rust
pub struct CollectionInput;
pub struct CleanupDeliveryInput {
    pub callback_limit: u64,
}
```

`run_collection` accepts a typed collection input and `run_cleanup_delivery` accepts a
typed finalizer input. Each takes the exclusive group and its own total fuel as u64.
Each returns `Result<DeliveryProgress, StoreError>` with ordinary fuel accounting.
The consumer can record and replay these inputs in order. Neither carries a registry,
target, callable, mark result or script. Internal work cursors stay private to the VM.
Neither operation exposes a pause, resume or cancellation handle.
An operational interruption terminates the call and discards its private continuation.
After loss of the group, the consumer replays from the committed frontier.

### Native development entry

Build with the opt-in `native-finalization` feature, which includes `gc-queries`.
For SQLite also enable `native-sqlite` and use `SqliteStore::open_finalization_registry`.
On an empty native writer call `vm::create_finalization_registry_compartment`.
Selecting the format establishes an empty Promise queue even if the consumer publishes
before creating the first compartment.
Additional compartments share the existing quiescent queue.
Use the existing profile-specific compiler and installation API with
`ScriptProfile::FinalizationRegistry69` and the ordinary `vm::run_delivery`.
Use `vm::run_collection` and `vm::run_cleanup_delivery` on that same writer.
Publish with the ordinary group commit operation and the exact format 69 head.
After reopening, reacquire the writer's own pending history before guest execution,
logical GC, cleanup or publication.
Neither a diagnostic view nor a borrowed eligibility index can enable these calls.
An explicit development entry never changes a default profile or upgrades a store.

## Requirements

- **CLEANUP69-TUPLE-1** — Explicitly provision Script profile 69
  (`FinalizationRegistry69`), Script goal 1, checkpoint format 69, schedule
  `pigiron-script-work-69`, locked realm manifest `locked-realm-bootstrap-v34`,
  and native memory or SQLite `user_version=6` on an empty lineage.
  Use wire header `02 00 45 00 01 00 00 00 00 00 00 00` after `PIGIRON\0`.
  Inherit profile 68 grammar, opcode and operand rules with feature mask zero.
  Compute source digests as in FINALIZE68-TUPLE-1 with profile-and-goal bytes
  `45 00 01 00`. Validate exact tuple and artifact identity before profile-sensitive
  reads or effects. Layout 6 is exclusive to format 69, and SQLite format 69 requires
  layout 6. Format 68 and its active cells, v34 manifest, layout and schedule retain
  their existing meanings. Selecting 69 never converts an existing lineage.
  Provision through the existing native base Script interface. Browser execution,
  transfer in either direction, generic consumer invocation and destructive
  maintenance reject this tuple at their admission boundaries. Default and release
  provisioning exclude it. Activate cleanup only when both native backends supply every
  source proof, required typed record, index, guest dispatch and rollback path
  in this contract. The layout and typed points for cleared state require their
  own qualification before activation.

- **CLEANUP69-INPUT-1** — In a serialized consumer log use distinct envelope variants.
  Collection has an empty payload. Cleanup has exactly eight unsigned big-endian bytes
  encoding the positive callback limit. Reject incorrect lengths at decoding.
  For either typed entry check the exact tuple first and return `UnsupportedFormat` for
  other tuples, including format 68. Return `Conflict` for an active delivery, an
  occupied next input slot or unreconciled publication. Reject a zero cleanup limit as
  `Rejected`. Perform these checks before starting work, debiting fuel or advancing
  the frontier. Neither pending eligibility nor private maintenance wakes the vat.

- **CLEANUP69-POSITION-1** — Use a separate logical GC ordinal for clearing order.
  At Allocation key ASCII `finalization-collection` store the last sealed GC ordinal as
  exactly eight big-endian bytes. Absence means there has been no completed collection.
  Zero and other widths are corrupt. Tentatively issue its checked successor at GC start
  against the exact source, including earlier sealed inputs. Overflow ends collection
  as `ResourceExhausted` with resource `finalization-collection-ordinal` before discovery.
  Install the ordinal only upon successful completion, including an empty collection.
  New clearings take this ordinal. Previously eligible cells on still-live registries
  retain theirs. A cleanup call never issues a GC ordinal. Its inclusive admission bound
  is the pair (last sealed GC ordinal, u64::MAX) in ELIGORDER-KEY-1. Before the first GC
  the eligible indexes must be empty. An entry without a GC ordinal is corrupt.
  Each successful GC or cleanup consumes one ordinary input frontier position, even
  on an empty result or a guest throw. The ordinary decimal frontier retains its full
  width. Group abort rewinds unpublished positions and ordinals.

- **CLEANUP69-RECORDS-1** — Keep the active frame, owner, held companion, token
  index and cell allocation addresses of FINALIZE68-POINTS-1.
  Within format 69 only, replace an active frame in place on clearing.
  Use canonical big-endian unsigned fields with exact lengths and no padding.
  The following tags are hexadecimal Heap key prefixes or record bytes.

  | Heap key | Value |
  | --- | --- |
  | `20 || owner:u64 || cell:u64` after clearing | `02 || collection:u64 || tokenWidth:u8 || token || heldWidth:u32` |
  | `23 || collection:u64 || cell:u64` | `owner:u64` |
  | `24 || owner:u64 || collection:u64 || cell:u64` | Exact byte `01` |

  Collection, owner and cell are nonzero. Use ELIGORDER-KEY-1 for the suffixes
  of both index keys. A cleared cell has no target bytes. Preserve the original
  held width (1 through 131,073) and its separate held companion at the same address.
  An absent or cleared token has zero width, no bytes and no token index row.
  A retained token uses its exact v34 canonical weak suffix (3 through 130 bytes)
  and its original token index row. Reject invalid typed weak suffixes.
  Check issuer and live token role separately against the authenticated source.
  A registered Symbol cannot qualify as a token through syntactic decoding alone.
  A frame with a cleared target has exactly one matching row in each eligibility
  scope. Active frames have neither. Verify both directions, allocation frontiers,
  collection bound, owner brand, distinct registration ordinals and companions
  before certifying the image. Each indexed lookup verifies its chosen locator
  against the exact frame and opposite index. Never copy held bytes into an index.
  Unregister and consumption remove the matching indexes, token row if present,
  frame and held companion atomically. A later GC removing a dead owner's eligibility
  retires the corresponding registration with its companions in that same logical edit.
  Within layout 6 reserve the two index prefixes for these typed points.
  No format-68 decoder or writer gains these meanings.
  Local codecs may validate the shapes in isolation without admitting a new tuple.

- **CLEANUP69-ATTEMPT-1** — Bind each call and its private work to the authenticated
  lineage, tuple, checkpoint instance, exclusive group, next ordered input position,
  payload, total fuel and immutable pre-call view including all earlier sealed inputs.
  Drive GC internally through bounded steps until it completes or fails. While running
  either call refuse competing inputs and publication. Revalidate the exact source and
  workspace at internal continuations. A stale proof conveys no absence or selection
  authority. Discard the failed call's private state. Invalidate the group if its
  earlier staged state can no longer be authenticated.
  No in-flight continuation is guest-visible or checkpointed. After process loss replay
  unpublished inputs from the committed frontier. Reuse private evidence only after
  exact verification with identical logical fuel.

- **CLEANUP69-CLEAR-1** — Require the complete source-bound root, edge, incidence,
  registry and closure proofs in FINDISC-SOURCE-1, FINDISC-INDEX-1,
  FINDISC-PROJECTION-1 and FINDISC-CLEAR-1 under the [GC query contract](gc-store-queries.md).
  Use the completed closure under FINREACH-MARK-1 and consume only private
  exact-view negative claims from FINREACH-DISCOVERY-1 to prepare clearing.
  The consumer supplies no candidate identities or mark results.
  Coordinate weak invalidations and eligibility edits in the private GC overlay.
  Seal all changes together with the collection ordinal. Stage no syscall, callback
  or promise job. Persist eligible cell identity, held aliases, callback state and
  ordering across publication and reopen. Preserve the records needed to run any
  pending finalizer until consumption, unregister or a later GC removes eligibility.
  Preserve transitive callback, realm, held and token dependencies needed for later
  operation. These storage obligations supply no semantic roots to a later GC.
  Prepare and install edits in bounded operations behind the overlay's visibility gate.
  Remove the active target incidence on clearing. For a live retained token, verify
  issuance, role and any endowment authority at GC. On later inputs verify current
  companion integrity without recomputing liveness. A later GC may clear a token on
  an already eligible cell without changing its original ordinal or either order key.
  For a live owner with an unreachable token, clear the token and remove its
  companion without removing the registration. Retire all registrations of owners
  unmarked at this GC and remove their active, eligibility and token incidences.
  A pending registration whose owner loses its last guest reference after this GC
  remains eligible until consumed, unregistered or retired by another successful GC.
  A cold, sliced or precertified proof uses the same logical input and clearing order.
  A proof sealed solely on a different source, including a format-68 diagnostic
  projection, conveys no selection authority.

- **CLEANUP69-HISTORY-1** — Authenticate the complete eligibility set established by
  the latest sealed GC against its source and the exact sequence of subsequent edits.
  Maintain that invariant through every registration, unregister, consumption,
  rollback and publication. Reopen with the same authenticated history under the
  trusted store contract. An empty lineage starts with no eligibility.
  A structurally matching triple of records cannot establish the clearing ordinal
  or prove that another eligible cell was never omitted. Reject stale or incomplete
  evidence before selection. Neither a consumer queue nor a checkpoint name
  grants this authority. Only admitted roots retain guest identities through GC.

- **CLEANUP69-CALL-1** — Only a separate cleanup call can execute finalizers.
  Use the current authoritative eligible indexes including later unregister and
  consumption edits. Never run discovery or issue another GC as part of this call.
  Seek the first eligible entry across the vat subject to the admission bound. A certified miss skips
  guest execution. A hit chooses its owner for the whole delivery and starts one
  cleanup job at an empty stack. Load and save that owner's exact callable and
  realm once. The first vat-wide hit supplies only admission metadata. Use an
  owner-scoped first seek for the first consumption, then strict successors in
  that owner's current overlay under ELIGORDER-NEXT-1. The private job continuation uses ELIGORDER-RESUME-1
  inside the authenticated delivery state. It never appears in a published
  checkpoint. On a hit validate and load only that cell's held companion. Atomically
  consume the cell and its companions and advance the job continuation before
  ordinary guest Call with undefined as the supplied this value and the held Value
  as the sole argument. Ordinary Call supplies the callable's own home compartment,
  closure, wrapper and strictness behavior. The callback result is ignored.
  Unregister edits affect the next seek. New registrations and liveness changes
  during the job cannot enter this input's admission set.
  A spent limit stops the job without a seek. A certified owner miss also stops it,
  even when another registry has eligible entries. A guest throw stops this cleanup
  job immediately, retaining its consumption and preceding staged guest effects.
  The throw itself contributes no syscall. Keep the selected owner, callable
  and held Value rooted for their relevant execution lifetimes, including nested calls.

- **CLEANUP69-DRAIN-1** — Drain the ordinary FIFO promise job queue after the
  complete cleanup job ends, including after a guest throw. Reactions enqueued
  by an earlier callback run after synchronous selections finish or the job
  throws. Apply the inherited promise-job drain and ordinary guest completion
  handling. Unresolved awaits and promises may remain pending. Seal only when
  execution and runnable work are empty, with no cleanup
  continuation left. Shared native limits include 1,024 queued promise jobs,
  1,024 output records and 65,536 output payload bytes in one delivery.
  Stage outputs in ordinary execution order and release them through publication.

- **CLEANUP69-FUEL-1** — Charge a separate u64 budget for each call.
  GC pays for inventory, closure, discovery, clearing and index installation.
  Cleanup pays for selection, callback execution and its promise drain. Charge all inherited guest work at the profile-68 rates, including
  ordinary Call, bytecode, syscalls and FIFO jobs. The initial
  tariff for schedule `pigiron-script-work-69` is as follows.

  | Logical event | Fuel before event |
  | --- | --- |
  | Admitted input start, including the ordinal probe and any GC ordinal edit | 1 |
  | Root, strong edge, pending mark, weak incidence, inventory, registry, or prior eligibility successor in canonical proof and discovery traversal | 1 per attempted successor, including a miss |
  | Logical membership, validation or companion metadata point probe in that traversal | 1 per attempted probe, including a miss |
  | Logical clearing, projection, mark or admitted eligibility row installation in that traversal | 1 per row change |
  | Vat-wide first seek, owner first seek or strict owner successor | 1 per attempted seek, including a miss |
  | Saved owner callback framing and load | 1 plus the framed callback width in bytes when loading |
  | Selected held companion framing and load | 1 plus the framed held width in bytes when loading |
  | Consumption and continuation advancement, including the selected cell's index edits | 1 per selected cell |
  | Cleanup-to-guest dispatch, in addition to ordinary Call | 1 per attempted callback |

  Frame charges are separate debits. Charge the framing unit before its bounded
  point probe and the full width before reading or materializing bytes. Inherit
  130 callback bytes and 131,073 held bytes as the maximum widths, both inclusive.
  Any further canonically traversed payload used by preparation is charged one
  fuel per framed byte before reading it. Metadata-only seeks and absence proof
  read no unrelated held bytes.
  During GC meter the canonical logical preparation operations, including those discharged
  from verified cached evidence, in the same order with the same debit boundaries
  in either backend. First inventory and verify the graph and companion relations,
  then compute strong and ephemeron closure in the marker's canonical successor
  order. Enumerate typed candidates and their affected incidence roles before
  admitting prior eligible cells and finishing the eligible projection. Within
  each family use canonical unsigned key order
  and the same bounded logical point and edit sequence whether backed by a
  materialized or derived index. Private I/O, retries of a deferred work quantum,
  and application of already charged edits add no fuel.
  Stop before a debit that exceeds the remaining balance, with that balance and
  consumed fuel unchanged by the failed debit. Zero total fuel therefore fails
  at input start for any valid admitted input.
  Drive internal work with bounded record and byte grants sufficient for progress.
  A deferred internal step never duplicates a logical debit. Fuel exhaustion is a
  terminal rollback for this call. Recovery with a larger budget begins a fresh call.

- **CLEANUP69-ROLLBACK-1** — Fuel or logical resource exhaustion, including
  during clearing, between finalizer invocations or in the FIFO drain, discards the
  current call's clearing, consumption, registrations, guest heap and allocator
  edits, continuation, jobs and staged outputs. Preserve earlier sealed
  inputs in the group and leave the failed input at the pending frontier.
  In particular, cleanup failure preserves the eligibility installed by a preceding GC.
  A retry uses fresh fuel and starts from the same pre-delivery view.
  If an operational interruption ends a call before sealing, discard its provisional
  work and preserve earlier sealed inputs when their state can still be authenticated.
  Report operational cancellation or timeout, storage failure and engine failure
  through the existing control and store behavior, distinct from fuel exhaustion.
  Invalidate a group whose state can no longer be trusted. Abort of an
  unpublished group restores the durable checkpoint. After ambiguous publication
  reconcile the exact attempt marker before replay or releasing output. Process
  loss before publication may repeat guest execution from the committed
  frontier. Once publication is confirmed, restore that checkpoint and recover
  the original ordered batch and stable effect identities without running the
  consumed input again. No guest effect escapes an unfinished or uncommitted
  cleanup delivery.

## Vectors

- **CLEANUP69-TUPLE-1, CLEANUP69-INPUT-1.** Cross the wire profile, manifest,
  schedule and SQLite versions independently. Reject before typed cleanup reads
  and show byte-for-byte identical format-68 state and output after the attempt.
  In a correctly provisioned lineage try zero, u64::MAX, a seven-byte payload
  and a nine-byte payload. Zero and wrong widths do not start work. A valid
  maximum limit over an empty certified range is quiescent after the first
  vat miss. Reject a nonempty GC payload. Call cleanup before any GC and verify
  that even an unreachable target causes no discovery, clearing or callback.
- **CLEANUP69-RECORDS-1.** Compare exact bytes for absent and retained tokens, aliases,
  distinct registrations, ordinals across 255 and 256 and maximum fields.
  Round-trip a cleared record with the same held location and token suffix.
  Mutate each key width, tag, marker, nonzero field, length and weak identity
  independently. Cross the two indexes, cell, collection bound and owner.
  Reject a missing companion or extra byte before selection.
  A format-68 active frame decoder rejects the cleared frame and vice versa.
  After GC publish and reopen before cleanup. Unregister a pending cell, then
  consume another. Both disappear from both scopes. Abort and check restoration.
- **CLEANUP69-POSITION-1, CLEANUP69-ATTEMPT-1.** Stage ordinary inputs and an empty
  collection in one group. Run a second GC with one transition per internal slice
  and compare with a large grant. Its ordinal is two, independent of intervening
  ordinary or cleanup inputs. Reject a crossed source even with equal revision names.
  At ordinal u64::MAX, another GC exhausts without changing either position.
  A cleanup call may still select previously eligible registrations.
- **CLEANUP69-CLEAR-1, CLEANUP69-ROLLBACK-1.** Exhaust during clearing. Verify no partial
  eligibility or weak invalidations and retry with sufficient fuel. Publish successful
  GC, reopen and compare with uninterrupted execution. No guest code ran and no output
  was staged. Unregister one eligible cell before calling cleanup. Only the remaining
  registrations can run. Drop an owner's last reference after GC. Cleanup can
  still call its finalizer. In another branch run GC again before cleanup.
  Its pending cells disappear without callbacks.
- **CLEANUP69-HISTORY-1, CLEANUP69-RECORDS-1.** Substitute a consistently reordered
  eligible triple or omit it entirely while reusing the old evidence. Neither view
  qualifies. Clear a token in a later GC while the registry remains live.
  Both eligibility keys stay unchanged and the token row disappears.
- **CLEANUP69-CLEAR-1, CLEANUP69-CALL-1, CLEANUP69-DRAIN-1.** Register a common
  unreachable target in A, B, A, A in that order. Complete GC, then call cleanup.
  The first A callback removes
  the second A registration, creates an active registration and queues a
  reaction. Its next surviving A callback throws after staging an output.
  A limit of three results in two A callback invocations, then the reaction.
  The B cell remains eligible. The new registration awaits a later input.
  Repeat with the first A callback alone exhausting the callback limit.
  No extra owner seek occurs.
- **CLEANUP69-FUEL-1, CLEANUP69-ROLLBACK-1.** Starting from a committed base,
  stage an ordinary delivery that removes the last strong target reference.
  Complete GC. Separately call cleanup. Its callback emits bytes `01` and enqueues a reaction
  that emits `02`. Exhaust at the debit for that reaction. The earlier delivery
  and GC stay sealed and neither cleanup output escapes. With the same input and
  larger budget, verify identical successful fuel and ordered outputs on
  native memory and SQLite across warm, cold and sliced preparation.
  Kill the process before publication and replay the ordered suffix from the
  base. The callback may repeat, with no previously released output. Publish
  the replay, lose its acknowledgement, and reopen. Reconcile the committed
  attempt and recover exactly `01`, `02` with the original stable IDs.
  Submit another cleanup and verify the previously consumed cell cannot emit
  again. Verify that profile 69 rejects destructive maintenance without changing
  selections, fuel, logical state or committed output.
  Run the paired swept and unswept [fuel checks](heap-reclamation.md#vectors)
  only on a successor that admits both operations.

## Decisions

The [consumer delivery decision](../decisions/finalization-delivery.md) governs
waking the vat. The [native development cleanup boundary](../decisions/finalization-native-cleanup-boundary.md)
records the provisional tuple, input representations, lifetimes, limits and tariff.

## Open questions

The [native workspace qualification](../registries/native-ephemeron-workspace.md)
covers the current adapters and the shared sequence of logical debits.
Alternative physical layouts and proof workspaces remain open under the
[indexed discovery contract](finalization-indexed-discovery.md).
Format 68 to 69 conversion requires a separate contract.
The [future accounting decision](../decisions/reclamation-gc-accounting.md)
does not change the profile 69 schedule.
