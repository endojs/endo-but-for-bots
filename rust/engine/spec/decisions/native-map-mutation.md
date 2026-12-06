---
id: native-map-mutation
kind: decision
status: convention
affects: [IH-MAP-KEY-1, IH-MAP-EDIT-1, IH-MAP-ITER-1, IH-MAP-PUBLISH-1, IH-MAP-TRACE-1, IH-MAP-FORMAT-1, IH-ACC-PROFILE-1, IH-DLV-ROLLBACK-1]
sources: [ecmascript, ironhorse-baseline]
---

# Successor native Map mutation slice

## Decision

Start with a disposable model of edits to the indexed Map at `5b028d7d7`.
See the [mutation vectors](../registries/native-map-mutation-vectors.md)
and the [indexed publication decision](native-indexed-publication.md).
Keep the existing consumer, store lease, compare-and-commit, exact batch admission and
private prefix replay.

The [model interface](../registries/native-map-overlay-harness.md) defines the experiment.
Use one or two preselected owners without allocating namespaces.
Test the ordered overlay and its logical costs against an independent resident source.
The model has no access to a production history, writer or guest dispatch.
The 4,096-call envelope stresses this layer independently of SQLite page limits.
The greatest nonnegative signed 64-bit integer is a valid terminal cursor or next
ordinal. A live row ordinal must be strictly smaller.

Start durable integration separately with one fixed owner, Number keys and primitive
fixed-width values. First exercise size, get, has, set, delete and clear.
Do not seek ordinal neighbors for point operations when no live cursor is admitted.
A cursor-capable profile additionally needs bounded successor search across staged deletes.
Keep the cursor, reference value, identity key and collection gates distinct.
Neither this convention nor the proposed integration assigns a production profile.
Before integration, declare limits on writer and replay work separately from the model,
including unsuccessful attempts, row and byte deltas, retained inventory and WAL traffic.

## Scope and version

Propose application ID `M4P2`, schema 38, signature `IH-M4P-2/<profile hex>` and a
distinct meter-profile identity for the Map debit rules below. Bind the strict initializer,
native feature tuple, M3 group rules, capacity and storage limits, admitted key/value
representations and retention ceilings. Start with the M4P1 16,000,000-slot, 512 MiB
chunk and 64-header ceilings. Use the existing heap, journal and store adapters.
The discriminator and exact profile identify the extended Map and cursor records within
schema 38. Create fresh disposable histories and reopen the exact tuple only. Refuse
cross-mode opens, historical conversion and portable images before mutation. Run historical
M4P1, M4T1, M3T1 and IRON through their original readers. Discarding a trial leaves the
historical path available. Reading an already-written M4P2 history requires its M4P2 reader.

First qualify the indexed Number-key Map, fixed-width values and a same-profile resident
oracle with the same native dispatch and overlay. Admit integer and number Slots as keys
with the existing NaN and signed zero canonicalization. Admit the existing fixed-width
value set, including references where checked. Use one or two predefined indexed owners
selected by the private initializer and offline seeder. Assign their namespaces and check
seeds before the measured open. References stored as values may also be reached by
ordinary guest aliases. Keep object identity as a key on the M4P1 historical control.
A separately admitted M4P2 identity arm needs checked identity and reference-lifetime
support. Strings, BigInts, symbols and other keys retain their separate equality work.

Exercise native size/get/has/set/delete/clear, keys/values/entries/default iteration and
forEach on admitted owners. Route at their branded receiver so Set/weak behavior and
unpartitioned Maps keep their old code and meter meanings. Reject use of unqualified
operations on indexed owners at admission or at an explicit pre-effect host guard.
In particular, guard both upsert entry points before lookup and any callback. Constructors
and groupBy may still create ordinary Maps, but their interoperability with the indexed
profile needs its own witness. This slice qualifies part of IH-MAP.

## Durable rows and transactional edit set

Use a header containing owner slot, nonreused namespace, generation, live count and next
ordinal. The profile's bounded owner directory is loaded at attach under the existing
lease and generation fence. Validate the owner wrapper on its selected path and compare
the expected base header before staging deltas. Persist the checked namespace allocation
watermark with that head. The namespace is itself the Map owner incarnation. It is never
reassigned, including after owner slot reuse. Generation starts at zero. Use typed
nonnegative counters within SQLite i64 and the VM cursor's u64 field. Reserve the maximum
next-ordinal value as a terminal bound. Check all increments before mutation and never
wrap. Bound count separately using the admitted fixture capacity.

