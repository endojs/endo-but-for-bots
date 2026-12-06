# M3 review and change impact

The original planning inventory used `e345b18dbfaa8e780fe7bfd1fdfbb3db5b6c4541`.
Only the [accounting](../nodes/native-delivery-accounting.md),
[delivery](../nodes/native-delivery.md) and [publication](../nodes/native-publication.md)
nodes state M3 behavior.
Their [vector packet](native-delivery-vectors.md) specifies the observations.
The [matcher checkpoints](native-matcher-interruption.md) specify a relative debit bound
for repeated work inside one native call.
The [sort diagnostic](native-sort-work.md) separates collection size, string lengths
and comparator calls.
The [S1 schedule](native-sort-s1.md) applies only to a separate opt-in delivery catalog.
The [witness handoff](../../targets/native/fixtures/native-sort-s1/README.md) records
its observation boundary and ownership.
The [reconstruction follow-up](native-reconstruction-failure.md) covers a private replay
mismatch, a displaced base, recovery read faults and a continuation spanning two awaits.
The [opt-in implementation and evidence](../../targets/native/evidence/m3/README.md)
cover the native experiment.
The retained-code qualification and production release verdicts remain open.

## Review outcome

Separate authors drafted the nodes and vectors.
Fresh reviewers then checked metering, restart and compatibility, followed by a final
read of the revised contract.
The review found no unresolved owner decision for the opt-in experiment.
Production prices, default caps and format identifiers have not been assigned.

With A already staged and B next, the expected response depends on where execution stopped.

| Event | State available to the consumer |
| --- | --- |
| B fails admission | A stays staged. B has taken no guest step. |
| B throws and the remaining jobs finish within budget | A and B stay staged. |
| B exceeds fuel or a logical quota | A stays staged. B can be retried. |
| B encounters an operational failure during execution | Reopen the durable head. |
| Replaying A fails | Discard the unpublished group and report the failure. Resume at the durable head if available. |
| The consumer aborts or publication is known to have failed | Replay the unpublished suffix. |
| Publication might have succeeded | Resolve the original attempt before proceeding. |
| Publication succeeds and sending loses an acknowledgement | Retry the same occurrence ID. |

The replay reserve protects A only while the group is live.
The store's last publication proof covers a lost response even when there were no outputs.
The consumer owns the lifetime of already published batches.
These are separate from retaining guest return values or a database of every past attempt.

## Requirement ledger

Each row names an owner, the surfaces to review below and the required observations.
A mapping assigns review responsibility without claiming that the current code passes.

| Requirement | Owner | Surfaces | Evidence needed |
| --- | --- | --- | --- |
| IH-ACC-PROFILE-1 | Meter and snapshot integrator | A, B, E | Profile vectors, incompatible restore and input rejection |
| IH-ACC-RECEIPT-1 | Meter | A, B | Fraction, reversal and overflow controls, C1 |
| IH-ACC-COPY-1 | VM native methods | A, C | Copy arithmetic, E1, C1 |
| IH-DLV-ORDER-1 | VM interpreter | B, D | Nested call, Q1, C1 |
| IH-DLV-QUIESCENCE-1 | VM interpreter | B, D, E | Q1 active and between-job probes, silent finalizers |
| IH-DLV-STAGE-1 | Endo adapter | A, D | P1, Q1, C1 capacity refusals |
| IH-DLV-ROLLBACK-1 | Endo adapter | B, C, D, E | P1 and Q1 failure, C1 recovery, bad replay control |
| IH-DLV-EFFECT-1 | VM host interface | C, D | P1, Q1, E1, zero speculative calls |
| IH-DLV-WORK-1 | Endo adapter and meter | A, B, D | C1, exact and one-short through the consumer |
| IH-DLV-IDENTITY-1 | Endo adapter | A, B, D, E | Input substitution, P1, C1 and R1 replay |
| IH-PUB-ATOMIC-1 | Snapshot and store integrator | D, E, F | P1, Q1, R1 including a deliberately torn write |
| IH-PUB-RECONCILE-1 | Snapshot and store integrator | D, E, F | R1 before and after the durable write, R2 |
| IH-PUB-OUTBOX-1 | Store and consumer adapter | C, D, E, F | R1, R2 including disposition and identity reuse |

## Surfaces and inherited controls

Paths are relative to `rust/engine` unless they begin with `../endo`.
Review both the named component and the affected rows above whenever a surface changes.

- **A. Meter and profile.** Inspect `ironhorse-meter/src/lib.rs`, its `src/releases.rs`,
  `ironhorse-vm/src/meter.rs`, `src/interp/metering.rs`, `src/interp/admission.rs` and the
  Endo adapter's `MeterBounds`.
  Raw credits in throw, await and native paths can undo temporary charges.
  Inventory every debit and credit before deriving exact interruption points.
  Preserve `ironhorse-vm/tests/meter_bounds.rs`, the cross-schedule refusal in
  `ironhorse-snapshot/tests/state_golden.rs` and the Endo control
  `ironhorse_meter_bounds::evaluation_receipts_are_per_crank_before_and_after_resume`.
- **B. Execution and jobs.** In `ironhorse-vm/src`, inspect `compartment.rs`,
  `interp.rs`, `interp/natives/promise.rs`, `interp/natives/weak.rs`, `interp/suspend.rs`,
  `interp/persist.rs` and `interp/boundary.rs`.
  The continuing-meter compartment entry already owns the execution context.
  The legacy pump drains only after a return and also runs eligible finalizers.
  Its shared boundary can admit pending jobs.
  The M3 path in `interp/delivery.rs` uses a separate promise-only drain and activation checks.
  Preserve `ironhorse-snapshot/tests/persist_gates.rs` controls
  `a_pending_await_is_now_carried` and `a_meter_aborted_crank_refuses_every_persist_verb`.
