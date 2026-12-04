---
id: indexed-gc-store
kind: decision
status: convention
affects: [STORE-GC-QUERIES-1, SQLITE-GC-QUERIES-1, GCQUERY-ACCESS-1, GCQUERY-ROLES-1, GCQUERY-BOUND-1, GCQUERY-CONTINUE-1, GCQUERY-AUTHORITY-1, GCQUERY-SQLITE-1]
---

# Indexed access for garbage collection

## Decision

Make the collector's query dimensions part of the store contract.
For example, when a newly marked key makes a WeakMap entry relevant, the collector can
seek the affected entries by that key regardless of how many maps own other entries.
SQLite can satisfy such a query with maintained indexes or a certified private index
over the requested view. A replacement backend can use its own ordered structures.
Include the cost of index construction, maintenance and rollback in qualification.
The [GC query contract](../nodes/gc-store-queries.md) defines the evidence required
to rely on a negative result for collection.

## Alternatives

A key-value store offering only point reads and an entire-heap scan could return the
same rows by filtering. Repeating that scan for each newly live key would make marking
cost depend on unrelated maps and could repeatedly load their payloads.
