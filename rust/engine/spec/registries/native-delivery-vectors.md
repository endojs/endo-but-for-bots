# Native delivery and publication vectors

The expected values and fault boundaries define the M3 delivery and publication checks.
See the [delivery](../nodes/native-delivery.md) and [publication](../nodes/native-publication.md)
requirements for the contract.

## Harness and oracle

Use one trusted serial consumer per history.
Run memory and SQLite with the same inputs.
Use fresh processes and an independent SQLite reader for durable observations and process kills.
In memory, use equivalent transaction fault boundaries and a fresh interpreter over the same
surviving store for reopen observations.
Run each destructive arm on its own copy of the seed.
A reader observes a single consistent snapshot at each observation point.
Take a new snapshot after the writer crosses a commit boundary.
Guest probes must not submit additional inputs to the history under inspection.
Use an isolated copy or non-mutating instrumentation for those probes.

Record revision, features, code and admission identity, meter and cost units, effective
limits, artifact and store compatibility identities, harness digest, per-input receipt
and raw work, and a trace of phase boundaries and store faults.
Run on a reviewed tuple with a trusted preverified fixture and pinned expected costs.
Use the [trial accounting rules](../nodes/native-delivery-accounting.md).
Record the exact schedule definition, wire encoding, limits and formats before each run.
The numbers below name fixture values and relative frontier counts.
For heads and IDs, compare equality, inequality and order where specified.
Read these values from the actual store and transport trace, independently of the engine's
delivery or publication status.
The oracle must derive expected state, input positions, effects and receipts from fixture
inputs and the selected schedule.
A second uninterrupted engine arm checks agreement with the oracle.

Capture the following in each observation.

- Guest scalar, any auxiliary fixture fields, and the execution state relevant to the
  vector, including the active and runnable flags and pending await.
- Accepted input ordinals, durable frontier, publication identity and transaction data.
- Every undisposed effect group in commit order, and each group's effect order, tag,
  exact bytes and durable occurrence identity.
- The consumer's transmission trace including failed or unacknowledged sends, and the
  deduplicating receiver's accepted trace.
- Guest budget and replay/retention work as separate measurements.

The symbolic durable tuple is `(head, state, frontier, groups, transaction)`.
`frontier` counts committed inputs, including the seed.
Track the next ordinal independently so a failed attempt, retry, or duplicate acknowledgement
cannot invisibly consume an extra input.
`groups` below lists undisposed, durably discoverable groups.
The consumer owns external dispatch and receiver-side deduplication.
The engine boundary only stages records during guest execution.

## P1 — Successful prefix, B-only retry and commit

Covers `IH-DLV-STAGE-1`, `IH-DLV-ROLLBACK-1`, `IH-DLV-EFFECT-1`,
`IH-DLV-IDENTITY-1` and `IH-PUB-ATOMIC-1`.

1. Publish setup at ordinal 1 with `n = 7`, no runnable jobs and no effects.
   An independent reader sees `(H0, {n: 7}, 1, [], T0)`.
2. Stage A at ordinal 2.
   It sets `n = 41` and emits byte `[41]` with fixed unsigned 32-bit operation tag 7.
   Observe private `n = 41`, accepted ordinals `[2]`, and one staged record `[41]`.
   The reader still sees the seed tuple and the transmission trace is empty.
3. Attempt B at ordinal 3.
   It increments `n`, emits `[n]` and then finishes a finite costly suffix.
   Choose an actual budget that runs out after the write and emission, during the suffix.
   A synthetic halt is only a sensitivity control.
   Use a private probe to confirm the failed attempt reached `n = 42` and staged `[42]`.
   After refusal the private state is exactly A's boundary, with `n = 41`, accepted
   ordinals `[2]`, next ordinal 3, staged `[41]`, and no active or runnable work.
   The durable tuple and empty transmission trace are unchanged.
4. Resubmit B alone at ordinal 3 with enough allowance.
   Observe private `n = 42`, accepted ordinals `[2, 3]` and staged `[[41], [42]]`.
   Verify zero externally resubmitted A inputs and exactly one surviving A record.
   A mechanism that reconstructs A internally may execute A privately under its stable
   original identity and allowance.
   Record every such execution and verify its receipts and effects.
5. Publish with compare head `H0`, publication identity `P1` and transaction data
   `T1` whose test value differs from `T0`.
   After success and after reopening, require
   `(H1, {n: 42}, 3, [G1], T1)` with `H1 != H0`, and
   `G1 = [(O1, 7, [41]), (O2, 7, [42])]` where `O1 != O2`.
   Record the association of `P1` with this result.
   The transmission trace remains empty until the consumer dispatches.
   Check the same tuple in the uninterrupted arm in which A and B succeed on first
   attempt, comparing identity relationships within each isolated history.