- **C. Effects.** Inspect `ironhorse-vm/src/compartment.rs`, `interp/host.rs` and
  `interp/natives/base64.rs` under the same VM source directory.
  The standalone path admits a single persistent internal binding.
  A byte-view brand check alone says nothing about detachment, current bounds or sharing.
  Preserve `ironhorse-vm/tests/host_callables.rs` cases
  `guest_throw_and_promise_jobs_share_dispatch` and
  `ignored_meter_stop_is_terminal_and_siblings_recover`.
- **D. Consumer.** Compare `../endo/src/ironhorse_delivery.rs` with the inherited
  `../endo/src/ironhorse_engine.rs` and the legacy controls in
  `../endo/tests/ironhorse_store_worker.rs` and `../endo/tests/ironhorse_meter_bounds.rs`.
  The existing worker applies a cadence, treats a throw as rewind and can flush on close.
  Preserve `cadence_policy_defers_flushes_and_schedules_collections` and
  `checkpoint_every_is_not_starved_by_throwing_cranks` on the existing entry points.
  Closing the new path without a publish request must not publish.
- **E. Checkpoint.** Review `ironhorse-snapshot/src/machine.rs` and `src/store.rs` in that
  crate, including `checkpoint_to_store_core`, `check_succession`, the verified commit,
  in-memory store and restore gates.
  An error acknowledging backing state can follow a successful store commit.
  Preserve `checkpoints_and_collections_pair_on_the_commit_token`.
  Compare the complete tuple in a single read snapshot.
- **F. SQLite.** Review `../endo/ironhorse-store-sqlite/src/lib.rs`, especially
  `commit_verified` and its writer transaction.
  Preserve `sparse_checkpoints_write_only_changes_and_retry_from_persisted_sections`.
  Use independent readers and kill points on both sides of the actual transaction.
  Neither a session cache nor a successful method return proves durable publication.

## Evidence boundary

The [grouped baseline](../../targets/native/evidence/paired/README.md#grouped-rollback)
rewinds the failed second input to 7 and requires replay of both inputs to reach 42.
Only the reference arm demonstrated B-only resubmission with ordered bytes 41 and 42.
The [hardening experiment](../../targets/native/evidence/native-hardening.md) withheld
publication in a test adapter on short receipt.
It did not establish consumer enforcement or preservation of a staged prefix.

The [delivery recipe](../../targets/native/recipes/native-delivery.json) now joins the
production inventory, bidirectional impact report and named test gate.
It includes the Endo adapter, its build inputs, VM and store controls.
The packet and first check submission preceded production integration.
Gate implementation and execution continued alongside implementation.
Keep the old gate's stale-input and zero-test rejection.
Take the candidate artifact, checkpoint, meter, root inventory and writer transaction through
one integration review before assigning any production identity.
Keep safe Rust and the reviewed in-process SQLite boundary.
Do not introduce a production migration as part of a fixture.

For isolated checks provide only the normative contracts, required schedule definitions,
fixture inputs and observation interface.
Exclude this ledger, previous runs and implementation sources.
Pin each packet file and its digest, record the original independent checks and verify
counterexamples before any claim of qualification.
Changing a registry or a decision alone does not update a generated unit's contract hash.
Recheck changes against the named requirements and retain complete integrated fingerprints.

## Trial order

1. Reproduce the legacy controls and obtain failing or explicitly missing observations for
   the new path.
   Derive numerical receipts independently before comparing them with runtime results.
2. Exercise the strict internal entry, including a throw followed by runnable jobs.
   Try bounded private reconstruction of the eligible prefix first.
   Measure how much state, work and elapsed time repeated failures consume.
   Keep limits configurable and record the actual values for each experiment.
3. Compare memory and SQLite on the same fixtures and run the crash and disposition arms.
   Recheck the 100 MiB native hardening pilot through this consumer after it exists.
4. Leave portable artifact admission and combined continuation coverage to M5, the complete
   collector and cleanup protocol to M6, and release and browser evidence to M7.
   Do not promote fixture-only behavior to a release claim.

## Additional M3 fault and price checks

The initial consumer process test stopped outside publication.
The independent store test interrupted the transaction with a separate caller.
Repeat both boundaries during a real consumer publication and disposition.
After all writes, pause the child on each side of the SQLite commit, observe raw rows
from another connection, kill the child and compare the recovered state.
Replay only an absent operation and check the next guest emission.
Use an explicit test build for the interruption hook.
Keep the ordinary build free of hooks.

For R1 and R2, reject writes late enough that the batch has already changed inside
the transaction and prove the complete prior tuple survives.
Suppress a successful reply before it reaches the adapter.
For the immediate successor require exactly the selected batch and proof for a
nonempty publication and absence for an empty publication or disposed batch.
A torn tuple leaves the attempt unresolved and prevents another input.
Keep subsequent-head evidence separate from that immediate successor check.

For P1, distinguish preflight rejection before any relinking or guest mutation
from a rejection that may have changed the VM.
A pure rejection leaves the previously reserved recovery work available.
Exercise property-name exhaustion on the live prefix and publish that prefix.

For E1 and C1, publish the view setup separately and run the same emitting entry
on each history with a twelve-byte backing.
Compare raw receipt differences from the empty view for 1, 2, 8 and 9 bytes.
The expected differences are 16,392, 32,776, 131,080 and 147,472 raw units.
Repeat nine bytes at another offset and verify the payload.
A funded receipt supplies the common base and the one-short threshold only.

Identify a selected batch by publication revision and validate the complete token.
A different token in the selected row cannot establish absence.
Check both the adapter and a fresh reader with the submitted request.
A surviving historical batch must agree with its proof and exact effects.
A subsequent disposition can retire a batch while leaving independent proof.
