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

### Qualifying the separate guest job

Exercise CLEANUP69-CALL-1 and CLEANUP69-DRAIN-1 on an unpublished memory fixture.
Use a fresh delivery after preparing the candidate edits, with an empty promise queue.
Keep the guest callback, held values and mutations in the real VM.
Use the two proposed order indexes to select one registry, check the selected
companions against the current delivery and consume before entering guest code.
Only the fixture can install the proposed rows, and it must discard its group.
A fixture that stages these rows on the older layout must never publish them.
Check that a throw ends synchronous selection, queued reactions run afterward,
and an insufficient budget restores both the guest state and the eligible cells.
Repeat the call with sufficient fuel and compare to a fresh uninterrupted delivery.
These checks cover job execution in isolation, without qualifying the writer layout,
history authentication or a public entry on any existing profile.

### Checking materialized lexical declarations

A surviving closure may be the only path to a weak target through a lexical binding.
Reading the bindings that happen to remain cannot prove that every declared binding
is represented.
For ordinary materialized function bodies and lexical blocks, derive the expected
declarations from the verified creation path of each closure.
Match the corresponding persisted scope position, binding name and mutability.
An uninitialized binding still needs its cell.
A free use of a name does not prove that the name is declared in any captured scope.
Script-level declarations use the existing global and lexical rules.

Reuse the verifier's shared paths instead of copying every ancestor list per function.
Advance by one scope link or one declaration, accepting no negative conclusion from
an incomplete check.
Exercise a binding retained only by an inner closure, removal or substitution of
that binding, a free global, an unrelated declaration and nested shadowing.
These checks alone do not establish completeness for other kinds of scope.

### Rechecking a later collection

Use a distinct successor decoder for the private candidate image described by
CLEANUP69-RECORDS-1.
Keep the format-68 inventory and all existing provisioning boundaries unchanged.
Join every registration ordinal with exactly one frame and held point, the optional
token marker, and, only for cleared frames, exactly one row in each eligibility order.
Cross-check the owner, ordinal and clearing position in every direction.
A prior clearing must be positive and no greater than the last sealed collection.
Reject duplicate or orphan roles even on owners that marking will not reach.

A pending registration contributes a strong edge from its registry to its held
value and a weak incidence for a retained token.
It has no target incidence.
Visit earlier eligible cells in vat order after processing current weak targets,
including pending cells without tokens.
At the next collection retain the original clearing position, independently remove
an unwitnessed token, and retire every companion of an unwitnessed registry.
Check the next ordinal before attempting discovery, including for an empty image.
At the maximum ordinal reject another collection without staging a change.

Check a second collection with both active and pending registrations, a newly
unreachable target, tokens and owners losing their last strong paths, and a
held value that alone keeps another registration's target alive.
Reject a missing or crossed index and changes to previously established clearing
order, even if the replacement records agree with each other.
Local reciprocal checks alone cannot detect the removal of a whole registration.
Compare current eligibility with independent evidence from the preceding successful
edits before admitting it as history.
Neither a private candidate nor any supplied test data grants writer authority.

### SQLite eligibility history

Keep a trusted, transactionally maintained record of pending cell locators and the
last successful GC ordinal on the same SQLite connection as the candidate writer.
It is independent of the guest-addressed eligibility records used as input to a scan.
Do not reconstruct history from those records on reopen.
Represent the collection, ordinal and owner with full unsigned big-endian words.
Require unique registration ordinals, a vat-wide ordered key and an ordered key
for each owner's range.
This record includes no callback or held value.

Accept only the strict point order emitted by the engine's frozen edit stream.
Validate one corresponding vat and owner edit per changed eligibility, checked
against the prior order for removals and the next collection for insertions.
An insertion cannot reuse an ordinal being removed in the same collection.
Retain an unchanged pending cell without rewriting it.
Use bounded indexed probes and private disk-backed staging for changed locators.
Never enumerate all pending rows to check a small update or seek one owner.
Rollback the call on a late source error, duplicate, mismatch or invalid ordinal.
The caller controls the outer transaction and publication.
An exact consumption or unregister removes one pending locator in that transaction.
Qualify successful reopen, outer abort, a failed call after earlier sealed work,
and indexed successors after removing the cursor.
Reserve these tables for successor qualification and its eventual layout.
Never install them when opening a historical checkpoint.

### Unregister during a cleanup delivery