Rows use a WITHOUT ROWID primary key (namespace, generation, ordinal) and unique point
index (namespace, generation, canonical fixed-width key).
Do not attach retained rows by a cascading foreign key to the live owner directory.
Reuse the 20-byte inline Slot codec for key and value. Store explicit reference lifetime
data if the selected proof needs it. The store-wide indexed generation marker still
fences publication. Decode only selected rows. Point lookup checks the exact owner scope,
generation, canonical key, ordinal bound and codec. A lower-bound row must meet the same
scope and bound checks, and an ordinal-only neighbor validates the projected order
metadata without decoding key/value bodies. Validate selected reference locators at the
fault boundary without reading a referent's body merely for comparison. Check complete
counts, lifetimes, index consistency and ordering in the offline audit.

Existing Slots carry a reference index, with no general incarnation field. Before enabling
collection followed by slot reuse, prove that only live committed current rows can reach the collector or guest,
that their referents are marked before sweep, and that retirement, weak outcomes and
free-state publish together. A selected active row naming a free or out-of-range slot
is a fault. To detect a deliberately substituted live slot from an older incarnation also
requires checked per-reference lifetime metadata. The existing inline codec alone cannot
make that claim. Keep that qualification explicit in the identity and maintenance gates.

Share one typed row/overlay API between a resident ordered tree and the SQLite source.
Hold the base header and source epoch immutable for the group. Keep one point override
tree (key to row locator or tombstone), ordinal-keyed base replacements and deletions,
staged appends by ordinal, and coalesced deletion intervals. No persistent last-selected
row cache is needed. Test missing/override states before falling through to a base probe.
An overlay for an advanced generation never falls through to the old base.

- Replace retains key slot and ordinal. It changes the selected append or base
  replacement. The live count and next ordinal stay fixed.
- Insert reserves and advances next ordinal, increments count and inserts into the
  point and append trees.
- Delete miss returns false without dirtying the Map. Delete hit decrements count,
  removes a staged append or records a base ordinal deletion and mask, and writes a
  point tombstone when a base lookup could revive the key. Remove any replacement of a
  deleted base row. Reinsertion overrides the point tombstone and uses a new ordinal.
  The earlier base deletion survives. Commit base deletes before reinsertion to avoid
  collisions in the unique point index.
- Clear at count zero leaves the header and overlay unchanged. Otherwise increment
  generation, set count zero and preserve next ordinal. Move the old overlay root
  bundle onto a bounded-capacity retirement list and start an empty overlay. Do not
  enumerate prior rows or destroy old trees inside the call. Release retired private
  allocations at group teardown or a separately accounted host phase. Publish only the
  final header and current-generation inserts for an owner cleared in the group. Do
  not publish intermediate generations or the abandoned old-generation deltas.

Reserve the qualified group storage/attempt allowance before every successful edit, with
a separate aggregate cap for mutator calls including misses and no-op clears. Propose
4,096 calls as an initial review input. A separate row or byte limit can refuse an edit
before that call ceiling. Retain the existing M4P1 64 KiB cap for the opaque consumer
transaction cursor. Add explicit
limits for Map deltas, retained private overlay memory and the full admitted write set.
Count heap, cursor and journal work separately. Preallocate or explicitly reserve each
retired root-list entry. A clear cannot refund spent group attempt allowance.
Set retained-history row/logical-byte ceilings in the declaration, with headroom for the
prepared fixture. Maintain their committed totals by checked batch deltas and audit those
totals offline. A clear leaves old physical rows counted and adds no retired inventory scan.
Measure physical growth separately from the logical caps. Refuse an over-cap group before
writing a publication proof. A pure read or empty clear stages no Map writer batch.
The publication boundary validates the full write set even when VM preflight can only
bound the Map contribution.

Persist header and active-row deltas atomically with heap and cursor changes, ordered
input digest and accepted receipt binding, frontier, outbox and admitted opaque
consumer transaction data. Pass deltas through the existing checked batch and writer boundary. Neither a
read-only wake nor a header-only clear requires a row write. Retain expected-head and
writer outcome checks. Acknowledgement installs the proved base epoch and header and
discards overlay dirt only after proof. Abort and B-only failure reconstruct from the
last committed base plus accepted prefix, using a fresh overlay and original receipt.
Rederive staged reservations for the accepted prefix. Track total attempted replay work
separately from logical reservations and accepted fuel.
Ambiguous outcomes use existing reconciliation without rerunning committed input.
Point deletes remove only their chosen rows. Retired generations remain inventory and
have no lookup or trace edges. Physical reclamation has a separate gate.

## A bounded live successor on a staged gap

