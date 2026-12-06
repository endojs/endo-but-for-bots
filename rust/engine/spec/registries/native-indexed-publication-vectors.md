---
id: native-indexed-publication-vectors
kind: registry
target: rust
depends: [native-durable-map, native-publication]
affects: [IH-DLV-ROLLBACK-1, IH-ACC-PROFILE-1, IH-PUB-ATOMIC-1, IH-PUB-RECONCILE-1, IH-PUB-OUTBOX-1, IH-WAKE-POINT-1, IH-WAKE-ACCOUNTING-1, IH-WAKE-RELEASE-1, IH-MAP-TRACE-1, IH-MAP-FORMAT-1, IH-MAP-PUBLISH-1]
---

# Indexed publication witness vectors

Use the [indexed publication decision](../decisions/native-indexed-publication.md).
Drive the actual trusted successor consumer and SQLite adapter from separate subprocesses.
The harness owns expected marker data, phases, grants, input ordering, fault coordination, and
transition and occurrence comparisons.
Compare against the same-profile resident oracle with typed outcomes.
Declare file format, feature tuple, engine revision, limits, instrumentation, cache baseline
and expected counters before running.
Check complete old/new tuples after faults, including epoch/token, frontier, output, the
ordered digest and the affected Map rows.
Include pins in the later authority slice.
Recompute the digest from the harness's accepted receipts and inputs.
M3 associates the latest proof and pending output with the transition.
It does not keep a durable per-input receipt ledger.
Control-only reads must not enumerate unrelated pending batches.

The first slice runs CREATE, FORMAT, WAKE for Number keys, EMIT, ROLLBACK, CRASH, CONFLICT and
the bounded selected-proof portion of BACKLOG.
PRICE covers the frozen Number and byte-copy schedule used by these runs.
Run the sensitivity controls for attach, payload isolation and writes on the same path.
The authority, identity-key, GC and remaining accounting cases extend that evidence.
The successor's independent observer runs after owner close or terminated-writer recovery.
When testing staged work before publish, use owner-side committed metadata without exposing a
borrowed connection or provisional machine.
Keep M3's live WAL reader vector unchanged.

## MAP-PUB-CREATE

Create on an unused path.
Reopen twice without restamping.
Inject interruption before bootstrap commits.
Existing-only open must reject the result unless the complete zero-frontier bootstrap
committed.
Create over a valid history refuses and leaves its logical inventory unchanged.

## MAP-PUB-FORMAT

Test successor, IRON, M3T1 and M4T1 through all open modes.
Mutate each tuple component, generation stamp and required index independently.
Compare source pages and recovery files before and after refusal on clean copies.
Poison an unrelated body and a selected body separately.
The former stays untouched on wake and fails offline validation.
The latter fails the input through the store boundary.

## MAP-PUB-WAKE

At 1,024 and 1,000,000 fixed-width Number keys and, in a later slice, authorized identity
keys, probe first, middle, last and harness-chosen hits plus interior and outside misses.
Identity misses include a distinct same-shaped unregistered object.
Derive marker independently of keys, and force an endian-sensitive nonzero hit such as marker
0x12345678 -> [0x78, 0x56, 0x34, 0x12].
Miss -> [0].
A hit uses one search and at most the selected value body.
Miss uses zero value bodies.
Check zero unrelated body touches, scans, collection write attempts and writes through close.

## MAP-PUB-EMIT

Use an attached fixed subview with sentinel bytes before and after.
Mutate backing after the syscall and prove only original view bytes commit.
An invalid or forged view must not stage bytes.
Queue FIFO jobs before a guest throw and show successful quiet completion publishes the
in-order records.
Read old durable frontier and no new effect between staging and publish.

## MAP-PUB-PIN

Request one pin during the accepted hit.
Before commit, deny resolution even if the pin name is known.
After commit, reopen, recover by authorized handle and check original marker and strict
identity with an independently retained alias.
Supply wrong owner/history, an unknown handle and a same-shaped object with an equal marker.
Deny or reject substitution.
Repeat at both scales with zero Map searches and the declared fixed pin read budgets.
Dispose output and verify the handle remains live.