Qualify CLEANUP69-CALL-1 with one delivery view shared by selection, guest
unregister calls and the subsequent FIFO drain.
For each matching token, distinguish an active registration from one already
cleared by GC.
Check the active companions as before.
For a cleared registration check the exact owner, token, ordinal, clearing order,
both eligibility records and held length against the current view.
Remove the pending locator together with its companions without reading the
held body or seeking a former target.
Never accept a cleared frame in an ordinary profile-68 delivery.

Exercise interleaved owners, a new active registration, a later callback that
throws and a reaction that unregisters a pending cell.
Check the strict successor immediately after removal, the absence of a speculative
seek at the callback limit, and rollback followed by exact-budget replay.
The memory attempt records only removed locators for rollback.
Beginning a cleanup must not copy the pending index or enumerate other owners.
Use only disposable groups for these mixed images until successor admission.

### Qualifying the native successor before activation

Exercise the exact CLEANUP69-TUPLE-1 Script header, source digest, manifest,
schedule and verified instructions independently of checkpoint provisioning.
A standalone compiler or artifact reader must confer no installation or execution
authority on a historical store.
Keep default execution and all historical format mappings unchanged.

For CLEANUP69-INPUT-1 use separate typed payload codecs for collection and cleanup.
The consumer chooses the envelope and stores its own log.
A valid cleanup payload carries the entire positive unsigned callback limit.
A zero in a directly constructed input must still be rejected before execution.

Exercise the same typed entry points on both native writers.
Check the exact checkpoint tuple before acquiring eligibility history, even for
a zero limit or an empty budget.
A historical writer must remain usable with its original publication rules
after either call is refused.
The caller provides only the exclusive group, input and fuel.
On the first vat-wide hit, check the frame and reciprocal indexes without
probing the held companion.
The first owner seek must select that same cell.
For both callback and held value, pay the framing charge before probing the
record length and the full payload charge before fetching the record body.
Use a length-only query on SQLite even for a callback that fits on one page.
Resolve eligibility from that writer for every input, including an ordinary
Script that can unregister a pending cell.
Compare these calls across publication and reopen with a continuously bound
writer, including failed inputs and retries.

Repeat the mixed-owner cleanup vector on file-backed SQLite.
On a disposable writer stage candidate points and independent eligibility history
in the same SQLite transaction.
Use that writer for every ordered seek, unregister and exact removal.
Use the ordinary delivery savepoint for callback effects, index edits and outputs.
Compare memory and SQLite fuel, output order and remaining registrations.
Verify that short fuel restores the earlier staged GC and permits exact replay.
Discard the outer transaction and reopen the original image to check isolation.
This exercise grants no historical store the right to publish successor records.
Also exit a child process after guest execution and before outer publication.
Check the original head, guest state and outbox after reopen.
Replay from the committed base and compare the same fuel and ordered effects.

### Logical collection fuel

Use CLEANUP69-FUEL-1 independently of the diagnostic I/O grants.
One attempt owns a checked balance throughout preparation, marking and clearing.
Debit one unit before each logical successor, including the terminating miss,
and one unit before a membership check or validation probe.
For a selected inventory point charge the logical value width in a single debit
before copying its payload, including a logical packed Set mask.
Charge the same logical width for an exact payload reread.
For an active or previously cleared registration, charge a separate validation
unit before checking the reread frame against the verified relationship.
A verified Code cache hit discharges the same probe and payload debits as a miss.
One relationship-family successor locates the next validation obligation.
A hit pays a separate unit for validating it.
Each continuation step for a capture, prototype walk or class plan pays one unit.
Charge each typed graph fact once on submission, independently of its fan-out
to backend indexes.
A length-only probe pays for the probe alone.
Reserve each directory debit in order, before its corresponding work.
Commit those debits on success or failure, preserving the balance immediately
before a refused debit.
If the I/O grant instead defers a probe, discard its provisional debits along
with the unaccepted result, even after a body read or a terminal miss.
Count the actual I/O work on each attempt.
At inventory start use the directory bound for zero key and body widths plus
the projection phase check.
This covers the fixed probe count and minimum packing overhead.
For an unknown width, double only the byte allowance on a deferred inventory
step and retain the larger allowance for later inventory steps on this view.
Stop if the work counter has no larger representable grant.
Do not retry a failed debit, malformed point, or operational error.
A logical phase boundary occurs once per accepted step or terminal failure,
regardless of the number of private reads needed to establish widths.
Compare a direct read with a deferred read followed by an advancing grant at
exact fuel and one unit short, including packed points and the terminal cursor update.
Charge one logical installation for each projected fact and for each changed
clearing or eligibility row, even when several changes form one atomic edit.
The input debit includes the collection ordinal edit.
In the marker, discovery inserts a mark and a pending row and completion removes
a pending row.
Charge each of those changes before applying the transition.
The private cursor, backend work counters and physical table partitioning add no fuel.

