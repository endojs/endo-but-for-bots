---
id: cold-read-budget
kind: decision
status: decided
affects: [MAP-INDEX-1, WAKE-HIT-1, WAKE-MISS-1, WAKE-ACCOUNTING-1]
---

# Count materialized values and indexed search work separately

## Decision

Use the numeric ceilings in the [vat wake fixture](../nodes/vat-wake.md) to test fixed-width
lookups at two sizes. The independently variable key prevents an implementation from special
casing a single hot value.
Measure from before store open through durable checkpoint and syscall release and any deferred work triggered
by the wake.
Count cache-served revisits, expanded data and collection-dependent work inside the adapter.
Keep wall-clock timings as diagnostic observations.

## Evidence and provenance

Adopt the 48- and 84-visit ceilings as provisional engineering limits for the two native
SQLite fixtures. They come from a base-two search-depth allowance with headroom for a
primary index visit and up to three auxiliary visits at each modeled level.
The numbers are design bounds without measured SQLite calibration. Use an instrumented
real fixture or a checked upper bound that accounts for the same events.
Require a negative control that enumerates the collection with repeated point reads at
both sizes. Statement counts and query plans alone cannot establish either visit or byte work.
The fixture separately budgets fixed checkpoint and syscall metadata. Every collection-dependent
access counts against the collection budget, including accesses issued from metadata paths.
The general point-search contract also requires structural evidence for each supported layout
and key representation. The native fixture ceilings can be revised in light of traces while
preserving that contract.

The [pinned native probe](../../tests/support/README.md) found that searches for other
heap records read measured Map keys while navigating the shared SQLite B-tree.
At 1,024 keys a numeric hit records 10 acquisitions for the Map lookup and its metadata,
plus 71 to 73 acquisitions associated with those mixed comparisons.
A miss records 10 plus 42.
At 1,000,000 keys a hit records 20 direct acquisitions plus 98 to 104 mixed acquisitions.
Hits exceed the ceiling at either size and misses exceed it at 1,024 keys before counting
WAL pages that might contain collection data.
The direct-statement count isolates the Map search itself.
The trace also shows SQLite checkpoints frames on last close after the syscall is released.

[SQLite collection B-tree isolation](sqlite-collection-layout.md) addresses the mixed
comparisons for newly created databases while preserving access to the historical layout.
The probe retains the historical negative results under the original ceilings and checks
the new layout with a separately collected pager page-ownership census.
The two layouts use the same logical record keys, guest workload, and fixture controls.

## Alternatives

An adapter can prove a tighter page or byte bound from its chosen index format and geometry.
A worst-case linear collision chain, an unbounded page size, or a full index preload cannot
provide equivalent evidence. Platform cache flushing would test physical latency and create
an additional environmental dependency without detecting all logical scans.
