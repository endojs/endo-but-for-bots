---
id: native-map-mutation-vectors
kind: registry
target: rust
depends: [native-durable-map, native-publication]
affects: [IH-MAP-KEY-1, IH-MAP-EDIT-1, IH-MAP-ITER-1, IH-MAP-PUBLISH-1, IH-MAP-TRACE-1, IH-MAP-FORMAT-1, IH-ACC-PROFILE-1, IH-DLV-ROLLBACK-1]
---

# Mutation review vectors

Use the [mutation proposal](../decisions/native-map-mutation.md) and its provisional schedule.
Freeze the profile and limits before recording any qualified run.
Run resident and indexed SQLite at 1,024 and 1,000,000 seed rows. Include a pristine
store, one with equivalent committed state and sparse ordinals, and one with prior
clear generations retained. Prepare fixtures offline in a separate process. Bind
initializer and operation program before running. Use the trusted consumer and a
fresh independent observer after each requested process cut. Never materialize a
whole Map to assert a wake bound. Use an independent ordered-model oracle on the
selected history and a separate offline structural audit.

## Prices and counters

Use the decision draft's Map-only raw charges. The proposed literal expected contributions are
16,384 for size and iterator creation, 16,393 for get/has/delete miss, 32,797 for
replacement, 49,201 for insertion, 32,777 for delete hit, and 16,384 / 24,576 /
8,016,384 for clear at count 0 / 1,024 / 1,000,000. Next yields or done cost 16,440
except successful entries at 16,496. A three-callback completed forEach contributes
81,920 raw before ordinary callback/dispatch costs. For a sentinel thrown on the
first callback the start plus one successful step contribute 32,768 raw.

For each loaded candidate script and each route, independently enumerate generic
opcode/native/callback/emit debits plus these Map deltas. Sum accepted raw increments
through quiescence, then floor(raw / 65,536) once. Run at exactly that whole budget
and one whole credit short for nonzero whole debit. For a zero-whole script add a
separately priced guard prefix that consumes whole fuel.
Check no Map overlay, cursor progress or callback is performed after a refused
Map debit. Whole-budget delivery failure may instead occur at a later charged
boundary. Assert rollback of the whole input.
Also arrange a checked native debit crossing the whole-fuel boundary with a fixed raw prefix.
Verify the pre-debit state and the refusal in the test observer. Cover
point edit, clear, result/pair allocation and callback entry. The production raw
check compares the floored cumulative debit to whole fuel. Replay A's original
raw/whole result and compare commit digests to the funded path, never adding replay
charges to the accepted receipt. Use same logical count when comparing clear costs.

Treat these initial limits as declaration inputs. A committed point operation uses at
most one Map key seek, at most one selected row and a fixed number of checked locator
reads bounded by the admitted key/value reference fields. Count supporting wrapper and
header lookups separately. A base deletion may do two ordinal-only neighbor seeks with
one row at most each. A successor uses at most one committed lower-bound seek and one
selected committed row, plus bounded overlay interval/append and replacement lookups.
A missing or replaced base candidate never causes a retry loop. Exhaustion costs at
most the same seeks and completed next performs none. Reading a key or neighbor need
not decode a value body. Ordinary guest use of a yielded reference can separately
fault in that object's body.

Clear itself reads and writes zero Map entries. Publishing a clear stages at most
one changed owner header for that owner plus bounded current-generation edits made
after the last effective clear. A pure clear stages zero entry writes. Publish one
physical point delete or write per changed row and retain at most one header per
changed owner. A delete/reinsert can contribute one deletion and one insertion.
Proposed per-call logical payload bounds are 512 encoded bytes of selected Map
records and 256 encoded bytes for changed Map rows plus header. Apply the distinct
group call, overlay-memory, transaction and retained-history limits. Freeze aggregate
counts and report header-only, empty and failure phases separately.

