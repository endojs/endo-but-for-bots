---
id: finalization-native69-cleanup
kind: behaviour
target: rust
world: open
prefix: CLEANUP69
depends: [finalization-native68-cells, finalization-indexed-discovery, finalization-eligibility-order, finalization-native-reachability, ephemeron-mark, promise-jobs]
---

# Native development cleanup delivery

## Contract

The trusted consumer drives one exclusive group through the existing ordered input
interface. A cleanup input is Script-free. It carries neither a supplied registry nor
a callback, target, claimed eligibility, or bytecode artifact. The input envelope,
pending attempt and fuel accounting are host-side data.
This is the native boundary for [registry cleanup](finalization-registry.md) within
the [turn](turn.md), [metering](meter.md) and [store](store.md) contracts.

```rust
pub struct CleanupDeliveryInput {
    pub callback_limit: u64,
}

pub struct CleanupPreparationAllowance {
    pub record_operations: u64,
    pub logical_bytes: u64,
}

pub enum CleanupDeliveryProgress {
    Paused { attempt: CleanupAttempt, fuel: FuelAccounting },
    Complete(DeliveryProgress),
}
```

`run_cleanup_delivery` starts the ordered input in an exclusive group.
It receives the typed input, total fuel as u64 and a bounded preparation allowance
in record operations and logical bytes, both u64. `resume_cleanup_delivery` consumes
the opaque live `CleanupAttempt` and takes only a new preparation allowance.
Both operations return `Result<CleanupDeliveryProgress, StoreError>`.
Existing native `FuelAccounting` and `DeliveryProgress` carry the terminal outcomes.
The attempt is affine and bound to the originating group and its pending input slot.
The consumer records the typed input in its replay log and supplies it again after
loss of the live attempt.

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

- **CLEANUP69-INPUT-1** — For a consumer log that serializes typed inputs, the
  canonical cleanup payload is exactly eight unsigned big-endian bytes in the
  cleanup variant of the envelope. Reject wrong lengths during log decoding.
  The native entry accepts the typed input only. Check native tuple admission
  first and report `UnsupportedFormat` for other tuples, including format 68.
  An active delivery, another input already holding the group's next slot or
  an unreconciled publication prevents starting cleanup and returns `Conflict`.
  Then check that the callback limit is 1 through u64::MAX inclusive. Return
  `Rejected` for a zero limit. These checks precede opening the attempt,
  debiting fuel and changing the frontier.
  Only an explicit input at the next ordered slot can start cleanup.
  Neither a pending cell nor private maintenance wakes the vat.

- **CLEANUP69-POSITION-1** — Use a separate cleanup ordinal for eligibility ordering.
  At Allocation key ASCII `finalization-cleanup` store the last sealed cleanup
  ordinal as exactly eight big-endian bytes, with absence denoting no issued
  ordinal. Zero and other widths are corrupt. Tentatively issue its checked successor
  from the exact source, including earlier sealed deliveries. Overflow ends the input
  as `ResourceExhausted` with resource `finalization-cleanup-ordinal` before discovery.
  Install the ordinal only on sealing a quiescent cleanup delivery, even for a
  certified empty result or a guest throw. Every such input consumes one ordinary
  input frontier position. Other inputs issue no cleanup ordinal. Retry after discard
  uses the same ordinal, and group abort rewinds all unpublished ordinals.
  The ordinary decimal frontier retains its full width.
  New clearings take the tentative cleanup ordinal. Previously eligible cells retain
  theirs. The admission bound is the inclusive pair (tentative ordinal, u64::MAX),
  in the ordering of ELIGORDER-KEY-1.

- **CLEANUP69-ATTEMPT-1** — Bind the live attempt and its proof to the authenticated
  lineage, exact tuple, checkpoint instance, immutable pre-delivery overlay, exclusive
  group, exact ordered next input slot and input payload, with the original total budget
  and running fuel balance. The overlay includes every earlier sealed delivery.
  Carry the tentative ordinal, phase, authenticated workspaces, charged preparation
  progress and cursors in the pending attempt.
  While preparation is incomplete, refuse other inputs and publication of that group.
  With insufficient preparation allowance for the next bounded transition, return
  `Paused` with the same next transition and fuel balance. A resume may replenish
  preparation allowance only. A different group, replaced workspace, lost source
  binding or stale handle fails as `Stale` without authenticating an empty result.
  A stale handle from another attempt grants no access to that attempt. If the
  attempt loses its authenticated source, discard its private state. Abort the
  group when the earlier staged state no longer has an authenticated source.
  During preparation expose only control progress, never guest values or effects.
  The live attempt has no checkpoint codec and does not survive process loss.
  Abandoning the attempt without resuming requires aborting the group to release
  the input slot. A dropped handle alone grants no authority to reuse the slot.
  Durable private proof fragments may accelerate a retried input if freshly verified
  against its exact source, with identical logical fuel.

