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

## Alternatives

An adapter can prove a tighter page or byte bound from its chosen index format and geometry.
A worst-case linear collision chain, an unbounded page size, or a full index preload cannot
provide equivalent evidence. Platform cache flushing would test physical latency and create
an additional environmental dependency without detecting all logical scans.