When a debit fails, stop before doing the corresponding work and preserve the
remaining balance from immediately before that debit.
Discard partial scratch, including any tentative indexes, on every failed attempt.
The read-only qualification path uses advancing internal grants and starts with a
fresh balance on every replay.
Compare both stores at the first debit, a payload boundary, marking, clearing,
one credit short of completion and exact completion.
In the qualification harness record each accepted debit width, in order,
from input admission through completion of the prepared stream.
Keep provisional directory charges out of this transcript until accepted.
Compare the whole sequence across memory, SQLite, adaptive inventory grants,
and repeated short grants during discovery, including a second collection
over earlier staged eligibility.
A one-credit-short run must have the exact successful prefix and no prepared edits.
Do not retain a transcript in the production engine.
A diagnostic result cannot authorize publishing the candidate or releasing outputs.

### Internal grants after marking

One private cursor borrows the completed projection and owns its scratch until
the last ordered read succeeds.
Reserve one operation and one byte for the phase and source check.
If either dimension cannot cover the remaining step, keep the cursor, scratch
and logical fuel unchanged.
Admit the complete phase allowance before making any probe or edit.
Report the reserved work even on error and abandon the entire cursor on failure.
The exclusive call supplies advancing grants until completion.
There is no consumer-visible suspension or resumption.

Start with one clock edit.
Advance one verified name, one reverse locator or one terminal miss per discovery step.
A target's fanout never multiplies the grant.
Then visit one previously eligible cell or the terminating miss per step.
Allow two directory lookups for the registration frame and held width.
Use the largest inventoried key or the 17-byte cell address, whichever is larger,
since a seek can encounter a longer predecessor or another partition's first key.
Allow the largest active frame, without transferring the held value.
Reserve the relationship checks and at most five scratch changes for one cell.
Finally read one ordered edit or the terminating miss, checking strict advancement
and the remaining count.
Reading already charged scratch changes adds no logical fuel.
The separate unmetered first-collection diagnostic rehearses history only after
this validation finishes.

Use the following conservative allowances, in addition to the phase check.
All sums and products must fit the work counters.
Let K be the larger of 17 and the longest inventoried key, and W the maximum
verified typed name width used by the reference check above.

- A directory lookup D reserves 18 operations and
  `19 × max(26, K) + 4K + 827` bytes.
  The inventory successor uses 15 operations, 19 key widths and 511 framing bytes.
  The directory adds three operations, four key widths and 49 framing bytes.
  The remaining 267 bytes hold a maximal active frame with two 130-byte identities.
- Frame an edit with 18 bytes for space, length, key-independent operation tag
  and body length.
  The largest put combines a 17-byte cell address and a 144-byte cleared frame.
  The longest deletion key is a 148-byte token-index address.
  Thus a framed edit fits 179 bytes, including for a retained maximal token.
- A relationship reserves two D lookups, two membership checks at two operations
  and W + 64 bytes each, five operations and 4W + 128 + 2 × 267 bytes for the
  three join probes and two frame validations, and five edits at 179 bytes each.
  Add this allowance to the name or range step above, even for a miss.
  For a prior eligibility step add it to one seek and 41 bytes for a presence
  tag, previous order, owner and next order.
- Clock staging uses one operation and 49 bytes for the framed 23-byte key
  and eight-byte ordinal.
  An ordered read uses one operation and 336 bytes for the nine-byte address
  header, previous key and a framed edit.
  Reject oversized columns and combined payloads before copying a scratch row.

### Installing a metered collection in the private writer

Use the same metered traversal for measurement and tentative installation.
Only a complete traversal can yield a frozen ordered stream of proposed changes.
Validate strict key order, row count and exhaustion before exposing it to the writer.
Keep SQLite scratch on disk.
Stream bounded edits without retaining a second list of changed points in the VM.
The stream stays private to the exclusive call that prepared it.
No caller can submit its own edits or move a prepared result to a different writer.