Given a deleted committed row D, look up its nearest committed ordinal predecessor P
and successor N in the immutable base generation, with ordinal-only projections. Use
lower bound zero if P is absent and committed next ordinal if N is absent. Add the
half-open interval [P+1,N) using those defaults. Merge overlapping or touching intervals.
Find a containing or adjacent interval on each side using the ordered tree.
Each new interval can overlap or touch at most the runs immediately adjacent to D since
no committed row lies between P and D or between D and N. A removed staged append
needs no interval. Replacements do not enter the interval tree.

A cursor holds the inclusive next ordinal q in the owner's monotonic sequence. If it
falls inside a masked interval, advance the base search bound to its right endpoint.
Every query that would select a deleted row lies in that row's mask. A query covered
only in the gap after a deleted row already selected the same next physical row, so
redirecting leaves it unchanged. Coalescing consumes adjacent deletion runs, so the
endpoint cannot land inside another mask. A suffix endpoint yields no base row.
With an unchanged generation, one committed range seek ordered by ordinal with LIMIT 1
now suffices. With an advanced generation omit the committed seek. In parallel, seek
the staged append tree at unmodified q; return the lesser candidate with any staged
replacement applied. The append candidate is at or above the base next-ordinal fence.
Advance q to the yielded ordinal plus one only after debit and allocation admission. At exhaustion
record done only after admission. Missing a successor and a store fault are distinct.
Use two ordinal-only neighbor seeks on base deletion, independent of existing gaps.
Conversions and exact collection may enumerate explicitly. Native edits and successor
paths do not invoke those enumerations. The resident oracle uses identical bounds.

## VM integration and exact edges

Keep CollectionData, native call dispatch, existing iterator object and prototype
construction, callback bridge, execution stack, allocator and exact collector. Reuse
`coll_seq` as the monotonic lower bound. Give the M4P2 row its own explicit codec branch
including that bound. The legacy iterator projection resolves a position/hint and
cannot encode this state. Avoid a Map seek while serializing a successor cursor.
Use the existing iterator side-table/roster predicates with an explicit successor
variant or tagged row. A live source records one owner edge and kind, cursor and normal
properties. Fresh iterators use no cached result edge. When next observes exhaustion,
set done and sever the source edge in the same transition. Later next creates a fresh
done result. Persistence validates the active-source/done record shape; no legacy clear
generation inference. Follow native absent return and protocol-driven disposal. An
effective close severs the edge only if this underlying cursor actually closes.
Retained pairs and result objects participate in ordinary graph traversal. No cursor
ordinal retains the last yielded payload. M4P1's generation retirement and cached result
remain explicit historical controls.

Validate the callback before starting forEach. Compute its next successor after each
guest callback, with a fresh cursor per traversal. Copy the selected slots into the
existing callback bridge and advance the local ordinal before invoking guest code.
Reuse the existing callback argument order and receiver; propagate the same abrupt
completion. Hold no storage borrow through guest execution. Brand and petrify gates
precede Map debits/effects. Harden and Object.freeze touch ordinary wrapper edges;
neither follows entry payloads nor prevents an otherwise mutable entry update.
For a future upsert implementation preserve callable validation and its second lookup
after callback, including reentrant insert/clear and the computed overwrite case.

Extend the existing exact marked-owner hook to visit only committed active-generation
rows of each marked owner at a clean checkpoint. The generic side-table projection
that visits every Map is not the exact marked-owner hook. Stream the ordered rows, check
strictly increasing ordinals and exact count, then use the normal Slot reference visitor on
each current key and value. Keep duplicate references as exact edges. Deleted and retired
rows, hints, masks and selected-row temporaries supply zero edges. An active cursor adds
one owner edge even when reached through several aliases. An exhausted cursor only traces
its ordinary edges. Keep the existing weak/ephemeron rules and classify the new iterator
shape in the GC visitation registry. Dead owners lose their directory entries. Never
delete all rows in a retired namespace as part of a clear or owner retirement.

The first exact graph witness can run the collector on a clean disposable resident or
store-backed copy and discard it. Durable collection requires the separately authorized
consumer maintenance operation with ordinary root tracing. The existing indexed store
blocks maintenance. Keep that guard until the consumer can compare and atomically publish
the sweep under the expected head. Use the exact collector and admit its real heap and
small-state rewrite, weak outcomes, and free-list changes. It marks snapshot state dirty
and compacts arena state, so a small dead set alone does not establish a bounded writer.
Start with a small graph and free-stack cap of 4,096. Preflight when possible. If the
post-collection envelope fails, discard the provisional machine and keep the old
checkpoint. Preserve the input frontier, occurrence identities and opaque consumer transaction data.
Do not use a heap-only ordinary checkpoint or collect an unpublished group. Report exact
GC outside guest receipts and separately from the wake. Keep page-summary collection
disabled on this route.

