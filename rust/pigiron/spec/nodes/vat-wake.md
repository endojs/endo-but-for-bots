---
id: vat-wake
kind: behaviour
prefix: WAKE
depends: [persistent-map, sqlite, turn]
---

# Waking a vat for one Map lookup

## Contract

For this test a vat is the independently resumed persistent execution state, including its
root compartment and admitted entry point. A fresh host process receives only the store,
its required recovery files, the compatibility profile, and one delivery. All process-local
engine, object, compiled-program and collection caches start empty. The filesystem cache may
be warm. Its temperature cannot change how much of the logical collection the engine consumes.
For a browser adapter, an equivalent cold run uses a fresh runtime instance with empty
adapter caches and copies no application state from the seeding context. The SQLite fixture
below uses a fresh host process and its own native page measurements.

```ts
export interface ColdLookupObservation {
  readonly entrySearches: bigint;
  readonly logicalKeysInspected: bigint;
  readonly entryValuesMaterialized: bigint;
  readonly selectedBodyReads: bigint;
  readonly collectionFullScanSteps: bigint;
  readonly unrelatedValueBodiesLoaded: bigint;
  readonly collectionIndexPagesVisited: bigint;
  readonly collectionIndexBytesExamined: bigint;
  readonly collectionRecordsWritten: bigint;
  readonly syscallReleasedAfterCommit: boolean;
}
```

## Requirements

- **WAKE-FIXTURE-1** — Prepare two valid checkpoints with the same application, root structure,
  key width and value size. Use 1,024 and 1,000,000 distinct numbered keys respectively.
  Store a distinct ordinary object with an own unsigned 32-bit marker at every key.
  Pick marker values independently of the keys and save the expected answers outside the vat
  for the test runner. Pass only the lookup key to the guest.
  Retain the native Map on the compartment global. Build the fixture outside the measured delivery,
  possibly across multiple setup transactions. Commit normally and close the seeding process.
  The acceptance harness may vary the lookup key after close.
- **WAKE-HIT-1** — Start measurement before opening the store. Run an admitted script equivalent
  to `emitMarker(globalThis.items.get(key).marker);`, where `emitMarker` encodes the
  marker as four little-endian bytes and stages one outbound syscall with those bytes.
  Drain runnable jobs, commit the checkpoint at the consumer's request,
  and observe the marker in the released syscall after durable commit. Load at most one Map
  value object’s body and zero unrelated entry values or object bodies. The operation must write zero collection records.
  Root discovery, code loading, validation, pinning, or checkpoint bookkeeping may not hide a
  full collection traversal before or after the guest call.
- **WAKE-MISS-1** — On a fresh wake, query an absent fixed-width key with `Map.prototype.get`.
  Stage one syscall with a one-byte zero payload indicating that the lookup produced
  `undefined`. Commit and observe
  the syscall after commit, loading zero Map value object bodies. Absence must
  follow from the same durable point-search structure used for hits.
- **WAKE-ACCOUNTING-1** — Observe both sides of the adapter. Count logical keys inspected,
  entry/value decodes and bytes transferred or examined by the engine; count underlying
  SQLite work, including index-page visits or an equivalent bounded access trace and full-scan
  steps. A whole-collection scan fails even when all its keys fit under the page ceiling.
  After durable commit and syscall release, drain or intercept outstanding wake-triggered
  work before stopping the counters. A deferred preload counts in full. Account for copying, validation, mapped
  reads and expanded buffers across the process and adapter boundary.
  Count repeated visits and processing from engine, SQLite, and OS caches.
  Count each unrelated value body or payload examined at any of these layers, even if it
  never becomes a guest object.
  A single statement or a single
  compressed blob can still represent linear work. Both fixtures must satisfy the explicit
  access budget. An index listing in a query plan or elapsed time alone cannot establish it.

## Vectors

| Requirement | Setup | Expected observation |
| --- | --- | --- |
| WAKE-FIXTURE-1 | Seed each size with N distinct fixed-width keys drawn from a larger range with interior gaps. Close the writer. Start the reader in a separate process with no auxiliary ephemeral index. | The stored Map reports the seeded size. A separate cold reader can obtain any selected marker without consulting the seeder. The size check is made on a separate run. |
| WAKE-HIT-1 | Run separate cold deliveries for the first, middle, last, and harness-selected keys in each fixture. | Every released marker matches the independently recorded value. Place the marker only in the separate selected object record and observe that record being read on the hit. Each run decodes at most its selected value body, visits zero unrelated value bodies and writes zero Map entries. The marker syscall becomes visible only after durable commit. |
| WAKE-MISS-1 | Run separate fresh deliveries for an interior gap and for a key beyond the seeded range in each fixture. | The released syscall indicates an undefined lookup. Zero value bodies are loaded and zero collection records are written. |
| WAKE-ACCOUNTING-1 | Challenge the counters with three substitute read strategies: read one giant serialized Map, scan indexed rows into a memory table, or visit all values while publishing the checkpoint. | The first exceeds the byte budget, the second exceeds the page or byte budget or registers a full scan, and the third visits unrelated bodies. All three fail even with a warm OS cache and a correct guest result. Repeat with a loop issuing one bounded point read per key and verify that the aggregate scan fails at both fixture sizes. |

