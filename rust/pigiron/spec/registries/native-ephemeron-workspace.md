---
id: native-ephemeron-workspace
kind: registry
target: rust
depends: [ephemeron-mark, finalization-native-reachability, native-strong-mark-workspace]
affects: [FINREACH-IDENTITY-1, FINREACH-BUILD-1, FINREACH-MARK-1]
---

# Native indexed projections and scratch for ephemeron marking

Use the [ephemeron marker](../nodes/ephemeron-mark.md) for both native adapters.
The trusted producer binds each snapshot identity to one immutable graph, the
complete identifier assignment, the classifier and the exact input view.
A reused checkpoint name, consumer assertion or equal frontiers do not make
two views interchangeable.
These interfaces compute a closure over the supplied facts.
Authoritative GC must establish projection completeness and the input binding
separately under the [native reachability contract](../nodes/finalization-native-reachability.md).
Membership alone grants no permission to clear or delete anything.

## Source

Preserve full unsigned 32-byte node and conditional record identities.
Use ordered set semantics for roots and strong pairs.
One conditional record ID identifies exactly one ordered owner, key and value triple.
Repeated admission of that identical fact is idempotent.
On conflicting reuse, fail and prevent freezing a partial graph.
Equal triples under distinct record IDs remain distinct records.
Record one incidence under each distinct guard, atomically with the row.
Freezing consumes the builder and leaves no writable handle to the projection.
The immutable source supplies strict successors within the requested range and
checks every conditional row against its guard.
Use indexed seeks without scanning prior rows, unrelated guards or other sources.
A disposable projection can be rebuilt after loss only if the binding, classifier
and canonical identifiers can be re-established exactly.

## Workspace

Keep the memory sets and cursor under one exclusive owner.
For SQLite follow the [strong workspace](native-strong-mark-workspace.md)
publication, exclusive path ownership, schema and error reconciliation rules.
Use an independent application ID 0x50494745 and version 1.
An existing strong workspace cannot be opened as an ephemeron workspace.
The cursor includes a distinct phase for a guard and optional last conditional ID.
Validate the source and workspace identities at step start and again before
changing marks, pending entries or the cursor.
Replace the observed cursor and apply its edit together or leave both unchanged.
If the transaction outcome cannot be established, disable that handle until reopen.
Open the matching workspace with the same immutable source to resume.
An insufficient kernel allowance never probes either source or workspace.
Membership under a matching binding is unavailable until closure is complete.
An unrecognized typed reference is never sufficient evidence of absence.

The generated kernel's logical work excludes source preparation, verification,
workspace setup, native I/O and the membership probes issued after completion.
Qualify those costs separately before using the combined path to authorize GC.
Check zero and short grants, crossing source or workspace bindings, interruption
at every phase, write failures, identical and distinct guards, high unsigned
coordinates and unrooted conditional cycles.
Compare both native implementations against an independent fixed point.

## Native implementation boundary

The native `gc-queries` feature uses the locked, local Rust
`pigiron-ephemeron-mark` package and its `pigiron-strong-mark` dependency.
Both forbid unsafe code and add no foreign library.
The SQLite paths require the existing reviewed native binding.
The browser build does not include these adapters.

The typed builder assigns a positive, checked u64 ordinal on first encounter
and stores it in the low eight bytes of an otherwise zero 32-byte node ID.
Two ordered maps preserve the complete typed name and its inverse mapping.
A typed WeakMap row has one active value per owner and key.
Its record ID contains the owner ordinal followed by the key ordinal in the
low sixteen bytes, preserving both in unsigned big-endian order.
Reject conflicting values under the same pair before freezing.
The general projection accepts full 32-byte conditional IDs from other producers.
On SQLite, roots, adjacency and incidence live in private indexed tables.
The typed name maps remain in memory and grow with the number of distinct nodes.
No guest object or backing buffer body is kept in either map.
An immutable source may be paired with either type of scratch workspace.

The [independent workspace checks](../../tests/ephemeron_workspace.rs) include
a fresh connection for each transition of the 31-step fixed-point fixture.
They check logical work as well as membership.
The [projection checks](../../src/sqlite/ephemeron_graph/tests.rs) inspect the
SQLite query plans for bounded successors and exercise missing and mismatched
conditional companions.
