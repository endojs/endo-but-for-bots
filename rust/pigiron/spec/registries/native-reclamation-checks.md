---
id: native-reclamation-checks
kind: registry
target: rust
depends: [heap-reclamation, native-reclamation-roots, native-workload-history]
affects: [RECLAIM-LIVE-1, RECLAIM-RETAIN-1, RECLAIM-DEAD-1, RECLAIM-BOUNDS-1, RECLAIM-PROGRESS-1, RECLAIM-RACE-1, RECLAIM-DURABLE-1, RECLAIM-INVISIBLE-1, RECLAIM-FUEL-1, RECLAIM-WAKE-1, RECLAIM-COMPAT-1, GCQUERY-REUSE-1, PERF-HISTORY-1, PERF-PUBLICATION-1]
---

# Native reclamation qualification

Run the checks against the native Rust runtime and SQLite adapter with recovery through a
fresh process. Use a read-only inventory independent of the collector, outside its budget
and timed window. Use the memory adapter for a second snapshot and fault oracle where
applicable. Existing baseline success supplies no reclamation qualification.

## Qualification boundaries

| Scope | Evidence required |
| --- | --- |
| Historical control | Reproduce the format 16 history fixture and unchanged foreground behavior. Use its fixed fuel figures only on that format. |
| First native candidate | Qualify [`61+consumer-invoke-1`, SQLite layout 3](native-reclamation-profile-61.md) against its exact role census, admitted pins, recovery and transfer. Its bounded inventory alone establishes no deletion authority. |
| Weak and finalization successor | Require the following weak and fuel probes on the same admitted execution profile and each claiming adapter. Profiles 67, 68 and 69 remain ineligible for destructive maintenance. |
| General native qualification | Cover the history fixture and explicitly name supported plain and resolver-capable combinations, with direct support or separately authorized compatible promotion. Run transfer only where admitted and verify rejection elsewhere. |

Record the exact execution profile, manifest, schedule, checkpoint format, adapter,
layout and proof policy for every result. A pass in one row cannot fill another.

## Acceptance checks

1. Reuse [native workload history](native-workload-history.md) with 8 and 16 inputs,
   reused and distinct names, and immediate and grouped publication.
   Complete maintenance after the pending checkpoint and again after settlement.
   After pending maintenance, scratch-cycle witnesses have zero surviving logical points,
   while all 8 or 16 active suspensions and captured objects still participate in settlement.
   After settled maintenance, all cycle, capture and related dead execution points are absent.
   Enumerate associated dead subrecords and index companions by fixture-assigned identity.
   Compare post-collection retained bytes against a matched control with the same live scalar
   counter, marker, grants and output policy and without the historical transient allocation.
   Explain each history-dependent item by a live record or other durable obligation.
   Preserve rollback and cold-settlement payloads [0, 7, 8, 8] and [0, 7, 16, 16],
   settlement charges 420 and 788, and probe charge 108 in format 16.
   Use an independently computed baseline on any successor execution tuple.
2. At a held-live workload size, vary churn and history length independently.
   At fixed operation and byte allowance, vary untouched live rows, maximum owner fanout,
   dead component size, and distinct versus reused names.
   Include an unreachable cross-family cycle with one member reachable through just one
   root in the positive control. Exercise each root and strong edge from the role inventory
   with removal of its sole path, including never-run grants, registered and fresh symbols,
   private-field values, template sites and an externally resolved async frame.
   Exercise mixed strong and weak edges when weak collections are admitted.
   A positive witness remains callable, observable or valid through the original path.
   Once independent retention obligations end, a paired dead witness and its unneeded
   companions have zero surviving logical points.
   Verify total classifier coverage independently against the selected tuple's key writers,
   decoders, payload variants and supported layouts. An unknown role or malformed edge
   blocks destructive work that depends on it.