For memory installation, use the frozen point index itself for reciprocal
eligibility probes.
Validate each changed vat locator against the exact owner edit and the unchanged
prior history, and exclude unmatched owner edits before changing history.
Stage one bounded point at a time in the private delivery.
Each validation step may inspect its current edit, its exact reciprocal edit
and the three prior history indexes for one ordinal.
Never accumulate a second map or vector of all changed eligibility pairs.
Once all fallible checks and staging finish, apply one validated registration
at a time with its inverse for group rollback.
Seal one delivery point at a time, updating the inventory and overlay together.
Keep the writer exclusive throughout and advance the completed input count only
after the last point.
A late staging failure must preserve the prior history, input position and outbox.
Test the last point of a high-fanout collection and replay with exact fuel.
Repeat on SQLite after updating independent eligibility history in the delivery
savepoint, checking both the logical points and the history after rollback.

On the exact quiescent source, account for the ordinary input position and GC
ordinal separately.
Stage the point changes, clock and matching eligibility history as one delivery.
A successful empty GC still advances both positions.
A refused debit or exhausted ordinal advances neither and preserves earlier sealed
inputs and their outputs.
A failure during installation rolls back the delivery when possible.
If the store cannot reestablish the earlier view, invalidate the group.
A second collection must consult the resulting writer history and all later
registration edits, including consumption by a separate cleanup input.
Never derive the history from a rescan of the candidate rows.

Use disposable writers for historical rehearsals and the private qualification path
below for native successor publication.
Reject attempts to publish even an ordinal-only change through a historical format.
Exercise short fuel, exact replay, a later collection, independent cleanup,
an empty result and outer discard on both native backends.
Verify that GC invokes no guest code and that the consumer controls cleanup.

### Persistent eligibility storage before guest activation

Qualify the physical layout independently of the guest provisioning gate in
[CLEANUP69-TUPLE-1](../nodes/finalization-native69-cleanup.md).
Use explicit SQLite layout 6 only on a fresh lineage.
Keep the existing packed mask, weak membership, weak payload and held-value tables.
Route Heap prefixes 23 and 24 (hexadecimal) into the indexed registration table
alongside owner, frame and token records.
Exclude both prefixes from the ordinary record table in this layout alone.
The maximum token key still determines that table's key bound.
Keep history independent of these logical points.
Use the clock, ordered pending entries, owner index and empty-between-calls delta
defined by the eligibility history writer.
Validate their schema and clock bounds on reopen with bounded index probes.
A complete comparison of pending entries with the logical points belongs to the
source proof and must never run implicitly on a normal wake.
An uninitialized head cannot have point, outbox or history rows.
A historical opener must reject layout 6 and an explicit layout 6 opener must
reject earlier files without changing them.

On memory writers record the inverse edits to the independent history across
successful calls in the same group.
A failed attempt leaves the prior undo record unchanged.
Outer discard restores the original clock and pending locators, including cells
consumed by cleanup after a successful collection.
Keep the undo record proportional to changed registrations.
Exercise these boundaries independently of VM activation or any public admission
of profile 69.

### Binding saved Code to the registration writer

For FINREACH-COVERAGE-1 and CLEANUP69-TUPLE-1 derive the exact Script profile
from the borrowed registration writer before projecting any point.
The active format uses profile 68 and the cleanup successor uses profile 69.
Both share the v34 value and intrinsic encodings.
Code bytes, artifact identities and source digests are profile-specific.
Check even unreferenced Code in the inventory under the selected profile.
Carry that selection through grant joins, class plans, closure sites, templates,
suspended async functions and generators, including cached Code rereads.
Reject the other profile even when its source, manifest and instruction stream
would otherwise agree.
Require an independent history when preparing collection on the successor.
Never select a profile from an artifact or from the mere presence of a history.

Before activating the public tuple, exercise newly compiled successor programs
on fresh private memory and layout 6 writers.
Verify identical collection fuel and logical edits, with separate controls for
crossed Code and prior format interpretation.
Refuse publication through the ordinary commit entry point on these private writers.
Use the distinct qualification path below for durable restart tests.

### Ordinary unregister between collection and cleanup

For CLEANUP69-HISTORY-1 bind ordinary Script delivery and its FIFO reactions
to the same current eligibility history used for cleanup.
An unregister may remove both active and pending registrations for one token.
A failed delivery must restore all of them and discard its own queued outputs.
An exact replay must leave earlier sealed inputs intact, remove both order rows
for each affected pending registration and leave unrelated pending cells eligible.
Check both scopes against the next GC and the next separate finalizer call.

