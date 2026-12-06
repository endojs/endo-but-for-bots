---
id: native-indexed-publication
kind: decision
status: convention
affects: [IH-DLV-ROLLBACK-1, IH-ACC-PROFILE-1, IH-PUB-ATOMIC-1, IH-PUB-RECONCILE-1, IH-PUB-OUTBOX-1, IH-WAKE-POINT-1, IH-WAKE-ACCOUNTING-1, IH-WAKE-RELEASE-1, IH-MAP-TRACE-1, IH-MAP-FORMAT-1, IH-MAP-PUBLISH-1]
sources: [ironhorse-baseline]
---

# Publish an indexed native Map through the delivery consumer

## Decision

Exercise the [publication vectors](../registries/native-indexed-publication-vectors.md) on
disposable native histories only.
Use SQLite application ID `M4P1`, schema 38 and signature `IH-M4P-1/<profile hex>`.
The profile binds the complete M3 catalog and trial limits, a distinct indexed domain, strict
compiled initializer and admitted slot and chunk ceilings.
Use 16,000,000 slots and 512 MiB of chunks as in the eager control.
Keep M3's own 1,000,000 slots and 256 MiB untouched.
Use the pinned native consensus and delivery features, meter 10 with the existing U1 byte-copy
and Number operation charges, and M3 default group limits.
All admitted state-changing deliveries remain metered.
A trusted precompiled strict initializer may populate only a private fresh fixture after
lockdown, before its first checkpoint, with no external effects.
Its source is chosen before admission and bound to that history.
Require successful quiescence with no output and no remaining jobs.
Keep startup, initializer work and storage verification separate from delivery receipts.
Use the original numeric budgets for comparable observations.
The measured root failure remains open.

## Alternatives

Changing M3T1 in place would make earlier checkpoints ambiguous.
Running a second private state machine for the index could commit effects independently of the
original state transition.
Keep the single verified checkpoint and consumer journal.
This experiment admits exclusive writable SQLite ownership for the whole attachment.
Live independent WAL readers remain on the M3 route.

## First implementation slice

Use the actual trusted delivery consumer with a fresh, disposable indexed publication history.
Cover one cold fixed-width Number hit and miss per group across both sizes, committed byte
output, a failed second input with private replay of the accepted first input, checked
publication, and acknowledgement loss recovery.
Exercise one bounded Map replacement in the prefix rollback fixture to expose stale overlays.
Use its separate edit budget for that fixture and keep point-only write-attempt assertions on
the hit and miss vectors.
Boot, seed and fully validate the fixture in an explicit preparation process.
Close that process before a measured wake and choose the probe independently of seeding.
Bind any host seeder or admitted setup program into the experiment declaration.
Keep setup and full validation off the wake path.

This first slice supplies partial M4 evidence.
Identity keys, committed pin recovery, pin roots, exact maintenance, wider mutation and cursor
coverage, and the remaining wake accounting controls retain their own gates.
The complete IH-WAKE-RELEASE-1 witness needs both committed output and committed authority.

## Admission and ownership

Use a fourth, explicit adapter store mode with a distinct versioned discriminator and exact
schema/profile tuple.
Mode selection must be exhaustive at adapter and snapshot entry points.
Keep IRON and M3T1 schema 38 and the converted M4T1 pilot on their historical routes.
Give the successor an explicit create-only empty-store bootstrap and an existing-only writable
open.
Neither operation converts M3T1 or M4T1.
Keep the existing IRON-to-M4T1 offline conversion as independent evidence under its current
cursor restrictions.
No upgrade in place or reverse conversion is claimed.
Prior to activation rollback is selecting the retained original path and discarding the
disposable candidate.
After accepting successor inputs, retain the candidate or use an independently qualified
reverse conversion or an authorized source-and-input replay.

Reserve a fresh candidate path without clobbering an existing path.
Initial committed state binds the profile, geometry, index generation, empty pins, frontier
zero, empty outbox and boot program's exact binding.
Build the indexed seed through an explicit bootstrap payload or a private builder feeding one
verified bootstrap transaction.
The first slice may use an offline resident seed to derive that payload.
Bootstrap accepts a fresh history and an authenticated fixture, never a supplied existing
publication history.
Stamp the discriminator only in the transaction that creates the complete initial envelope.
Make reservation and failed-create cleanup ownership-safe.
A failed or interrupted bootstrap may leave a private disposable file.
It must never create an apparently initialized history from a partial bootstrap.
Existing open refuses an absent file, foreign stamp, wrong schema, program, meter, capacity or
signature, mismatched epoch/token/frontier, and required index schema or generation damage.
Do bounded admission before persistent DDL, pragma restamping or repair, and repeat the
critical checks under ownership.
A touched record must pass point validation before use.
Complete validation belongs to seed admission or an explicit offline operation.