3. Instrument all slice work, including the first scan, fresh-process restart, proof or
   cursor recovery, stale revalidation, and publishing.
   Report record visits and logical key/value bytes, including scopes, code, maintained
   metadata and repetition. Charge bytes read or encoded for issued work and deleted bytes
   examined for proof or accounting. Count each absent probe's key and operation, and
   every range item visited, including filtered and cache-served items.
   Account separately for native index traversals, transaction and WAL work, and traversal
   and decode memory. Repeat with undersized and zero budgets, faulted slices, and sufficient
   allowances for many visits to a large dead component. Verify both limits with independent
   counters, including hidden work, honest progress and completion on a stable graph.
   Exercise the documented minimum operation allowance and its byte condition, including
   an oversized admitted record or metadata value when the layout permits one.
4. Inject failures before each durable transition, during staging, after durable commit
   with acknowledgement lost, and while reconciling. Verify a coherent predecessor or
   successor, exact retained batch IDs and payloads, and unchanged frontier.
   Query removed and unaffected live points through an old token. An old token returns
   coherent old values or stale. Publish an authorized guest mutation, pin or admission
   between slices to invalidate work. Replay exact-budget and one-short deliveries after
   recovery and collect to completion on a stable graph. Transfer or validate a coherent
   image after every committed maintenance step in the dead cross-reference fixture.
5. Run [cold wake](../nodes/vat-wake.md) and the native point update at 1,024 and
   1,000,000 object-valued Map entries with maintenance disabled, pending and interrupted.
   Preserve native index-work ceilings, absence of unrelated value decoding, output, fuel
   and collection write-set bounds. Charge work triggered by a normal wake or commit to
   that foreground measurement. Grant a separate maintenance slice at both sizes with
   equal budgets. Large whole-graph completion may require additional slices.
6. Exercise historical format 16 behavior and current admitted plain and resolver-capable
   checkpoint tuples, including native transfer and older SQLite layout behavior.
   Qualify every tuple and layout claiming maintenance support against its profile inventory.
   Unsupported maintenance preserves existing execution and transfer behavior.
   Apply the scope distinctions above.

## Pending callback and weak identity

Keep registries A and B, WeakMap W and WeakSet S rooted.
Use a fresh object K as A's holding, a key in W, a member of S and the unregister
token of B's first cell. W maps K to V. A's callback checks the member, reads V
and unregisters B's first cell with K. B's second cell has K as its target.
Use separate unreachable targets for A and B's first cell. Register A first.
Keep no other path to K or V. Use a scalar property on V to check the lookup
without capturing V independently.

1. Run logical GC and publish. A and B's first cells are eligible in that order.
   K remains live through A. Drop A's last guest root and publish again.
   Run physical maintenance to completion and reopen. No eligibility changes.
2. In one branch call cleanup directly. A observes S membership and V and gets
   true from unregister. B's first cell disappears from both orders.
   Roll back a one-short attempt, reopen the original head and retry at exact fuel.
3. In a separate branch issue logical GC before cleanup.
   A loses its eligibility. The W and S rows disappear, B's first cell loses its
   token while keeping its original order, and B's second cell becomes eligible.
   No A callback runs. Complete maintenance again and verify that all unneeded
   K and V records disappear. Keep B's holdings independent of K and V.
4. Repeat with K also serving as the token of B's second cell.
   Direct cleanup now unregisters both B cells. With logical GC first, both
   B cells lose their tokens and remain eligible in the order above.
   Check both roles and indexes after each transition, including failed collection.
   Compare with no maintenance, interrupted maintenance and cold restart.

## Publication and restart

Choose a dead cross-family cycle larger than an advancing grant, with a shared
companion used by a live control. Exercise a large buffer with two aliasing views.
Keep the backing pages while either view lives and verify their absence after both die.
Verify every visible revision independently. Neither partial references nor missing
live companions are permitted. Measure preparation, installation and disposal separately.
If publication switches versions, bound lookup through old versions and tombstones.
Include overflow pages, index edits, temporary space, pinned WAL and last close.
Withhold authorization for a prepared change. Open and run an ordinary delivery
without waiting for maintenance. A new publication invalidates the old plan unless
its remaining coverage is reverified.

