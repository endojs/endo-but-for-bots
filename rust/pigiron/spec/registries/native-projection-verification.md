---
id: native-projection-verification
kind: registry
target: rust
depends: [native-inventory-bookmarks, native-projection-facts, native-projection-targets, native-reclamation-frame-slot-candidates]
affects: [RECLAIM-BOUNDS-1, RECLAIM-COMPAT-1, RECLAIM-RACE-1]
---

# Native SQLite verification of one source point

The caller supplies an original typed key and an exact committed head.
The entry point is `sqlite::projection::verify_point(source, expected, key, budget)`.
The native verifier obtains the source bytes with an exact inventory point read and
derives a fresh local fact from those bytes.
The lookup validates plain format 16, the native layout and every field of the head.
The caller keeps the database path bound to the same lineage throughout the attempt,
and distinct committed heads in that lineage must have distinct revisions.

A missing source point has an explicit outcome.
For a classified point, the verifier checks the local role obligations in their
derived order, using an exact object-header lookup for each obligation that needs one.
Each lookup validates the same expected head and layout.
Equal targets in two roles remain two obligations, and both lookups are metered.
A missing header or an incompatible target kind is reported in the result of the
corresponding role.
Malformed decoded records fail the attempt.
Intrinsic and endowment roles that require no header do not issue a point query.
The verifier does not read a callable's code or another object's outgoing edges.

Independent coverage gaps record an uncovered source family, unresolved agreement
with own-key index records, an unexamined prototype chain, or the unresolved header,
layout, and membership of an async frame slot.
A successful header check supplies only the result for that local role.
It supplies no transitive coverage or reachability judgment.
The source may advance after verification.
Only the supplied head is described by the result.

The operation and byte allowances cover native reads and classifier input, including
the supplied key, the entire admitted source value and all repeated header probes.
A referenced heap header can materialize at most the 25-byte format bound.
If the remaining value grant reaches that bound, a longer stored header is reported
as corruption without copying its bytes.
If the remaining grant is smaller, a longer stored header defers without copying its
bytes.
The reported native statement counters include work before errors and deferral.
A short grant returns a deferral without retaining partial evidence.
A later attempt starts at the same explicit source key with a new grant.
There is no scan, durable cursor, or modification of any database.