Use SQLite EXCLUSIVE locking for the successor and acquire ownership via an empty IMMEDIATE
transaction before attaching the VM.
Keep this same connection alive through all private reconstruction and the final checkpoint.
Bind residency to its exact committed epoch/token and hold at most one writable record-backed
session for it.
Use safe Rust shared ownership and interior mutability at the adapter boundary, with disjoint
read and write borrow scopes.
Exercise a second writer while the owner holds this lock.
Qualify independent fresh-process reopen after owner close or terminated-writer recovery.
M3T1 keeps its separately supported WAL reader behavior.

Read and verify the existing journal mode without switching it on the existing-only route.
Perform bounded logical admission before any schema setup or repair, then repeat checks once
ownership is acquired.
SQLite recovery side effects are a separate observation on admitted copies.
Use SQLite's established durability settings and declare the supported path and sidecar model,
including which aliases were exercised.
Qualify clean-copy refusal independently of recovery.
Refuse unsupported portable images and generic checkpoint or migration entry points before
mutation.
Bind the indexed format and the delivery accounting profile independently of the
backend-independent guest receipt.
Admit only the declared narrow program and schema.

## Session and publication

Route the writable successor consumer's startup, explicit abort, failure reset and successful
prefix reconstruction through the same profile-aware indexed StoreSession attachment.
Control reads check profile/head/frontier/token around attachment without enumerating
undelivered batches or retained pins.
Check the expected head before restoring any bodies for replay.
Use bounded root and section access, sparse attachment and dirty tracking rather than reusing
the eager baseline's small-state, free or arena inventory.
Preserve laziness of code and ordinary state where required by the wake envelope.
Validate each selected row and referenced incarnation.
A store fault aborts the delivery rather than returning undefined.

Continue using the ordered M3 journal and per-input receipts.
B-only fuel/quota failure restores the committed base and replays the already accepted prefix
privately if replay is the selected mechanism.
Replay compares completion, exact output, pin deltas and accepted fuel/receipt values.
Replay the frozen accepted inputs with their admitted logical limits and dispatch ceilings.
Use the existing private replay policy for operational deadlines and cancellation, which are
live admission or runtime controls rather than replay inputs.
Predeclare independent caps for journal inputs/bytes, provisional outbox and pins,
attach/replay accesses and expanded bytes, scratch, guest work, and repeated attempts.
Derive the host recovery reserve from bounded attachment and admitted work.
Measure it independently from guest fuel.
A replay mismatch invalidates the unpublished group.
Preserve the original timeout/cancel, operational failure and known publication failure
classifications.

Publish with the existing verified checkpoint seam and one SQLite transaction.
The current indexed checkpoint already accepts a publication argument internally.
Generalize its hard-coded pilot signature and add explicit successor bootstrap admission.
Skip empty Map retire and update calls before entering the collection writers.
Keep bounded slot projection work for dirty pages.
Opaque transfers and selected bodies must
remain separately accounted.
Recheck epoch/token and expected publication head under the write transaction.
Commit dirty Map rows and headers, slots and execution state, admitted profile, ordered input
digest, frontier, immutable outbox and consumer data.
A Map row mutation updates both lookup paths in that transaction.
In the later authority slice, bind ordered typed requests and canonical pin deltas to the
versioned transition digest using domain-separated encodings.
Bind each accepted raw receipt and the accepted input outcome to the ordered digest.
The checked whole receipt is derived from the frozen raw convention.
Keep only proof and outbox under the existing M3 retention policy.
Include a committed head/token and bind the frontier through checked metadata.
Preserve the latest proof even for a zero-output batch and use the existing occurrence
identity shape, committed heap token plus emission ordinal.
Update the lazy backing and clear dirt only after confirmed comparison-and-commit.
Read-only Map work attempts zero collection staging or writes including empty batches routed
to writers or per-Map generation updates.
Keep the store-wide commit-generation fence in publication control metadata and label its
costs explicitly.

Known failure or explicit abort discards all provisional effects and authority changes.
Unknown post-submit outcome freezes execution, dispatch, pin resolution and disposition until
a settled writer plus authoritative proof excludes or confirms the attempt.
A read of an unchanged head while the writer could still commit is inconclusive.
Loss of acknowledgement must recover both outbox occurrences and the newly committed pin with
their original identities.
Disposition uses the same expected-head discipline and retires only output.
Use the latest proof under the exclusive-owner rule for acknowledged and ambiguous comparison.
Validate both its transition digest and relationship to the current metadata.
Use a unique pending-marker index maintained atomically on publish and disposition.
The historical M3 marker check ranges over pending batches and tests a prefix of their encoded
payload.
That query cannot supply successor bounds.
Recover the selected output batch by its exact committed-head key.
Reserve ordered backlog enumeration for a separate consumer operation.
A consumer may cap backlog admission but cannot silently discard pending output.

