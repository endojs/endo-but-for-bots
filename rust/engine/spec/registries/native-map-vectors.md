---
id: native-map-vectors
kind: registry
target: rust
depends: [native-selective-wake, native-durable-map]
affects: [IH-WAKE-FIXTURE-1, IH-WAKE-POINT-1, IH-WAKE-ACCOUNTING-1, IH-WAKE-QUIET-1, IH-WAKE-RELEASE-1, IH-MAP-KEY-1, IH-MAP-EDIT-1, IH-MAP-ITER-1, IH-MAP-PUBLISH-1, IH-MAP-TRACE-1, IH-MAP-FORMAT-1]
---

# Native wake and Map vectors

Use a reviewed artifact, collector, meter, storage and SQLite tuple.
Use one independent oracle for marker values, guest traces, logical graph state,
receipts and authoritative durable observations.
Give the independent check writer the normative nodes, vectors and harness interface.
Commit each seed in a separate process outside measurement.
Clone complete closed seeds into disposable stores for independent probes and fault arms.
A warm filesystem cache is permitted and measured.

## W1 — Point isolation and committed identity

- Seed numbered keys with interior gaps at both scales. Choose markers independently
  of all keys and values in a separate oracle table. The guest receives only the input
  key and its authorized entry point.
  Run fresh processes for the first, middle, last and harness-selected hits, an interior
  gap and an outside miss. Check the size on a separate run.
  Positive markers appear only in their selected object records. Plant unrelated
  payload trap records with the same shape in the physical neighborhood and confirm
  the codec/backend sensitivity controls detect attempted inspection or expansion.
- Observe private staged four-byte little-endian marker or one-byte miss output and zero
  consumer dispatch. Use the real successor delivery consumer's open and rewind paths.
  Confirm zero dirty attempts and persistent writes to all collection record classes.
  Drain jobs and publish the delivery using the native delivery boundary.
  After authoritative commit verify the same exact outbound bytes and occurrence ID.
  Observe the marker output again on a distinct lost-ack arm by reconciling before dispatch.
- Run the same matrix with distinct same-shaped object keys. Use a separately authorized
  root for each positive arm. An unrelated fresh object with identical properties needs
  no storage identity registration to miss. Count the authorized key's body separately
  if needed. Its properties need not be read. Use throwing conversion hooks as controls.
- Repeat a hit while saving the selected object in an ordinary guest global.
  Verify the old committed state before publication and after an abort.
  On the successful arm, close after publication and reopen cold.
  Read the object from the guest global and compare it to an independently rooted alias.
  Read the marker without another Map search and account for this in a distinct trace.

## W2 — Access and allocation witnesses

Use the four-times-one-plus-logarithm ceiling
`4 × (1 + ceil(log2(N + 1)))` at 4 KiB pages.
Its provisional allowance is one primary and up to three auxiliary visits per modeled
level, from the root to selection.
Charge each acquisition the larger of a full page and expansion for the visit.
Before runs, freeze per-layer trace fields, entry/root/output and independent guest identity follow-up
budgets, page/byte equivalence and edit/iteration/clear limits at both scales.
Retain raw run records for each first, middle, last, random, gap and outside case.
Record actual per-layer work and count cache-served acquisitions and repeated examination
of held bytes within their layer.
Avoid counting the same cross-layer event twice within one layer.
Use a trace keyed by run, layer, phase, operation, purpose and touched row or page.
The expected counts are one logical Map search even for a key missing before a seek,
one selected entry value reference at most on a hit, zero on a miss, access to at most
the selected marker body with its acquisition and decode counted separately, zero
unrelated payloads, zero full scans and zero collection staging or writes.
Attribute authorized identity-key root access separately and charge opaque physical
page carriage in full without counting untouched payload bytes as a logical decode.
Track row and byte traffic, B-tree comparisons, cursor advances, VDBE retained-row reads,
pager, mapped and copied bytes, WAL/index/recovery processing, last-close checkpoints,
and any unclassified work.
Prove independence or include collection-dependent work in the budget.
Record per-class limits and observations for entry point, root, selected body, output
and publication metadata, including repetition.
Report directory and scratch allocation, metadata examined, dirty and free rows inspected,
peak RSS, monotonic timing from open through close and phase timings.
Allocate comparable instrumentation independently of guest fuel.

Controls must report the expected failure even if the guest result is correct.

| Substitution | Required trace failure |
| --- | --- |
| Decode a stock COLL blob or use one compressed scan | Expanded bytes or full-scan proof |
| Preload indexed rows during open or during deferred work | Scan and collection budget |
| Scan selected sections at publication with a digest-suppressed write | Full scan despite zero writes |
| Perform repeated bounded point probes over all keys | Aggregate search and full-scan tracking |
| Decode a co-resident slot page of ordinary payloads | Unrelated body count, even with one row and one page call |
| Process retained rows or WAL data without a new pager acquisition | Layer trace counts actual bytes and work |
| Allocate a full arena directory, walk free rows or scan dirty bits | Idle heap metadata or allocation dependence |