Repeat the large case with distinct same-shaped objects as keys. Root a separate authorized
reference to the selected key before close. On one wake, look up by that reference; on another,
use a fresh object with identical properties. The former emits the recorded marker and the
latter misses. Count the explicitly supplied key separately from value objects. Inspecting the
properties of any other object key fails the point-lookup requirement.

Run a separate variant that creates an authorized persistent pin or export for the selected
object as part of the checkpoint. Observe the exported reference only after commit.
Reopen with that authority and verify the same committed identity and marker without
re-executing the Map lookup. Account for the follow-up marker read separately.
Apply the cold bounds independently to both attempts. Installing the root may preserve the
selected reference without tracing the Map.

### Provisional engineering budget for the SQLite fixture

Use 4 KiB database pages, fixed-width numeric keys and fixed-size marker bodies. For a single
hit or miss, allow at most `4 × (1 + ceil(log2(N + 1)))` collection-index page visits, including
separately stored entry-index metadata. This gives **48 visits at 1,024 keys** and **84 visits at
1,000,000 keys**. Charge each visit at its full page size, or count the larger amount actually
read or decoded. This permits 196,608 index bytes in the small fixture and 344,064 in the
large one. Apply each ceiling to its own run. Record engine and backend observations separately
so the same page crossing the boundary is not counted twice within one counter. Keys inspected within
each page must fit in that page's charged bytes. Count logical materialization separately.
Account separately for the fixed entry point, selected value, and checkpoint or syscall metadata
with independently bounded size and access. All collection-dependent work falls under the
collection budget.
A format with nested or compressed application pages counts expanded bytes as well.

For 1,024 keys, the inner ceiling is 11 because 1,025 lies between 2¹⁰ and 2¹¹.
Four times the resulting 12 allowances gives 48 visits. For 1,000,000 the inner ceiling
is 20, giving 84 visits.
The provisional factor of four budgets one primary visit and up to three equivalent page
visits for indirection, metadata and verification at each modeled search level.
For example, a large-fixture trace with 21 primary visits, 21 auxiliary visits and 7
revisits charges 49 visits and at least 200,704 bytes. It fits both ceilings if expanded
data and repeated processing stay within the byte ceiling and no unrelated bodies or
full scans occur.
Use the real adapter trace and negative controls to calibrate this assumption. The fixture
allowance is uncalibrated. The bounded point-search requirement
applies at every supported size, independently of adapter geometry or latency.
Count page visits including cache-served revisits, rather than unique pages or physical
device reads.
Within each layer, count repeated decodes and full-key walks against its own byte ceiling,
including walks over an in-memory copy with no corresponding page visit.
Report full-scan steps separately, including linear work done through repeated point-read
APIs or by walking the ordered index.
Attribute collection-dependent work by the data examined, even when performed by recovery,
validation, pinning, delivery bookkeeping, or deferred maintenance.

### Trace contract

Record events from before open through the final wake-triggered task. Each event identifies
the run, layer (engine or adapter), phase (open, execute, publish, or deferred work), operation,
purpose, and the record or page it touches. Count an adapter page visit on each logical
acquisition for inspection, even when served by SQLite's cache. Within each layer, account
for bytes read, copied, expanded or examined again, including when a retained page is reused
without another acquisition. For a visit charge the greater of one full page and the bytes
processed for that visit. Charge work without a corresponding visit separately. Keep trace
collection and clock measurements outside guest fuel.

Record exactly one logical Map entry search per fixture run. A retry within the adapter
does not create a second guest lookup and still adds its actual visits and bytes. Record
sequential index traversal outside point navigation separately from normal inspections of
bounded neighboring keys. A whole-collection enumeration fails even if routed through
otherwise bounded searches. Calibrate with the three linear controls and the repeated
point-search control in the vectors.

Before measuring, enumerate the non-collection record classes needed for the fixed
fixture entry point, root, one selected body, publication and output. Give each class a
fixed read, write and expanded byte bound derived from its layout, including repetitions,
and use the same bounds at both fixture sizes. With the instrumented run, report the bound,
actual count and trace events for each class. A mixed-purpose access that consumes
collection data counts against the collection budget. Any collection-dependent metadata
acquisition, decode or traversal remains in the collection budget. A checked trace-bound
substitute must establish the same maxima and show which data each access can touch.

For SQLite, distinguish pager acquisitions from B-tree comparisons, cursor advances,
and VDBE reads of rows already held by a cursor.
Correlate the latter operations with the source data even when they cause no acquisition.
Distinguish WAL frame processing and WAL-index maintenance from ordinary pager work.
Observe connection teardown after output release, since SQLite can checkpoint at last close.
Unclassified work must remain visible in the trace until its independence from collection
size is established.

## Decisions

[Cold Map lookup](../decisions/cold-map-lookup.md) establishes the acceptance case.
[Cold-read measurement](../decisions/cold-read-budget.md) records the proposed numeric ceilings.

## Open questions

Which native SQLite counters or instrumented test adapter will provide the access trace on
each supported platform? The observation must include physical work hidden inside a point-read
API while keeping the engine's guest-visible fuel independent of cache state.