Use the scoped warm/cold physical targets under `fixed.entry` in
`targets/native/map/budgets.json` as provisional entry-work gates at both sizes.
Record path seeks, SQL VM steps/fullscan, rows, logical bytes and distinct 4 KiB
physical touches. Separate traversal/entry, selected body, cursor, root/authority,
control and WAL metrics. Freeze WAL, close and replay thresholds before claiming a
process proof and report unavailable counters as gaps. Run inventory inspection and
full-consistency scans offline.

## E2. Point masks and monotonically increasing order

Hold an entries cursor after yielding a=1 from a=1,b=2,c=3. Replace c with 30;
delete b; delete a; reinsert a=10 and b=20. During every stage assert size/get/has
from the real guest path. Next yields [c,30],[a,10],[b,20],done. Preserve prior result
and pair identity and contents. Check committed order against the independent expected
ordinals 2,3,4 if starting ordinals are 0,1,2. Test separate deliveries, all in one
input, and A/B in a group. Cut before mutation, between publication and reopen, and
with a cursor active halfway through.
Use distinct NaN bit fixtures, -0/+0, Integer/Number equality and undefined value controls.
Present undefined and absent compare equal through get and unequal through has.
Keys exposes positive zero. Run the M4P1 object-alias reference control on its historical route.
A later M4P2 identity arm checks equal aliases and a fresh unregistered same-shaped
identity. Enforce that arm’s declared bound and zero unrelated body reads.

At the source seam independently derive the next result by sorting and filtering
logical rows after each edit.
For mask arithmetic use base order [2,9,50,70,99] and committed next ordinal 120.
Delete 9 then 50 (and reverse order). Exact coalesced query mask [3,70).
Queries q=3,8,9,10,49,50,51,69,70 all produce 70. Add deletion of 70 for mask
[3,99), then delete 99 for mask [3,120). Append at 120, remove it, append at 121.
A query q=3 now returns 121 from the staged append tree. Delete 2 in a separate
arm for a zero-start prefix. Check a deletion joining an existing left and right
interval and fully masking the base. Cover replacement then deletion, deletion then
reinsertion, deletion of a staged append, and clear after each case.
Try q=0, the maximum legal last ordinal, terminal and overflow requests.
Include a damaged touched neighbor and a damaged selected row.
Reject returned records with mismatched scope, order metadata or canonical key.
Long-gap process fixture uses one sparse committed range and one long locally masked
run within the group limit. Hold the same q and logical successor while widening
physical gaps, retaining old generations or warming the cache. Require unchanged
successor counts and raw receipt. An implementation doing k+1 SQL seeks for k deletions
fails even with an inventory cap.

## I2. Live cursors, callbacks and integrity

Use two Maps, overlapping keys and ordinals, two independent cursors and a cursor
alias. Test never-stepped before clear, yielded old last before clear, observed
done before clear, empty clear and immediate clear/reinsert of same key. Reopen
after each cut before/after clear, insert or observed exhaustion. Active cursors
yield the new entry even if the Map briefly had size zero. Done cursors remain
done. Each next produces a fresh result and each entries yield a fresh pair.
Store result/pair and ordinary iterator properties across later steps and check identity
and content after reopen. Include inherited M4P1 retirement/cached-result controls.
Freeze and harden a wrapper, then update its entries and check a separately
retained payload remains mutable. Petrify rejects set, delete and clear before
deltas, including an empty clear. Reopen and check that reads still work. Check
that an indexed upsert request fails before lookup or callback in the reduced slice,
and retain the ordinary petrified upsert control.
Check Map/iterator brands, default iterator alias and absent return. Distinguish
helper return where it closes its own state from effective close of a native source.

Run forEach over a=1,b=2, clear on the first callback and insert a=10,c=30, then
invoke nested forEach. Outer trace a=1,a=10,c=30. Inner a=10,c=30. Observe actual
thisArg, value/key/Map triple and undefined return. Guest overrides of get and
Symbol.iterator throw if called. Validate noncallable callback rejection before any
successor and confirm that repeatedly appending from callbacks is cut off by fuel.
In a separate branch throw a sentinel in the first callback.
Confirm identical exception and absence of later calls.