At each scale run arithmetic-only and small unrelated writes while the Map is idle.
Keep the bytecode, roots and small edit constant as the Map grows.
Repeat a small Map probe and the ordinary histories beside a large ordinary object
population at equal logical input and dirty work.
Compare the same short bounded histories with simple and staged publication.
Track failed staging, accepted receipts, published writes and retained bytes separately.
Assert unchanged intrinsic identity and separately report intrinsic and ordinary
reads and writes, including dirtied records that never reach SQLite.
Hold this portion to scale-independent fixed bounds supplied before each run.
Independently inflate free-list and dirty-directory capacity while keeping live
population and dirty rows fixed. Observe open, code and property-chain reads,
replay, and checkpoint selection, extraction, encoding, and dirty iteration.
Require the same bounds through recovery and close, or independently prove that
a classified item is unrelated to collection or idle heap size.

## E1 — Equality and incremental edits

At both scales replace a value, insert, delete and delete/reinsert with a saved
cursor. Compare the change set, sizes, surviving identities, ordinal sequence and
bounded row and byte work with uninterrupted execution and a fresh reopen.
Vary histories so the same key has a stale version beneath a staged delete or clear.
Test an undefined value next to an absent key. For each case assert get, has and size
as applicable before and after publish. Store and retrieve through NaN, signed zero,
equal strings of independent construction, distinct primitive types, equal BigInts,
object aliases and equal-description distinct symbols. Verify an iterated zero key
is positive zero. Force collisions if the implementation hashes and inject selected
row corruption and stale epoch. False misses and returning a collision peer fail.
Run pristine and retired-heavy stores with equal visible histories and exact and
one-short allowances, including busy prefix replay, repeated clears, an edit and
an ordinal successor. Require equal accepted charges and bounded per-operation
metadata, row and byte counts across both scales and backend/cache arms.
Compare physical cleanup only when independently supported. Count its work and
replay separately from accepted guest work.
Repeat W1 and W2 after integrating traversal and edits.

Use dense and custom iterable constructors, subclass/overridden adder and abrupt
entry access, groupBy, getOrInsert and getOrInsertComputed, normal set/delete/clear
and size. Check return values, brands, aliases, live callback mutation, abrupt
completion and the retained computed-upsert overwrite after reentrant insertion.
For harden, petrify and Object.freeze, check wrapper descriptors, ordinary
descendant behavior and independent entry object mutability/identity before and
after reopen. Harden and Object.freeze preserve collection mutability, while
petrify rejects each entry mutator and upsert without staging changes or calling
a computed callback. For petrify verify authorized reopening and normal lookup,
size and iteration.

## I1 — Iterators, callback reentrancy and clear

For `[a=1,b=2,c=3]`, retain an entries iterator after yielding `a`. Replace `c`
with 30, delete `b`, delete/reinsert `a` with 10 and reinsert `b` with 20.
Expected subsequent yields are `[c,30],[a,10],[b,20]` then done.
Vary the position of a fresh process cut independently of mutations and cursor steps.
Run keys and values fixtures with selected reference identities, undefined entries,
two aliases of a cursor, and two independently created cursors.
Save each result and entry pair across later steps, with values retained by explicit
guest references, then verify exact prior contents and distinct result identity,
including separately returned done results. Check Map/iterator brand, alias,
prototype and descriptors. The inherited cached-result mutation fails this arm.

Exercise these clear cases with the successor memory oracle and on disk.
Cut before clear, after clear and before insertion, after insertion before next,
and after observed exhaustion. Keep the inherited clear-retirement control
on the schema 38 path.

1. Create a cursor and never call next. Clear and insert y. Next yields y.
2. Yield the original last live entry. Clear and insert y before the next call.
   Next yields y. Repeat with clear on an empty Map and a reused pre-clear key.
3. Observe done, clear, and insert y. Next remains done.

Exercise native iterator disposal and helper return where it closes a source.
Check the applicable iterator protocol independently, including whether the cursor
continues when it has no effective return, and inspect the source edge in both outcomes.
Compare a long deleted gap and suffix with a short gap and suffix and identical logical
successors. Bound successor work and require the same deterministic receipts.
Test logical clear at both scales including exact budget and one credit short using the
selected schedule. Audit dependency on live size and attribute old-range rows and bytes
to retained storage, independent from foreground work.
Run clear, then immediate insertion and point lookup across retired ranges.
Run ownership isolation with two Maps and overlapping keys and ordinals.

In forEach on `[a=1,b=2]`, clear on the first outer callback, insert `a=10,c=30`,
then invoke a nested forEach. Outer trace is `a=1,a=10,c=30`. Nested trace is
`a=10,c=30`. Check exact callback thisArg and value, key, Map arguments.
Make guest get and Symbol.iterator overrides throw if called. Confirm callback throws
propagate the same sentinel and stop the traversal. Check constructor iterator closing
on abrupt entry access against ES2025. Exercise methods on invalid receivers and
unchanged semantics of supported Set paths where code is shared.