## Proposed deterministic raw debit

Use S = 16,384 raw and a chunk term C(n) = 16 + round_up(n,8), charged at one raw per
byte, with checked arithmetic. The table defines the Map-specific contribution for
already admitted fixed-width arguments. Keep generic opcode/native/callback dispatch
costs. For an admitted Map operation replace the legacy Map-specific frame, allocation
and residual charges covered by this table. Account for fresh results and pairs once.
Check shared allocation helpers for incidental double charging.
Lock exact complete-program receipts independently of the candidate.
Headers, on-disk pages, physical gaps and I/O never set a guest price.

| Operation | Raw Map contribution |
| --- | ---: |
| size | S |
| get or has | S + 9 |
| set replacement | 2S + 9 + 20 |
| set insert | 3S + 9 + 20 + 20 |
| delete miss | S + 9 |
| delete hit | 2S + 9 |
| clear with pre-effect live count N | S + 8N |
| iterator creation | S |
| next, done or keys/values yield | S + C(40) |
| next, entries yield | S + C(40) + C(40) |
| forEach start | S |
| forEach successful successor before callback | S |
| forEach exhausted successor | S |

Logical widths price tagged 9-byte lookup keys, inline 20-byte key/value slots and
40-byte result/pair payload conventions. Check fuel before effect, iterator update,
result allocation and callback via the existing delivery-compatible
`Interp::charge_and_check` and fallible native dispatch. A deferred `tick_raw` alone
does not establish local refusal ordering. An indexed seek may identify the branch before
checking the residual, inside separately metered host limits and with no private
visible mutation. Use checked total charging with existing delivery raw counter and
round at the receipt boundary once. No debit for explicit GC, rollback replay
duplication or retained-row cleanup through the guest receipt. The numbers are
proposal inputs for review, not a claim that any executable currently matches them.

## Implementation sequence and decisions to review

1. Pin a reduced experiment declaration and independent Number-key fixture. Keep M4P1
   regression cases. Prototype the row/overlay model behind `trial_map.rs` using a
   parallel typed source or variant where changing the legacy source would change
   M4P1 semantics. Test the interval transform and operation limits with the resident
   ordered tree. Feed the model through the real collection/native dispatch next.
2. Add M4P2 SQLite row/header and bounded range projection in
   `rust/endo/ironhorse-store-sqlite`. Extend the existing HeapStore and
   StorePageSource seams in `ironhorse-snapshot`. Wire row deltas through the checked
   batch/lease/acknowledgement path and entry points in
   `rust/endo/src/ironhorse_delivery.rs`. Qualify Number reads, point edits, clear and
   B-only prefix rollback before activating the persistent cursor path. Keep M4P1's
   existing write admissions and indexed maintenance refusal.
3. Route the admitted iterator and forEach state through
   `interp/natives/collection.rs` and existing native dispatch. Add the profile-bound
   cursor codec and validation in `interp/persist.rs`, `interp/restore.rs` and
   snapshot image/section admission. Keep historical `bulk.rs` sequence compaction,
   cursor projection and cached-result behavior on the old route. Run resume and
   callback mutation cases through both backings.
4. Add the marked-owner exact visitor and conditional iterator source edge. Qualify
   the exact graph on a clean copy. Durable maintenance requires
   reviewed consumer integration and separate publication/reconciliation vectors.

Production owner decisions are tuple and debit assignment, committed and transient limits,
retained-inventory admission, any identity/lifetime extension, and the maintenance
transition's binding to the checked proof and pending output invariant. The draft costs
and caps are provisional profile inputs. Tune them before issuing the experiment marker
or assign a distinct successor profile afterward. Table and source adapters, ordering
model, and finite resident witnesses can proceed without changing any historic reader
or authorizing maintenance. Keep the release witness and compatibility hole open
until their independent requirements are met.

## Alternatives

Compacting ordinals on deletion would rewrite unrelated rows and invalidate
a persisted lower bound.
Scanning tombstones at each step passes small order examples but makes one
successor lookup proportional to the number of deleted entries.
For an immutable base plus a bounded group, coalesced intervals let the cursor
skip those gaps in a single lower-bound seek.
A point-only writer can omit intervals until it must serve ordered reads.
The legacy dense sequence and clear behavior remain available to historical readers.
