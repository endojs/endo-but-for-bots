---
id: native-ephemeron-workspace
kind: registry
target: rust
depends: [ephemeron-mark, finalization-native-reachability, native-strong-mark-workspace]
affects: [FINREACH-IDENTITY-1, FINREACH-BUILD-1, FINREACH-MARK-1, FINREACH-DISCOVERY-1]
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

## Execution over a borrowed native writer

The format-68 projection acquires one quiescent inventory and keeps it borrowed
during inventory, indexed checks, marking and path queries.
The workspace and the identifier map are private to that borrow.
They cannot be serialized, detached or assigned to another view.
Use the source's backend for the directory and adjacency indexes.
A private in-memory cursor and mark set can serve either backend.

Accept at most one directory point, one verification obligation or one marker
transition per advance.
Before changing private state reserve the entire allowance needed for that step.
A deferred step has no semantic edits.
Once staging starts, an error invalidates the whole private attempt before another
advance or query can see its partial state.
The exclusive borrow serializes checking the prior phase, recording the facts and
advancing its cursor.
A scratch write made by a failed attempt carries no independent authority.

Report attempted source and directory record operations and bytes, the phase
transition and the marker's logical work.
Reserve a single shared directory budget for all reads in an indivisible join.
A cold template site checks Code, one raw descriptor, two four-point Array shapes
and four descriptor/index points including a second raw descriptor read.
The maximum is fourteen lookups.
A segment checks eight points plus at most one Code read.
RegExp validation probes seven points, a registered Symbol probes two and each
other obligation needs at most one.
Use the maximum observed point widths for a successful lookup and cover the
longest synthesized lookup key even for a miss.
The source recheck and phase control cost one operation and one byte per step.

The path report can show a witnessed edge path in this projection.
A missing witness, an unclassified layout or incomplete validation cannot establish
an unreachable target or authorize finalization.
Code decoding, RegExp validation, text comparisons, local relationship indexes,
graph writes and their native storage costs require separate work accounting
before this trial can drive guest-visible collection.
Projection has no automatic role in wake, publication or ordinary delivery.

## Checking the weak references to one target

The borrowed native diagnostic builds a separate target index alongside the
marking graph under the same exclusive owner.
Use the [discovery scopes](../nodes/finalization-indexed-discovery.md) for
all WeakMap keys, WeakSet members, registration targets and unregister tokens.
Include a WeakMap key even when its value is primitive.
A shared registration target and token contributes one locator in each role.
These rows contribute no marking edges and carry no held values.
For this private representation use the interned target ID and a 17-byte locator.
The first byte identifies the role in the order above, starting at zero.
The next eight bytes give the nonzero owner object number.
The final eight bytes give zero for a weak collection and the nonzero cell
ordinal for a registration target or token.
Both numbers use unsigned big-endian encoding.
Reject duplicate pairs, including duplicate insertions of an identical row.
Reject malformed locators before using them.

Freeze with the graph and use strict successors within one exact target.
A seek returns at most one locator or exhaustion, independently of the number
of other targets and the size of an earlier prefix.
Enumerate the typed names of this graph and compare each locator against its
joined source relationship, including owner, role and the exact typed endpoint.
Check ordered progress and total coverage against the count independently
derived from the source relationships.
After marking, distinguish paths to owners from paths to the indexed endpoints.
Exercise a shared key across all roles, a primitive WeakMap value, high fanout,
missing and crossed rows, and roots changed by a sealed edit and rollback.
An unproven path in this format-68 diagnostic cannot authorize a weak edit,
finalizer, or deletion.

Check one typed name or one strict successor at a time after the marker finishes.
During endpoint validation record the maximum logical typed name width W, including
its tag, for this image.
Reserve three operations and 2W + 64 bytes for a name step.
This covers a prior and next name, resolution to a 32-byte ID and a mark probe.
Reserve four operations for a range step.
Charge a 32-byte target ID and two 17-byte locator positions for the seek.
Charge one joined relationship probe with its 17-byte locator and at most two
typed endpoint names, then the nine-byte object name and two 32-byte IDs for the
owner resolution and mark probe.
Use the same logical charge for a miss or failure in a funded step.
These charges exclude internal scratch work as in the writer diagnostic above.
The phase and source check remains separate.
For each role report four unsigned 64-bit counts of references in this image.
Count all rows, those with a witnessed owner, those with a witnessed target and
those with both paths.
Reading these counters costs one operation and 128 bytes plus the source check.
Return no counts until the complete check succeeds.

### Rehearsing a collection without publishing it

A completed format-68 diagnostic may rehearse the first collection in a disposable
workspace against the same immutable input.
Use collection number one even when there are no registrations.
Apply the successor's rules hypothetically, treating exactly the witnessed names
as live for this exercise.
For each unwitnessed weak key remove its membership and, for a map, its value.
Process each registration once at its target locator, consulting the token path
independently unless the two names coincide.
Validate the held record width without reading its body.
A missing owner path retires the registration and its companions.
Retain the held value of a surviving registration, including one that becomes
eligible for a later consumer request.
Never invoke guest code or manage a consumer message queue during this exercise.

Keep proposed changes private and reject repeated point keys across the entire
collection, including identical changes.
Stage at most one relationship at a time, freeze the result and check strict
progress in unsigned space and key order through exhaustion.
Use indexed temporary storage for SQLite so the number of proposed changes does
not determine how many must be resident in the VM.
Discard the entire workspace on error or completion.
The diagnostic can report successful verification, never a set of dead identities,
a writable overlay, or authority to publish.
It supplies no evidence that an omitted root is absent from the authoritative heap.
