# Native storage and collection

Work from IronHorse `372e6adc08`, store schema 38 and meter 10.
Retain its interpreter, slot identities, normal memory path and exact collector.
The [indexed Map trial](../ironhorse-map.md) at `017ebfbe42` demonstrated one-row access and
publication, then decoded 128 co-resident key and value bodies to read one marker.
Attachment still allocated arena-sized metadata.
Rebaseline stock and the candidate at `372e6adc08` before comparing results.
The snapshot machine file and SQLite adapter match the trial base.
Recheck the VM restore paths and snapshot tests that changed since that run.
Include the current iterator disposal path in the iterator regressions.
The [reclamation trial](../pigiron-reclamation.md) demonstrated SQLite page reuse and showed
that a GC tariff based on retained inventory can change success after optional deletion.

## 1. Establish the storage contract and measure the first cut

Before implementation, bind the native target to the [WAKE
requirements](../../pigiron/spec/nodes/vat-wake.md), [collection layout
decision](../../pigiron/spec/decisions/sqlite-collection-layout.md), and [native workload
histories](../../pigiron/spec/registries/native-workload-history.md).
Record the IronHorse seams, evidence, unresolved requirements, and compatibility scope in the
graph.
Treat the trial as a positive control for indexed access and a negative control for body
isolation.
Leave the graph acceptance claim open until the production path passes.

Build an isolated native candidate for fixed-width Number keys and reference values.
Keep the built-in dispatch in
[collection.rs](../../engine/ironhorse-vm/src/interp/natives/collection.rs) and introduce the
storage hook at its collection operations.
At [lazy resume and checkpoint](../../engine/ironhorse-snapshot/src/machine.rs) keep bounded
headers separate from entry payloads and provide individually addressable selected bodies.
Thin kind and identity metadata may support validation without reading a body.
A slot page can remain the unit of the existing collector if the point path can fetch and
decode the selected payload independently.
Measure directory and scratch initialization, free-row validation, dirty-bit scans and close.
Replace any measured heap-sized foreground work at its source with sparse residency and dirty
tracking or independently bounded metadata queries.
Keep `HeapStore` and [SQLite](../../endo/ironhorse-store-sqlite/src/lib.rs) as the seams.

Run separate fresh processes against committed 1,024- and 1,000,000-key stores.
Seed independent ordinary marker objects and expected markers outside the timed window.
Test first, middle, last and harness-chosen hits and interior and outside misses.
The numeric experiment supplies partial evidence.
Require section 2 for identity keys and [delivery sections 1–2](delivery-restart.md) for
committed marker and export evidence before qualifying the complete WAKE path.
Run the authorized export or pin variant and verify the selected identity after reopening
without redoing the search.
Require one search, at most one selected value body on a hit, zero on a miss, zero unrelated
key or value bodies, zero full scans and zero collection writes, from before open through
publication, deferred work and close.
Exercise the staged marker syscall via the publication packet and observe it only after commit.

Apply the provisional WAKE ceilings of 48 and 84 visits and 196,608 and 344,064 index bytes at
4 KiB pages, or a trace-equivalent bound.
The numeric fixture uses `4 × (1 + ceil(log2(N + 1)))` visits, allowing one primary and three
auxiliary visits per modeled level for metadata, verification and indirection.
Validate these provisional assumptions against traces.
Count repeated cache-served visits and expanded bytes, pager, cursor and WAL work and
close-time checkpoint separately.
Enumerate fixed entry point, root, body and publication record budgets and report reads,
writes, metadata examined, peak memory and end-to-end time.
Reuse [vat_wake.rs](../../pigiron/tests/vat_wake.rs) vectors and the trial drivers.
Calibrate with the stock `COLL` blob, indexed preload, publication scan, repeated point probes
forming a full scan, and a co-resident-body decode.
Add arithmetic-only delivery and small unrelated writes with the million-entry Map idle.
Repeat with a small Map beside a million ordinary objects.
Require cold ordinary work to avoid scale-dependent allocation, decoding and bookkeeping.
Preserve intrinsic identity across resume and keep immutable intrinsic payloads and unrelated
ordinary state clean.
Capture intrinsic and ordinary-state reads and writes separately.

## 2. Qualify durable Map edits and compatibility

Extend the proven point path to all admitted SameValueZero keys, including canonical NaN,
signed zero, equal-content strings and BigInts, and identity-based objects and symbols.
Repeat the wake matrix with distinct same-shaped object keys and one authorized key root.
Check a same-shaped unregistered identity misses without reading unrelated bodies.
Verify any hash collisions against key equality.
Pair the point index with an owner-scoped ordinal index.
Test existing-key replacement, insert, delete and clear alongside active iterators and
`forEach` mutation or reentrancy.
Carry iterators across checkpoint and reopen through deletion, clear, insertion and
reinsertion.
Verify order and exhaustion against the memory path and [PigIron's iteration
vectors](../../pigiron/tests/map_iteration.rs).
Adjudicate `iterator_carry::resumed_cleared_cursor_stays_retired` against the pinned ECMAScript
contract before copying any memory-path expectation.
The current test retires an active cursor on clear.
An active cursor should see a subsequent insertion, while an exhausted cursor stays done.
Cover both sides of restart and record any compatibility change.
Give clear explicit logical cost and a bounded foreground representation, with safe deferred
row deletion.
A single-key edit publishes only its bounded deltas and metadata.
Record iteration and storage overhead at both scales.