### Registration changes at the publication boundary

For CLEANUP69-RECORDS-1 compare the base checkpoint with the final private view
of the whole group.
Check each changed registration against its owner, issued identity, held width,
token row and both eligibility indexes using bounded point reads.
Preserve the callback, held value, active target and any retained token identity.
A clearing may discard a target, and any GC may discard a token.
Neither operation can restore a discarded identity or move an earlier clearing
to a different collection.
For a new clearing require an ordinal after the base clock and no later than the
final clock, allowing several collections in one group.
A clock edit must advance even if no registrations survive.

Derive the two expected index changes from the frame transitions.
Independently decode the changed vat and owner rows in both views and require
the same changes in each scope.
Include deletion of a previously pending registration and reject a changed index
without the corresponding frame transition.
A registration first cleared and then removed within one group can leave only
tombstones in the final overlay.
An unchanged clearing with a newly discarded token keeps its original indexes.
Never read the held body to check an eligibility locator or enumerate unrelated
registrations during this check.
These structural checks complement the independent history in CLEANUP69-HISTORY-1.
They cannot establish liveness or authorize publication by themselves.

Before accepting the private writer's candidate, compare its collection clock
and each changed registration ordinal with the same writer's sealed history.
Use an exact ordinal lookup, including for deletions and active registrations.
A coherent replacement of both indexes and the cleared frame can still cite
the wrong clearing collection.
A coherent removal of all companions can still omit a pending callback.
Reject both cases even when the structural checks pass.
Check the reverse direction as well.
An independent history removal without a corresponding registration edit must
fail even when the writer stages no logical point changes.
Track changed addresses within the writer's rollback boundary.
On SQLite verify that the ordinal query uses the unique pending ordinal index
and that reopening compares the history clock with the logical GC ordinal.
This incremental check assumes a previously certified base and that only sealed
GC, unregister and consumption operations can edit the independent history.

### Durable qualification before public admission

Exercise CLEANUP69-ROLLBACK-1 and CLEANUP69-HISTORY-1 through a separate native
test entry point for committing a profile 69 writer.
Require a quiescent group, a bound independent history and the normal publication
checks against the base and final private view.
Use the same transaction, publication marker, frontier and outbox as ordinary
publication.
Preserve opaque consumer metadata as specified by the
[checkpoint store](checkpoint-store.md), independent of guest invocation support.
Never admit profile 68 history through this path or reopen a layout 6 lineage
under a different format.
Keep the trial outside release provisioning, transfer and consumer invocation.

After publication bind the next group to the committed history, including an
empty pending set with a nonzero collection clock.
On the memory store, transfer the history and its undo record with an unsettled
publication until the outcome is known.
On SQLite, reopen the stored history with the same transaction as the heap.
Neither replay nor a fresh process may reconstruct pending callbacks by scanning
the guest heap or rerunning collection.
Reading the published head must not run callbacks.

Compare the exact logical points, fuel charges and ordered outputs against a
single uninterrupted group after each input.
Publish between GC and cleanup, between limited callbacks, and after consuming
the last callback.
Abort a group after unregister and callback execution, then reopen and replay.
Verify that the earlier committed batch remains intact and that failed cleanup
leaves no output or consumed registration.
Compare the two choices after dropping a registry's last guest reference.
Calling cleanup directly can still run its pending callback.
Calling GC first must retire it without guest execution.
Exercise process loss immediately before publication and after the transaction
commits but before acknowledgement.
Reconcile the chosen revision before replaying any input or releasing its batch.

### Opt-in native writer qualification

With `native-finalization`, repeat the durable checks through ordinary group publication
and the consumer-facing [native calls](../nodes/finalization-native69-cleanup.md).
Exercise both stores from outside the crate so test-only selection and index helpers
cannot satisfy the public contract.
Use a separate SQLite connection after publication and compare exact fuel with memory.
Require the original output ordinals after an aborted cleanup and a successful retry.
Try selecting a fresh lineage and publishing before provisioning the first compartment.
Reopen, check empty cleanup, then provision multiple compartments and collect.
An unclassified root must stop collection without advancing its clock or input position.
Remove the unsupported point and retry with the earlier sealed delivery still present.
Refuse the historical active-only layout and keep its original head unchanged.
Run process-loss checks with both the explicit development feature and queries alone.