## P1 — Staging and checked publication

Keep independent committed observations of the head, heap, Map and order rows,
index epoch, next ordinal, M3 logical digest and publication proof, consumer data and ordered
outbox bytes and IDs. Check individual accepted receipts via independent private
observations and require the digest to bind those logical inputs without enlarging
durable receipt retention.
Stage A's replacement privately, then B deletes or clears an entry, advances a
cursor, stages an output and exhausts real fuel.
Independently trace the A/B private edits, cursor and emissions before failure.
Verify internally replayed A has the original receipt/effects and compare ordinals,
Map/order rows, emissions and durable digest with an uninterrupted funded arm.
Require rollback to the successful A boundary and B-only externally submitted retry.
Check old state and zero dispatch until the group commits. Match a funded no-failure arm.
Run explicit abort and close of an unpublished group. Test exact and one-short budgets
with cache and backend changes for the admitted logical schedule.

Inject transactional read and write faults, a fault after Map rows change and before
manifest publication, a stale epoch/token, writer exclusion, a process kill immediately
before commit and a kill immediately after commit. Independently observe exact old
or complete new tuple. A lost acknowledgement recovers the actual transition,
logical digest and outputs, with no re-execution after confirmed commitment.
An unresolved attempt retains the original attempt identity and expected head and
blocks new execution and dispatch until authoritative resolution.
Include no-output proof, prior pending group order and output disposition checks.
Confirm that a deliberately split Map generation, frontier or outbox fails the oracle. Verify no stale dirty-clearing on
failed commit and that a subsequent authorized attempt publishes its intended deltas.

## F1 — Reachability and format

Use a graph oracle against the resident and durable exact paths at a clean committed
boundary, immediately after checkpoint, after restart, and on repeat collection.
Cover owner-only keys and values, one slot in both roles, two owners sharing aliases,
a self-referential Map, an unreachable cycle, active cursor as sole owner, exhausted
cursor, effective disposal and return absent. Compare a saved yield pair to a dropped
pair, and a global-only object before and after deleting its ordinary root. Delete and clear with physical rows
retained, then reuse an identity slot. Retired references must not mark the replacement.
Compare weak and ephemeron outcomes. Include missing-edge and retired-generation-as-live
controls. Measure logical edges, reads and body faults separately from retained rows
and storage bytes. Check no-op publication does not trace edges. Run committed effects
of staged edits; stage-only collection is deferred.

Start with the M4T1 replacement and cold-resume control on a disposable SQLite history.
Root a Map whose only entry retains an object key and an object value.
Give the old and replacement values the same shape and properties.
Keep weak observers and register the old value and its replacement with distinct primitive
held values in one registry whose callback appends the marker to a guest global string.
Drop temporary strong references, checkpoint the replacement, and reopen at a clean boundary.
The finite graph predicts that the key and current value survive and the old value dies.
Compare with the resident collector at the same boundary.
Immediately after collection, observe pending cleanup and an empty callback log through host
inspection before any guest crank can drain jobs.
Then have the consumer explicitly request notification.
Use a guest probe to check that the old weak target has cleared, each surviving weak target
is strictly identical to the corresponding current entry, and the log contains the old value's
held marker exactly once.
Keep the collection result on the disposable session for this control.
The successor's durable maintenance and retired-generation cases have separate admission.

Keep the six numeric fixture conversion checks and six session checks executable against
the paired schema 38 writer and reader at `c3475cbfc9c656295c4b435eaec533dd2cc6f82f`.
Record that revision, its build inputs and its test executable identities with the exact
test results.
Attribute each result to the source revision that executed it.
On the current writer, verify that offline conversion of a fresh ordinary store refuses
and preserves its contents.
On the current reader, use copies of authentic ordinary and converted schema 38 stores,
record the disposition for each open or conversion attempted and compare file contents
after refusal.
Run current heap publication, Map and collection checks against the current checkout.

Run ordinary IRON v38 and M3T1 readers independently. Convert only eligible ordinary
IRON v38 without Map-iterator records and prove the eligibility check offline.
Reject IRON v38 fixtures with Map-iterator records, including ambiguous completed
records, and M3T1 conversion while leaving each legacy reader available.
Test unknown layout/schema, missing point or order index, stale/missing required
derived generations, and wrong tuple independently of a stale token.
Measure source writes separately from SQLite recovery on an admitted copy. Prove
compatibility refusal before DDL/restamping or repair, both for successor and legacy
readers where the other format is unsupported. Test selected row damage separately
from untouched damage caught during offline validation. Include writer exclusion,
ordinary no-op checkpoints and portable image versioned round trips or scoped
refusal. Demonstrate retained-source rollback before activation and refusal of
unqualified downgrade after activation.
Conversion records time, peak and output space, versions, capacity, the retained source
and activation or rollback evidence. Test a compatibility tuple mismatch independently
from a stale transaction check.