## MAP-PUB-ROLLBACK

A replaces one value and emits [41].
B attempts another change and emits [42] before a nested job exhausts fuel.
After private reconstruction, an authorized read can observe A's replacement and the pre-B
value, with no [42].
Use a separate branch or group to inspect this state without altering the retry oracle.
Publish the recovered prefix, then retry B with sufficient fuel from the durable frontier.
Check receipt/digest and exactly A then B, and require fixed attach/replay budgets across
scales.
Exercise explicit abort, known commit failure and close without publish on separate copies.

## MAP-PUB-B-ONLY (authority and clear extension)

Input A replaces a Map value, stages one pin and emits [41].
Input B deletes or clears, stages a different pin and emits [42] before a nested job exceeds
its fuel.
Inspect the recovered private prefix using subsequent authorized behavior, and ensure B's
effects/roots are absent.
Retry B alone, publish, and observe exactly A then B once.
Repeat explicit group abort and known failure.
Assert recovery attach counters are bounded for constant A/B work at both sizes.

## MAP-PUB-CRASH

Pause after heap and side-row staging but before COMMIT, then kill.
In a separate attempt, kill after COMMIT before acknowledgement.
Include pin rows when the authority slice is admitted.
Read coherent old or new state with an independent process under the declared observer model.
A precommit kill restores the old frontier, mappings and output.
A postcommit kill recovers the new frontier, proof and original occurrence IDs without guest
execution.
Also recover authority in its later slice.
Include a zero-output transition and reused ID with different logical input or output.
Add different pin request reuse in the authority slice.

## MAP-PUB-CONFLICT

Hold one writer lease and attempt a second writable open, including an admitted path alias if
supported.
Check the old coherent tuple after releasing or terminating the owner.
Check legacy M3 live readers through their separate observer route.
Inject a stale head/token and an ambiguous submission where the original write can still
publish.
No new work or dispatch/resolution until settlement.
Inject a deliberately split heap/outbox write, then a split pin/outbox write in the authority
slice, to prove that the independent verifier detects mixed tuples.

## MAP-PUB-BACKLOG

Publish A, then B, with A still undisposed.
Reopen and recover both in order with their original occurrence IDs.
Lost send acknowledgement repeats the same ID.
Dispose A only under checked head.
Reopen to B with original ID and no frontier rewind.
Scale older pending records while keeping the wake increment fixed and prove no backlog scan
during open or proof of the new attempt.

## MAP-PUB-EXACT-GC

Start with Map-only, active iterator-only, pin-only and dead lookalike references including
cycles.
After publishing delete, clear and replacement, reopen and perform exact clean-boundary
collection.
Compare survivor identities, weak effects and pin reachability to an independent finite edge
roster and the resident collector.
If release is admitted, release and reopen before collecting.
Stale handle never resolves even if the old slot is reused.
GC result publish/reopen must preserve counts, roots and prior output.

## MAP-PUB-PRICE

Derive accepted raw/whole receipt and byte-view debit independently from frozen schedule.
Run at exact and one-short budgets in resident/SQLite, warm/cold, replay and varied I/O
latency.
Check separate authority and outbox quota boundaries.
Keep old M3 and M4 pilot receipts as legacy controls, and vary retained inventory
independently of the same logical history.

## MAP-PUB-SENSITIVITY

Inject eager open/private restore, metadata preload, point probes spanning the collection, a
same-page unrelated body decode, a read-path index update, implicit finalization, split pin
publication and pin omitted from exact roots.
Each control must fail its mapped assertion.
Run arithmetic-only and a small ordinary write beside the million-entry Map, then a small Map
beside a million ordinary objects.

For exact GC, use the declared successor clean-boundary publication or keep the durable GC
portion open.
Record work at the declared transaction boundary rather than precommitting fixture-only state
through a legacy checkpoint.