Stage rows and headers with heap changes.
Publish them under the checked epoch and commit token via `checkpoint_to_store_core` and SQLite
`commit_verified`.
Include the derived index epoch and the consumer frontier, receipt and ordered outputs at that
same boundary.
Clear dirty flags only after commit.
Inject aborts after row updates and before manifest publication, plus process loss immediately
before and after commit.
Verify retry, lost-ack recovery, absence of partial state and unchanged earlier obligations.

Version the new format explicitly.
Keep schema 38 readable on its existing path.
Demonstrate an explicit, validated offline conversion on a disposable copy, with the source
available for rollback before activation.
Fail closed on unsupported layouts, mixed generations and missing indexes.
After activation, require a qualified reverse conversion or recovery from the retained source
plus authorized replay before downgrading.
Fix versions, capacity limits, conversion time and space in the receipt.
Extend existing [migration
fixtures](../../endo/ironhorse-store-sqlite/tests/migration_fixtures.rs), [row
corruption](../../endo/ironhorse-store-sqlite/tests/row_corruption.rs), [store
checkpoints](../../engine/ironhorse-snapshot/tests/store_checkpoint.rs) and [writer
exclusion](../../endo/ironhorse-store-sqlite/tests/writer_exclusion.rs).
Keep portable snapshot round trips and ordinary no-op checkpoints in the matrix.

## 3. Prove persistent reachability and separate cleanup

Start at `PersistentMachine::collect`, snapshot `full_collect`, and the VM
[`GcHooks`](../../engine/ironhorse-vm/src/gc.rs) and [side-table edge
roster](../../engine/ironhorse-vm/src/interp/gc_tables.rs).
Keep the exact path as the semantic oracle.
Stream durable Map references for marked owners, including staged changes, and compare
survivors and weak effects against the resident path.
Measure retained-edge work and body faults separately.
Use existing `externally_referenced`, `reachable_within` and `reachable_page_set` for
conservative page-level questions.
For exact queries, prototype versioned ordered outgoing and reverse incidence by logical
identity and edge role.
Seek on indexed owners or targets and use bounded batches.
Test high degree, reverse incidence, cycles, stale index epochs and missing edges.
Check query plans and actual row and byte counts, including empty answers and restart.
An exact collection may scale with retained edges.
Record scan and body materialization separately.
Do not wire the conservative partial or generational paths into weak decisions.
Extend [query_gc](../../endo/ironhorse-store-sqlite/tests/query_gc.rs),
[full_collection](../../engine/ironhorse-snapshot/tests/full_collection.rs) and
[gc_fail_closed](../../engine/ironhorse-snapshot/tests/gc_fail_closed.rs).

The consumer runs one operation at a time and requests logical collection to completion at a
quiescent boundary.
Under the successor contract, GC stages deterministic weak transitions and pending
registrations.
Only a separate explicit cleanup input invokes guest callbacks.
Stock IronHorse can drain notifications on a later crank, so version this change.
Verify pending work survives restart and retains the callback and held value while the registry
is live, without making an unreachable registry a permanent root.
Test chained ephemerons, unreachable cycles, WeakRef clearing, suspended await, compartment
roots, authorized pins and unregister between collection and cleanup.
Use [native_finalization](../../pigiron/tests/native_finalization.rs) and the [weak deletion
proof obligations](../../pigiron/spec/holes/weak-reclamation-certification.md).
Inject reversed ephemeron discovery, missing incidence, dropped pending roots and implicit
callback delivery as failing controls.

## 4. Qualify physical deletion under a successor accounting profile

Prototype explicit consumer-granted reclamation on a stable committed graph.
Bound any internal slices independently and prove eventual completion with sufficient grants.
Keep the operation exclusive until its internal slices finish.
Discover dead records from the admitted roots and complete edge roster, including cycles.
Retain pending cleanup state, durable outputs and authorized roots.
Make stale plans fail closed at publication by checking the committed token and epoch.
Compare complete inventories, reusable space and plateau across repeated churn.
Inject interrupted transactions, stale plans and premature slot reuse.
Verify maintenance preserves guest state, frontier, prior receipt identities and outputs.
Use the [deletion contract](../../pigiron/spec/nodes/heap-reclamation.md) and [qualification
checks](../../pigiron/spec/registries/native-reclamation-checks.md).
A stop after the storage or exact-GC packet leaves the original exact path available.

Before enabling optional deletion, publish a versioned schedule for deterministic writer-side
tracking, canonical logical GC work and weak transitions.
Specify rollback, quota, allocation identity, reuse and replay semantics.
Physical work consumes the consumer allowance and must preserve guest fuel and resource
outcomes.
Compare identical histories with and without deletion, cold and warm, at exact and one-short
budgets.
Compare different dead histories ending with the same live graph, twice in succession.
Include failed edits, failed collections and recovery.
Reject inventory-based charges whose result changes when optional sweep removes rows.
Keep historical meters under their original interpretation.
Follow the [accounting decision](../../pigiron/spec/decisions/reclamation-gc-accounting.md).

Before deploying this format, settle the schema, meter scope, body isolation and atomic
publication contract.
Pause at each gate if localization requires replacing the VM or exact collector, or if a
candidate changes legacy recovery, resource outcomes or intrinsic identity.
Native evidence qualifies only the named target.