6. In a separate arm abort the unpublished group after step 4 and reopen.
   Require the exact seed tuple, no surviving staged records, and next ordinal 2.
   A fresh group resubmits A then B.
   Repeat by closing the session without requesting publication.
7. After staging A, reject an input with an unavailable entry and separately one with an
   unauthorized synchronous host callback.
   Require no guest instruction, host invocation or new record and allow publication of A.
   Bind the seed frontier to a source cursor, change the external queue's current ordering,
   and recover using the saved association.
   Reopening must select the original next input, never a different item at that offset.

## Q1 — Throw, nested FIFO drain and sleeping await

Covers `IH-DLV-ORDER-1`, `IH-DLV-QUIESCENCE-1`, `IH-DLV-STAGE-1`,
`IH-DLV-EFFECT-1` and `IH-DLV-ROLLBACK-1`.

Seed `n = 7`, empty guest trace and no await.
Use a strict fixture that follows this sequence.

1. The top-level script writes `n = 10`, suspends an async function on a pending guest
   Promise and stores authorized access to resolve that Promise in a later input.
   It enqueues reaction jobs J1 then J2, then throws a sentinel.
2. J1 checks `n = 10`, appends 1 to the trace, emits `[10]`, and enqueues J3.
   J2 checks the trace is `[1]`, appends 2, emits `[20]` and throws its own sentinel.
   J3 checks the trace is `[1, 2]`, appends 3, writes `n = 30` and emits `[30]`.
   Use handled rejected Promises in the fixture so reactions and their exceptions can be
   checked without relying on any host unhandled-rejection policy.
3. Probe while the script is active with an empty runnable queue, between jobs with an
   empty stack and runnable work, and inside the final job with an empty queue.
   At each point the publication eligibility probe rejects the private state.
   Durable state remains the seed.
   Use an observation or fault probe inside serial execution for these conditions.
4. At quiescence require an inactive interpreter, zero runnable jobs, the same unresolved
   await, `n = 30`, trace `[1, 2, 3]` and exactly three staged records
   `[[10], [20], [30]]` in order.
   The top-level and job exceptions contribute zero effect records.
   Run a separate return-value control that evaluates to a byte view without an explicit
   emit and contributes zero records.
5. Publish ordinal 2 and reopen.
   The same state and ordered group are visible at frontier 2.
   A separately authorized ordinal 3 resolves the Promise, appends 4 and emits `[40]`.
   Verify this occurs once, only after that input, with trace `[1, 2, 3, 4]` and the
   new record in a later group after publishing ordinal 3.
   Compare uninterrupted and reopened arms.
6. For a failed ordinal 2, place the credit failure inside J3 after its private write and
   emit, before job completion.
   Use real metered work in the suffix.
   Include guest catch and finally handlers and require neither marker nor fallback record
   when the host aborts execution.
   Confirm the failure classification is fuel exhaustion, and all script and job
   changes, including the newly created await, are absent after rollback.
   The seed remains authoritative, ordinal 2 remains next, and a fully funded retry
   produces exactly the successful history.
   In a separate explicit abort arm discard the entire successful private input at step 4
   and verify the same seed observations after reopen.

Where seeded eligibility is available, place an ordinary input between logical GC and the
separately submitted notification input.
Require that the ordinary input and its Promise drain preserve eligibility, leave the callback
count at zero and stage zero cleanup effects.
Publish and reopen before notification and verify the same pending eligibility and callback
count.
Logical GC and callback delivery remain separate inputs for later qualification.

In a nested-call control the input writes 10 and calls a second guest function.
That function reads 10, writes 11 and calls back into the first environment.
The callback reads 11 and emits it before either caller returns.
Run across two compartments where admitted and check each function's home binding.
Repeat with insufficient shared fuel inside the callback and require full input rollback.

## E1 — Exact view bytes and invalid input

Covers `IH-DLV-EFFECT-1`, `IH-DLV-ROLLBACK-1` and `IH-ACC-COPY-1`.