- **CLEANUP69-CLEAR-1** — Require the complete source-bound root, edge, incidence,
  registry and closure proofs in FINDISC-SOURCE-1, FINDISC-INDEX-1,
  FINDISC-PROJECTION-1 and FINDISC-CLEAR-1 under the [GC query contract](gc-store-queries.md).
  Use the completed closure under FINREACH-MARK-1 and consume only private
  exact-view negative claims from FINREACH-DISCOVERY-1 to prepare clearing.
  The consumer supplies no candidate identities or mark results.
  Coordinated weak invalidations and eligibility edits take
  effect in the private delivery overlay before the first selection. Prepare and
  install these edits in bounded operations behind that overlay's visibility gate.
  For a live owner with an unreachable token, clear the token and remove its
  companion without removing the registration. Unreachable owners yield no callbacks.
  A cold, resumed or precertified proof uses the same logical input and clearing order.
  A proof sealed solely on a different source, including a format-68 diagnostic
  projection, conveys no selection authority.

- **CLEANUP69-CALL-1** — Seek the first eligible entry across the vat, including
  earlier eligibility, subject to the admission bound. A certified miss skips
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
  execution and runnable work are empty, with no preparation or cleanup
  continuation left. Shared native limits include 1,024 queued promise jobs,
  1,024 output records and 65,536 output payload bytes in one delivery.
  Stage outputs in ordinary execution order and release them through publication.

- **CLEANUP69-FUEL-1** — Share one unsigned u64 budget across cleanup and promise
  work. Charge all inherited guest work at the profile-68 rates, including
  ordinary Call, bytecode, syscalls and FIFO jobs. The cleanup-specific initial
  tariff for schedule `pigiron-script-work-69` is as follows.

  | Logical event | Fuel before event |
  | --- | --- |
  | Admitted input start, including ordinal probe and eventual ordinal edit | 1 |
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
  Meter the canonical logical preparation operations, including those discharged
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
  Use independently bounded preparation allowances before backend work, applicable
  also when fuel is available. A paused quantum performs no logical debit twice.
  Guest execution and the subsequent FIFO drain run to a terminal delivery
  result under the total fuel limit. The live preparation pause interface does
  not yield on wall-clock time or between guest instructions.

- **CLEANUP69-ROLLBACK-1** — Fuel or logical resource exhaustion, including
  during clearing, between calls or in the FIFO drain, discards the current
  delivery's clearing, consumption, registrations, guest heap and allocator
  edits, continuation, jobs and staged outputs. Preserve earlier sealed
  deliveries in the group and leave the failed input at the pending frontier.
  A retry uses fresh fuel and starts from the same pre-delivery view. Report
  storage or engine failure through existing control and store behavior and
  invalidate a group whose state can no longer be trusted. Abort of an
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
  vat miss.
- **CLEANUP69-POSITION-1, CLEANUP69-ATTEMPT-1.** Stage ordinary inputs and a sealed
  empty cleanup in the same group. Start another cleanup and pause before the
  first preparation debit using no allowance for that transition.
  Resume with one transition per slice and compare with a full allowance. The
  second cleanup ordinal is two. Its ordinary frontier position includes the
  intervening ordinary inputs. Reject a crossed group or source, even with
  equal revision names. Construct an authenticated source with last cleanup
  ordinal u64::MAX and observe resource exhaustion while its full-width
  decimal frontier and ordinal remain unchanged.
- **CLEANUP69-CLEAR-1, CLEANUP69-CALL-1, CLEANUP69-DRAIN-1.** Register a common
  unreachable target in A, B, A, A in that order. The first A callback removes
  the second A registration, creates an active registration and queues a
  reaction. Its next surviving A callback throws after staging an output.
  A limit of three results in two A callback invocations, then the reaction.
  The B cell remains eligible. The new registration awaits a later input.
  Repeat with the first A callback alone exhausting the callback limit.
  No extra owner seek occurs.
- **CLEANUP69-FUEL-1, CLEANUP69-ROLLBACK-1.** Starting from a committed base,
  stage an ordinary delivery that removes the last strong target reference.
  Schedule cleanup. Its callback emits bytes `01` and enqueues a reaction
  that emits `02`. Exhaust at the debit for that reaction. The first delivery
  stays sealed and neither cleanup output escapes. With the same input and
  larger budget, verify identical successful fuel and ordered outputs on
  native memory and SQLite across warm, cold and sliced preparation.
  Kill the process before publication and replay the ordered suffix from the
  base. The callback may repeat, with no previously released output. Publish
  the replay, lose its acknowledgement, and reopen. Reconcile the committed
  attempt and recover exactly `01`, `02` with the original stable IDs.
  Submit another cleanup and verify the previously consumed cell cannot emit
  again. Vary physical sweep timing or omit sweep entirely and obtain the same
  selections, fuel, logical state and committed output.

## Decisions

The [consumer delivery decision](../decisions/finalization-delivery.md) governs
waking the vat. The [native development cleanup boundary](../decisions/finalization-native-cleanup-boundary.md)
records the provisional tuple, input representation, attempt lifetime, limits and tariff.

## Open questions

The [indexed discovery contract](finalization-indexed-discovery.md) leaves the
cleared-cell encoding, authoritative index layout and adapter-specific proof workspace
open. Format 69 activation depends on those units and on a canonical primitive
transcript for their preparation and installation, so both adapters debit the
tariff at the same boundaries. Format 68 to 69 conversion requires a separate
contract.