Interrupt a private progress write separately from an authoritative publication.
Lose each acknowledgement. Reconcile the former against its workspace or discard it.
Reconcile the latter against its unique publication marker before resuming or retrying.
Use unchanged input frontier and consumer bytes on both sides.
Test restart from authenticated progress and safe restart from zero separately.
Reopen a different source with copied head fields and try to reuse the old cursor.
Require rejection even with the same path and label.
An adapter relying on trusted freshness must establish that guarantee across handoff.
The [layout 4 pin](../nodes/weak-incidence-projection.md) expires with its process.

## Incremental work across publications

Use a small fixed cycle with a sole root and a separate scalar binding.
Scale an unrelated live Map from 1,024 to 1,000,000 distinct object values.
Independently vary prior allocation history with fixed live state.
Measure initial indexing, a no-change pass, then repeated removal and recreation
of the small component. Run the same sequence with physical maintenance disabled
and with the same logical GC inputs. Report logical fuel separately from actual work.
Hold key and payload widths fixed or account explicitly for any width changes.

For a reuse claim, document a sufficient grant and an upper bound on slices to
retire the fixed component, independent of the untouched Map and prior cycles.
Drop the sole path. After each nonterminal slice commit one replacement of the
unrelated, fixed-width scalar without allocating new guest objects.
Authorize all necessary maintenance publications.
The grant must cover handling that change and advancing the original pass.
Require confirmed removal within the bound despite those publications.
In a separate control, copy the live reference into an already visited parent
and drop the original root in the same delivery. The cycle must survive.
Never manufacture a reference to a dead guest identity.
Also change a WeakMap guard, drop a pin, replace a held reference and unregister
an eligible cell where supported. Include rollback and lost acknowledgement.
Compare the result with an independent full fixed-point computation at the same head.

Count aggregate visits, bytes, index work, discarded preparation, repeated proofs,
publication and eventual scratch cleanup through each completed cycle.
Record peak and residual scratch and pinned storage with old readers released.
Require a bound on residual private history independent of the number of completed
cycles at fixed live and affected sizes. Isolate required monotone protocol state.
A repeated full inventory must fail the unrelated-work bound.
Discarding the pass on every scalar publication must fail the progress bound.
Report the same measurements for baseline collectors without claiming reuse.
Recheck cold Map access, weak hits and misses, unregister and empty and selected
cleanup where admitted, with maintenance pending and interrupted.

## Implementation units

- Read-only role classification and edge extraction, with tuple-specific coverage evidence
  derived from the native record writers and decoders and fixtures for sole-path witnesses.
- Metered native inventory, point I/O and private progress storage, including packed points,
  oversized values, a fresh-process resume and independent SQLite work instrumentation.
- Resumable reachability and reclamation planning with a revision-bound proof and stable
  graph completion. Exercise the planner without writes using the memory adapter.
- Consumer-authorized native publication, snapshot or stale reads, fault recovery and
  transfer invariants. Integrate the planner only after coverage and bounded I/O qualify.
- End-to-end workload history, retained outputs and pin lifecycle, exact-budget replay,
  and native Map foreground point access with maintenance pending.

## Metered native point reads

A bounded inventory consumer can read a known logical point directly under its expected
head. The adapter checks the head and probes the point in one read transaction.
An older head yields stale once the head check fits the allowance.
The logical namespace and point key select the physical table in the shared, Map-split
and Map/Set-split layouts. The packed layout is supported for plain format 16 while its pack
table is empty, as for the inventory walk. A committed pack blocks this diagnostic.

An exact probe charges one operation, one namespace byte, the complete input key and one
eight-byte value length even on a miss. It reads a value only when its length fits the
remaining byte allowance. Missing and deferred are distinct outcomes. Empty values are hits.
Head and layout checks use the same allowance and instrumentation as an inventory step.
Check the exact limit and a one-byte-short limit on a large value, a miss, empty values,
stale heads and both physical tables. A primary-key lookup uses both columns without a
full scan, sort or automatic index.