Use operation tag 7 and backing bytes `[99, 41, 42, 98]` and emit the attached non-shared Uint8Array
subview at offset 1, length 2.
Mutate the backing via an alias to `[99, 51, 52, 98]` before completion, then emit the
same subview again.
Require synchronous `undefined` from both successful calls.
Require records `[[41, 42], [51, 52]]` both staged and after reopen, distinct occurrence
IDs, zero transmission before dispatch and durable guest bytes `[99, 51, 52, 98]` on
publication.
Substitute an invalid view, such as a plain object masquerading as a view.
Require a guest TypeError which the fixture catches and records in guest state.
The attempted emit contributes zero bytes, zero records and zero transport calls.
Repeat with zero and two arguments, a Proxy around a valid view, and detached, shared
or out-of-bounds views where constructible.
Count getter, conversion and Proxy trap calls and require zero.
A valid zero-length view emits one record with an empty payload.
For a resizable buffer where admitted, shrink a previously valid fixed-length view out of
bounds and require TypeError, then regrow and check the current valid range.
Emit identical tag and bytes twice and require distinct occurrence identities.

## C1 — Shared credits and independent work limits

Covers `IH-DLV-ORDER-1`, `IH-DLV-ROLLBACK-1`, `IH-DLV-WORK-1`,
`IH-DLV-IDENTITY-1` and `IH-ACC-RECEIPT-1`.

Derive raw 16.16 charges independently from the selected schedule for each execution phase.
Choose a script and nested jobs with fractional costs that cross a whole-credit boundary
when added together.
Use the sum of the raw phases and floor once to compute the expected whole receipt.
Freeze expected raw costs and progress markers before running the fixture.
At the exact whole budget require the successful P1 and Q1 observations.
One whole credit short, require independent observations of the attempted writes and
emissions followed by rollback and zero newly accepted input ordinals.
In Q1 require the one-short attempt to reach the nested job, so that resetting the budget
at a job boundary would change the verdict.
Compare funded charges and remaining allowance in uninterrupted, prefix recovery, and cold and
warm reopen arms.
Repeat for Q1's later reply and the nested-call control.
Use both exact and one-short budgets for each positive receipt.
Compare an early periodic refusal with a separate tail case where only the final check
sees the overrun.
Apply the arithmetic and identity vectors in the accounting node.
In a separate restore matrix distinguish a fresh store, corrupt metadata, a valid legacy
store and a permitted trial store.
Reject incompatible identities without modifying the store.
Read the legacy store again through its original reader.
Inject storage latency and compare guest charges and results.
Inject deterministic quota refusal after a private write and emit.
Require rollback to the successful prefix and zero guest catch markers, as for fuel.
In separate arms inject host timeout during execution, host cancellation during execution
where supported, engine failure and known store failure.
Require the entire unpublished group to be discarded and the exact durable seed to remain
authoritative, with zero guest catch markers.
Record each failure cause separately.

Vary prefix size and cost independently, including an inexpensive A, an expensive A and
repeated failures of B.
Any privately replayed A retains its stable input identity and original allowance.
Check its receipt and ordered effect bytes against the independent oracle.
Perturb a replay receipt or output in a sensitivity arm and require detection before
publication.
Repeat with a displaced base head and verify that the prior input never runs on the new
head.
Compare a private field and a pending continuation that have no effect on A's receipt or
output to detect an incomplete restoration in the independent harness.
Report recovery execution count, raw work, elapsed time, retained journal bytes and effect
bytes separately from B's allowance.
Check equivalent private boundaries and accounting if recovery uses a mechanism without replay.

For staged input count, cumulative recovery work, journal retention and outbox retention,
isolate each applicable limit and run just below the limit, exactly at it and just above it.
Use a no-effect ordinal to vary input count, stable input data to vary journal bytes,
and copied view length to vary effect bytes independently.
Use repeated B failures to vary cumulative recovery work.
At the refusal boundary require zero newly accepted inputs and the same successful prefix,
with an explicit consumer choice to publish that prefix or abort.
Run both choices and check the resulting frontier and ordered records.
Record units and fault phase for each cap.
For replay, declare a cost unit and instrument the reserve independently of guest receipts.
If restoring A requires 100 recovery units and 99 remain, refuse B before any guest step.
With 100 available, allow one failed B and restore A.
After spending the reserve refuse a further attempt without mutating A.
Also exercise a tentative B that runs successfully but would leave the enlarged prefix
over its limit.
Require rollback using the old reservation, with A still publishable.
These are fixture units, independent of the operational default limits.

## R1 — Store failure, crash and reconciliation

Covers `IH-DLV-IDENTITY-1`, `IH-PUB-ATOMIC-1`, `IH-PUB-RECONCILE-1` and
`IH-PUB-OUTBOX-1`.

Use P1's seed, staged group and publication identity.
Read the durable tuple during the open candidate transaction where supported, then again
after a fresh process opens the store.

- **Known write failure.** Fail after at least one transactional write, before commit.
  The seed tuple remains.
  Discard the unpublished group and resubmit A and B from ordinal 2 for a fresh publication.