## Committed authority

Use the existing trusted consumer boundary and add a typed owner-authorized pin binding.
The minimal trial can bind a candidate selected by the admitted fixture script through a
dedicated host staging seam to a consumer-supplied fresh pin identifier in that input.
Only an admitted request can create a pin.
Stage a typed referent separately from emitted bytes and journal its logical identity.
No raw slot number, guest bytes, return value, generic consumer transaction data or VM
store-attachment LazyPin conveys authority.
Reject a second or absent selection if the input requests exactly one.
Check realm/consumer scope, quota, request shape and selected reference kind before binding.
Validate that the value is a live reference in the current group view.
Cap per-input and per-group staged pins and mapping size before taking effect.
Use domain-scoped handles and checked incarnation or an equivalent no-reuse invariant.
Conversions and physical relocation must preserve identity.

Atomically persist the binding and its strong-root edge with the publication.
An authorized follow-up resolves the current committed binding by its handle from a bounded
seek, checks scope and incarnation, and materializes the exact guest object with no Map
lookup.
A dedicated fixture can compare it with a separately retained alias using identity comparison.
Keep that alias absent in the pin-only reachability witness.
Uncommitted or unknown outcomes yield no usable authority, and same-shaped objects cannot
satisfy the identity check.
Keep pending output bytes reference-free.
Pin lifetime is independent of output disposition.
Release, if implemented, is an independently authorized expected-head transition that revokes
the mapping and root together.
Otherwise declare the fixed trial count and lifetime explicitly.

Exact GC at the clean committed boundary must include authorized pin roots and visible indexed
edges of marked owners.
Deleted and retired generations contribute no edges.
If root serialization requires scanning all pins, use an explicit GC enumeration and a bounded
on-open lookup, or choose a fixed experiment cap and account for it openly.
Slot relocation and reuse must not retarget pins.
Retain the current exact collector and compare weak outcomes to the same-profile resident
oracle.
GC work is permitted to scale with live tracing.
No wake path may invoke it.
Do not introduce implicit finalizer delivery or optional physical deletion.
If the existing collector entry point cannot publish its result without bypassing the consumer
gate, define the clean-boundary maintenance transaction and its recovery semantics before
claiming the GC evidence.
Do not treat a generic legacy checkpoint as that transaction.

## Exact emit and accounting

Use the existing entitled byte-view emit, one staged record per wake.
The hit supplies exactly the unsigned marker's four little-endian bytes.
The miss supplies one zero byte.
Copy only the view span at emission and stage immutably in order.
Confirm through the committed outbox before handing a record to the consumer dispatcher.
Retrieval by pin is separate from emit and adds no search.

Keep the old raw/whole conventions and byte-copy charging points unchanged.
Bind the successor's logical Map charge schedule and pin authority price or explicit host-only
charge into the admitted profile.
Resource quota failure occurs before a visible effect and rewinds attempted staged output and
pin state.
Price logical work independently of SQLite latency, pages, caches, recovery, retained debris
and physical cleanup.
Measure index and other host work from before open through WAL/close, including retry and
selected-byte expansion as separate counters.
Freeze fixed independent budgets for root/entry, body, pin and control records and bound WAL
as called for by IH-WAKE-ACCOUNTING-1.
Use complete loaded programs and a standalone marker oracle to evaluate the vectors.

## Temporary attachment limits

The first M4P1 experiment retains the interpreter's ordered free stack, small sections and
Map header inventory while testing sparse object bodies.
Bound the free stack at 4,096 indices, or 16 KiB of four-byte identifiers.
Cap small state after Map partitioning at 1 MiB and the indexed header inventory at 64 Maps.
These are temporary admission limits for a single-Map fixture with small boot state and
no explicit collection.
They provide separate finite bounds on three eager operations until all three support
sparse access.
Check them before accepting bootstrap or publication and refuse oversized attachments.
A failed publication must leave the prior history recoverable.
Check boundary and one-over cases independently of the numeric matrix.
These limits do not change the original work budgets or establish a production capacity.

The trial reserves 64 KiB for the consumer's opaque transaction cursor, independent of
the outbox, and 512 additional bytes for metadata framing and the fixed proofs.
Use the same limit at creation, publication and disposition.
Refuse over-limit cursor data before consuming a live journal or changing durable metadata.
Cap a batch at the existing default 4,096 output records and 128 MiB of copied bytes.
Read the single submitted batch by its committed identity during reconciliation.
Confirm its proof and output bytes against the request before clearing uncertainty.
Require absence for a zero-effect transition or the disposed batch.
The transaction control and outbox caps apply separately from the measured wake budgets.
The trusted seed runs under a temporary ceiling of 2^30 dispatches to contain a runaway
fixture and the existing maximum whole fuel bound.