## Measurements

Report recovered and fresh guest publications separately from maintenance publications.
Report host-only records, bytes, index visits, native transaction or WAL work, pause and
elapsed time for each maintenance slice and total collection.
Report completed coverage, heap and execution rows and bytes retained, records and bytes
logically removed, and physical database/WAL/temp space and lifecycle high-water marks where
observed. Identify older snapshots delaying physical reuse.
Report guest fuel, warm and cold output and retention policy, runnable and suspended work,
compile/runtime build, native SQLite version and durability settings.
Wall-clock timing, actual reclaimed pages and resident memory are observations. Logical
absence, both allowance dimensions, recovery, foreground wake bounds and proof of live-state
preservation decide qualification.

## Exact committed logical points

The native exact-head point reader supports the checkpoint formats admitted by the native SQLite store,
including format 16, 55 and 55+consumer-invoke-1. It compares every head field in the same read
transaction as validation and the requested point, then applies the native RegExp schema and
checkpoint proof guards. A stale head stops before issuing a point probe.
Head framing charges 32 bytes, then one operation for the encoded head fields with conservative
UTF-16 allowance. A profile preceding native RegExp support reserves one catalog probe to reject an
unexpected journal. A RegExp profile reserves four catalog probes for the journal table and its
triggers, then two journal probes for the expected seal and for pending entries.
Catalog probes charge one result byte and twice the byte width of their bound names, types and
expected DDL, where applicable. The seal and pending-entry probes jointly charge four fixed bytes
plus twice the byte width of the expected format and revision with their separator. Equality checks
for schema SQL and the seal guard the value length before comparing bytes.
A plain read can therefore finish in four operations for an earlier profile or nine for a RegExp
profile, with an allowance for the checks and the full admitted value.
Report catalog full-scan steps separately from point and journal full-scan steps.
The point probe and journal checks use indexed access and do not scan checkpoint points.
Ordinary points route by the native physical layout and use the same namespace, key and length
charges as an exact historical inventory probe.
Packed mask addresses use the selected representative and, for an escape slot, its exact spill key.
Each such probe charges 35 bytes for the space, 26-byte key and encoded length, including a miss.
Admit the 36-byte representative before materializing and decoding it, and admit another two
bytes to return an inline slot.
Both an absent representative and an unoccupied slot are definitive misses.
An escape takes a second point probe and charges the admitted spill bytes at their actual width.
The guarded probe rejects a missing or two-byte spill even when the spill body would exceed
the remaining budget.
Verify these paths against foreground reads, including zero-width spills, a one-byte-short
grant at each boundary, invalid framing, and unrelated large spill rows.
Selected-point verification can use a private bounded read session.
The session admits and compares one head and checks its proof once, then probes selected
logical points under that read transaction and one aggregate work allowance.
The same plain and packed probe charges apply to a standalone read and every session read.
Classification within the session also charges the shared allowance before examining a point.
A publisher may advance the committed head while the session is still reading its admitted
WAL snapshot. A later session for the previous head reports stale.
No session, SQL connection, or cursor escapes to the caller after the operation returns.

The legacy inventory interfaces retain their format 16 and empty-pack restrictions.
The [current logical inventory contract](native-logical-inventory.md) specifies the separate opt-in
layout-3 walk and its qualification vectors.


The [current guest fixture](../../tests/committed_point_guest.rs) reopens both format 55
tuples in a fresh process and compares individual results with foreground reads.
It covers two logical slots in the same physical Set pack, a deleted Set member, a
missing byte page, saved async frame data and a RegExp header.
Adding a 1,024-member Set and a 128 KiB encoded string root preserves the measured
work for these reads.
The [WAL fixture](../../tests/committed_point_publication.rs) exits after finishing
a delivery with tentative plain, packed, and spill writes and an outbound call.
A separate connection sees the old committed values during staging.
Reopening after exit yields the original head and no outbound batch.
Replay and publication expose the new values and exactly one outbound call.