- **Stale compare.** Use a stale compare token against H0.
  The exact seed tuple remains.
  P1 contributes zero transactions, inputs and effects.
- **Competing writer fault.** Install a winner after staging and before P1 compares.
  Observe exactly the winner tuple `(HW, {n: 70}, 2, [GW], TW)`, where HW differs
  from H0, TW differs from T0, and GW consists of one tagged byte `[70]`.
  Reconcile P1 as absent and resume from the winner frontier.
- **Precommit death.** Kill after transactional writes and before commit.
  Reopen to the seed tuple.
  Reconcile P1 as absent from a healthy authoritative store, then resubmit A and B from
  ordinal 2 for a fresh publication.
- **Lost commit acknowledgement.** Kill after P1 commits and before acknowledgement.
  Reopen to the complete H1 tuple.
  Reconcile P1 as committed, recover G1, skip ordinals 2 and 3 and resume at ordinal 4.
  The head and group remain unique.
  Also return an error after the store commits but before the session acknowledges it.
  Require the same committed result.
- **Delayed commit.** Hold P1 before commit, lose the response and read H0 while the writer
  can still commit.
  Require an unresolved result, no new input, disposition or publication, and no dispatch
  of the attempted group.
  Let P1 commit and recover H1.
  In another arm roll it back and prove it can no longer publish before replay.
- **Unexpected later head.** Only as a writer fault, displace the head while P1 is unresolved.
  Evidence that includes P1 confirms it, while authoritative exclusion after the writer
  has stopped proves absence.
  If neither is provable, remain unresolved even when the newer head is readable.
  Try a marker for a different attempted transition and require refusal to confirm it.
- **No outputs.** From H0 publish a sole input at ordinal 2 returning a guest value without
  emitting anything.
  Lose the commit acknowledgement, reopen and confirm the attempt with frontier 2, an
  empty pending batch list and no repeated execution.
- **Unavailable reconciliation.** Lose acknowledgement and make the authoritative store
  unavailable.
  While the outcome is unresolved the consumer pauses resubmission.
  On recovery apply the absent or committed branch to the actual durable tuple.

Keep P1 stable for reconciliation of its attempt.
After a confirmed failure or absence, use a fresh publication identity for a new attempt.
The competing writer exists only in its fault arm.
The harness records the true injection point separately from what the consumer can observe.
After each completed retry or reconciliation compare the final tuple and dispatch trace
with the corresponding uninterrupted history.

As a sensitivity control, deliberately split the outbox write from the transaction for
state, frontier and consumer data.
Kill between those writes and require the independent oracle to reject the mixed tuple,
for example `(H1, {n: 42}, 3, [], T1)`.
A crash with unknown completion can expose either the exact old tuple or the complete new tuple.

## R2 — Group discovery, disposition and lost send acknowledgement

Covers `IH-DLV-IDENTITY-1`, `IH-PUB-RECONCILE-1` and `IH-PUB-OUTBOX-1`.

1. Publish P1 and record G1 and its occurrence IDs.
   Send O1 to a receiver that persists acceptance and suppress its acknowledgement.
   Kill the consumer before disposition.
   The receiver holds one accepted occurrence, O1 with byte `[41]`.
2. Reopen, reconcile P1 and recover G1 with O1 and O2 in order, with the original tag
   and bytes.
   Without disposing G1, stage C at ordinal 4.
   It increments `n` once and emits byte `[43]`.
   Publish at P2 with transaction data T2.
   Require P2 to differ from P1 and T2 to differ from T1.
   An independent reader sees `(H2, {n: 43}, 4, [G1, G2], T2)`, where
   `G2 = [(O3, 7, [43])]`, `H2 != H1`, and O3 differs from O1 and O2.
3. Reopen again.
   Recover G1 and G2 in order with their original IDs.
   Recover the originating publication identities P1 and P2 from the pending batches.
   For this harness schedule, retransmit O1, then send O2 and O3.
   The receiver's complete transmission trace is
   `[(O1, [41]), (O1, [41]), (O2, [42]), (O3, [43])]`.
   The accepted trace is `[(O1, [41]), (O2, [42]), (O3, [43])]`.
4. Record consumer disposition for G1 using the reviewed scope of disposition.
   Reopen and require G2 recoverable with its original bytes and ID, frontier 4 and
   `n = 43`.
   G1 is no longer pending for the consumer.
   After G2 disposition neither group is pending.
5. In separate arms interrupt G1 disposition before its durable transition and immediately
   afterwards.
   Require either both groups or only G2, respectively, with the same state and frontier.
   A stale update based on H1 cannot erase G2 or resurrect G1.
   After retiring both groups publish another identical payload and require a new occurrence ID.
