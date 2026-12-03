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
The native verifier obtains the source bytes with an exact point read and derives a fresh
local fact from those bytes.
Plain format 16 uses the historical inventory point read, which validates the expected head
and layout for each lookup.
Formats 55 and 56 and their consumer invocation tuples use a single native committed
read transaction per attempt.
The reader validates every field of the expected head and the native checkpoint proofs once
before reading the source point and any targets in that snapshot.
The caller keeps the database path bound to the same lineage throughout the attempt,
and distinct committed heads in that lineage must have distinct revisions.

A missing source point has an explicit outcome.
For a classified point, the verifier checks the local role obligations in their
derived order, using an exact object-header lookup for each obligation that needs one.
Equal targets in two roles remain two obligations, and both lookups are metered.
Current-format lookups share validation work and keep independent charges for each point access.
A missing header or an incompatible target kind is reported in the result of the
corresponding role.
Malformed decoded records fail the attempt.
Intrinsic and endowment roles that require no header do not issue a point query.
Dynamic symbol roles probe the exact five-byte metadata record for their identified reference.
The metadata result leaves descriptions, registry agreement, and issuance against the allocation
counter unverified.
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
This single-key operation leaves both databases unchanged.
The [resumable verification pass](native-inventory-projection.md) uses the plain format 16
path to check each staged key and record the result in private scratch storage.
The format 55 and 56 paths are single-source-point diagnostics.

The [native guest fixture](../../tests/projection_guest/header_checks.rs) verifies
a descriptor with separate getter and setter identities.
Adding an unrelated 60,000-unit string to the checkpoint leaves its verification
operation and byte counts unchanged.
A later checkpoint gives the getter an ordinary object header and removes the setter's
header.
After a child process verifies seven keys and exits, the parent resumes, checks the
remaining keys, reopens the scratch store, and recovers both distinct failed outcomes
and the unchecked own-key index obligation.

The [format 55 Symbol fixture](../../tests/committed_point_guest/symbol_metadata.rs) removes or
damages the exact metadata record after publication.
It checks absence, invalid metadata framing, and an oversized value with byte grants just
below and at the five-byte bound.

The [reopened guest test](../../tests/committed_point_guest/verification.rs) checks
the base and consumer forms of format 55.
Two fresh Symbols with the same description have separate identities.
One keys an accessor and is also an operand saved across `await`.
After reopening, a delivery settles the Promise and the guest confirms the saved
operand still equals that Symbol.
The same fixture verifies the identity of `String.fromCodePoint`, a RegExp header,
and an ordinary property whose owner is a Uint8Array.
It compares accessors with separate and repeated getter/setter identities to a single committed
source read, accounting for each target probe and decode and just one set of native proof checks.
It completes with the exact grant in both dimensions and defers with one operation or byte less.

The [million-entry Map fixture](../../tests/vat_wake.rs) reads the expected numeric
marker from the selected value and independently verifies its descriptor owner after
the foreground lookup.
With separate validations per source and target in the previous revision, offline verification
at both 1,024 and 1,000,000 entries charged 20 operations and 51,790 logical bytes and used 630
SQLite VM steps.
SQLite reported zero full-scan steps on point and journal queries, 52 catalog
full-scan steps, zero sorts, and zero automatic-index inserts.
These counters describe the offline check separately from the guest wake.
Sharing the committed read transaction reduced both fixture sizes to 12 operations,
25,945 logical bytes, 332 SQLite VM steps and 26 catalog full-scan steps.
Point and journal full-scan steps, sorts and automatic-index inserts stayed at zero.
The guest's cold bound Map lookup consumed 68 credits and read 7,143 logical bytes
across 134 reads at each size.


## Selected profile 57 BigInt wrapper pairs

For format 57 and its consumer tuple the selected verifier classifies wrapper headers
and BigIntData points. Other families produce source coverage blockers in this profile.
From a header, read the exact owned scalar and object allocation frontier.
From a scalar, read the exact wrapper header and the same allocation frontier.
All reads occur with the source point in the same committed-head transaction.
The source and selected counterpart use the runtime codec and bounded payload widths.
The ownership check records distinct missing-scalar and missing-owner outcomes.
Both outcomes leave the ownership obligation unresolved.
A wrong owner brand, malformed payload, missing or malformed frontier, or an owner
beyond the frontier yields corruption.
The reverse owner and allocation obligations validate the wrapper identity without
creating guest graph edges.
This point evidence does not enter historical projection scratch receipts.

## Selected profile 58 consumer object paths

The native verifier admits `58+consumer-invoke-1` for this selected role proof.
It checks physical layout 3 in the same committed-head transaction as the source,
target and allocation frontier probes.
The pure classifier admits named Heap Value roots that name objects or carry scalar
Values without guest references, own string-keyed data descriptors with object targets,
ordinary headers, and the two BigInt wrapper pair roles.
An own data descriptor verifies its owner and selected target headers and records the
outstanding `OwnKeyIndex` coverage gap.
An object-valued named root verifies the selected header.
Every object named by those paths, including an ordinary header selected by itself,
also checks against the exact committed object allocation frontier.
Self-links have separate role checks and one allocation obligation for the common identity.
The format-aware obligation derivation exposes these identities and checks in deterministic
owner and target order.

Use `HeaderPresent` and `ObjectIssued` to interpret a supported object path.
`MissingHeader` leaves the corresponding obligation unresolved regardless of coverage gaps.
Other source families yield `SourceFamily`, including consumer pins, async frames and
accessor descriptors.
An absent, malformed or too-low frontier is corruption.
BigInt wrapper pair outcomes retain the same meaning as in the format 57 verifier.
This diagnostic supplies selected evidence for the
[native positive-mark projection](native-positive-mark-projection.md).
It introduces no format 58 evidence to the historical scratch wire.

The [native consumer fixture](../../tests/positive_projection58.rs) parks a guest async
function and verifies an explicit named root, a guest-created own data descriptor,
a self-link, and both sides of a BigInt wrapper pair after reopening.
Its checks include exact and one-short byte and operation allowances, stale head and
layout, missing headers, an insufficient allocation frontier, and source coverage gaps
for accessors, scalar descriptors and the pending async family.