## P2. Private reconstruction, commit fence and authority

Run the point-edit rollback arm first with replacement, delete/reinsert or clear,
then repeat after persistent cursors enter the profile. A stages replacement, advances
one iterator in the cursor arm, emits [41], and stages a single typed pin if admitted.
B clears or deletes/reinserts, advances the iterator in the cursor arm, emits [42] and
optionally stages a second pin, then fails in a nested job with real one-short fuel.
Inspect B's private effects before failure through test observations at the trusted boundary.
Observe A's state with the pre-B cursor after private replay. The independent durable observer sees old state until publish. Commit
A prefix, retry only B with sufficient fuel, check the actual frontier, exact outbox
order and occurrence IDs against a funded arm with the same publication grouping.
Compare logically identical transcripts across separately published groups through the
ordered raw input oracle, accounting for expected token differences. Add explicit abort
and close, fault after row staging before manifest, expected-head conflict, precommit
process kill, postcommit kill/lost acknowledgement, and ambiguous writer settlement.
Match coherent head/rows/heap/frontier/receipt proof/outbox/pin tuple. Terminal commit
proof and outbox recovery do not reexecute. No emission dispatch or pin resolution
while unknown. In the authority arm, only an authorized handle resolves, precommit
resolution fails, scope/isolation are checked, identity matches independently retained
alias, resolution performs zero Map queries, and disposing bytes keeps the pin live.
Use a separate pin-only graph with no alias. Until the authority arm runs successfully,
the edit slice may claim committed output only.

## G2. Exact committed liveness and compatibility

In the Number slice use an independent finite graph with owner-only reference values,
a self-cycle, a shared alias also in a second Map, a deleted row and a retained clear
generation. Add an owner-only reference key and deleted key/value pair in the separately
qualified identity arm.
Retain one genuine active iterator as its source's sole root, an exhausted iterator,
a saved yield pair, a weak observer and an unreachable strongly connected component.
Include a separate authorized pin-only object when available. Publish edits, reopen
at the clean boundary and collect a disposable copy through the existing exact
collector. Compare exact surviving
identities, weak/ephemeron outcomes, and active-current key/value edges against the
resident collector and the graph oracle. Reuse a reclaimed slot once in the collected machine, with
stale rows physically retained, and prove it gains no retired edge. In the authority
arm also prove no stale handle can acquire the reused slot.
In separate controls omit one visible value edge or include an old generation edge;
each must break the independent expected set. Check no-op publish traces zero Map edges.
If maintenance is separately admitted, commit, reopen and repeat collection. Cut before
and after maintenance commit, compare weak and free state, verify unchanged input frontier
and occurrence IDs, and exercise one-over free-stack and transaction caps. Check a clean
reopen after refusing maintenance.
Separate retained rows/bytes, explicit GC edge visits and object body faults.

Prove M4P1, M4T1, IRON and M3T1 legacy readers still work. Candidate refuses their
unadmitted tuples and each legacy entry refuses the candidate before persistent changes.
Exercise wrong profile and scope, wrong index SQL and generation fence, absent or
substituted tables, stale expected head, writer conflict, selected malformed rows,
and offline-only untouched corruption. Record identical pre/post file hash for clean
refusals and supported recovery side effects on admitted disposable copies. Check
owner namespace overflow, generation overflow, no overwrite on create, and mutator call limit then
one over using empty clear calls to isolate the call cap. Exercise aggregate changed
row/byte and retained-history caps independently, including repeated clears with
intermediate staged rows. Compare each refusal against the previous head.
Later equality expansion, generic constructors,
computed upsert, chunk-backed values and active legacy cursor conversion have separate
gates and cannot be inferred from these observations.
