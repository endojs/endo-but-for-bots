---
id: native-aot-indexed-child
kind: registry
target: rust
depends: [native-aot-suspended-admission, native-durable-map, native-compartment-restart]
affects: [IH-AOT-RESTORE-1, IH-RSM-HOME-1, IH-RSM-FRAME-1, IH-RSM-FUEL-1, IH-MAP-PUBLISH-1]
---

# Verified child delivery on the indexed heap

Use the existing collection-capable memory store and M6P1 SQLite layout.
Bind the verified initializer, drivers, child grants, meter, limits and boot identity in
the consumer's profile. The store signature and existing record lease identify the same
authoritative history from attachment through publication.
Use a fresh store for this comparison.

As a setup control, execute the [fixed initializer](../../targets/native/fixtures/native-aot-indexed-child/inputs.json)
in the shared native child machine and require a quiet return and zero outputs.
Bootstrap one native Map with numeric key 1 and value 41 into the indexed layout.
Reopen under a record lease and demonstrate the actual boundary between the ordinary
resident delivery entry and the indexed session before changing either.
Record any earlier bootstrap, attachment or restore refusal at its actual stage.

At revision `39b943476` the resident setup on both backends reads 41.
Memory persists one indexed row and attaches it. The resident authorized entry then
refuses attached backing before dispatch.
SQLite refuses bootstrap before it can persist that row: the current writer emits schema
39 and the indexed envelope checks for schema 38. The database has no committed seed.
For current fresh indexed histories, bind the supported schema and container version
to the publication profile and check them on open. Preserve the schema 38 trial evidence
with its matching reader. Keep read-only open separate from any migration.

The indexed session must accept the same authorized Scripts and catalog as the resident
trial. Validate the existing backing authority, use the store's fault handling for
relink and execution, and retain the M5 child meter and quiescence checks.
An attached point read emits 41. An update followed by publication and a fresh process
point read emits 42. Record the selected row reads and restore costs separately.
With the verified child and root Scripts from the async fixture, compare the guest-created
homes, both suspended frames, exact fuel and ordered outputs with the resident control.

For release, place the retained closure in the selected Map value, include an unrelated
cold object and artifact, and measure actual body accesses at both M4 fixture sizes.
The [integrated trace criteria](native-code-restart-harness.md#m4-integration-and-trace)
also require independent code body loading. The initial Map setup and numeric point give
no evidence about the cost of loading code or about a million-entry lookup.

## Closure-valued point

Seed key 1 with the first child's increment closure and key 2 with an unrelated guest
object. Record a count of two entries for the graph witness, and compare point operations
on Maps containing 1,024 and 1,000,000 entries, including both distinguished keys.
Bind the count and seed program to the selected profile.
Keep the child's suspended async frame and a second alias of its increment closure.
The initializer invokes the closure once. On two successive inputs, fetch key 1 once
per input and call the fetched value. Check the updated shared capture, the untouched
isolated capture, the child home, and strict identity with the prior alias.
Expected output bytes are `[2,2,0,7,1]` and then `[3,3,0,7,1]`.
Repeat across a real process boundary and compare with uninterrupted execution.
Measure from open through close as well as within the guest point operation.
Distinguish a Map row lookup, a direct object record read, an encompassing page read
and a read of unrelated code. A single matching key lookup proves only the row access.

Run the scale comparison with scalar filler values and with independently allocated guest
objects. A scalar filler at numeric key `k` has value `k`. Each object filler has a
distinct identity and an own data property `marker` equal to its key.
Keep key 1 and key 2 fixed in both shapes. At one million entries the object shape thus
contains one selected callable, one cold sentinel object and 999,998 additional objects.
Check the actual published row count and reference identities outside the measured process.
For the cold point, count distinct filler object records fetched during restore as well
as Map rows fetched during execution. Report any refusal at the actual admission,
construction, publication or wake boundary, with the limit and the observed scale.

Repeat with the same values and guest-visible results after using temporary arrays
to construct the Map entries. Preserve the checkpoint as the guest produced it
without requiring a collection before sleep. Compare array records, slot reads and
receiver identity across restart. In a separate arm retain a sparse array with a hole
and a reference to the selected object. Measure its length, presence check, identity
and property read on a later input. A point lookup must remain selective even when
temporary arrays survived until publication. Reading a retained array must still
validate its referenced value under the selected store profile.

Count the bytes used to read array headers and items, the number decoded, and the
number of referenced heap bodies fetched. Looking up a projected kind for each item
may reduce body reads while still visiting the whole array population.
The existing array section has a sequence of owners followed by variable-length item
lists. For a successor, compare bounded indexed access to the existing restore path
under the same guest operations and fuel schedule. Require sparse indices, holes,
length changes, identity, aliases and exact tracing to survive publication.
An untouched array item must stay cold. Include controls for an invalid referenced
owner when the affected item is first consumed, and for rejected head metadata on
open. Keep an older store readable through its declared reader. Record the actual
profile and layout before comparing results.

Use a fresh SQLite layout and publish its array index in the same transaction as the
heap, input frontier and ordered outputs. Check the index generation against the store
head before use. A header lookup takes an owner identity. A populated item lookup
takes that owner and its numeric index, preserves the complete value and descriptor
flags, and distinguishes an absent array, a hole and an index past the length.
Store the item count independently of sparse length. Truncation or reuse of an owner
must make stale populated positions inaccessible on reopen. Under rollback all readers
must see the previous header and items.

For the first compatibility comparison, retain the canonical array section as the
authority and derive the index from admitted publications. A keyed storage read qualifies
only the storage path. Record separately whether VM attachment still loads the canonical
section and whether a write rebuilds unrelated rows. The normal guest-path release gate
requires bounded work at attachment, point access and publication.

## Recovery on the object-filled Map

Verify recovery on the same object-filled Map history at both published scales.
Use two inputs that invoke the same captured counter and produce the fixed outputs above.
At the first input, give the machine one fewer whole credit than its completed debit
and require a fuel refusal after it reached the selected Map row.
On reopen compare the previous heap, publication metadata and ordered output with the seed.
Repeat the funded input, interrupt the writer after its writes and immediately before
SQLite COMMIT, and make the same comparison.
Retry from the recovered head and compare the receipt and output with an uninterrupted run.
At the next input exit immediately after COMMIT, before reporting success to the consumer.
A new process must find the second publication and its one new output, and recover the
same captured value, frontier, and complete stored state as the uninterrupted run.
The interrupted and acknowledged successors of one head each mint their own token.
Check each proof and its references to that token before comparing their stored states.
Keep database comparison and population verification outside the measured wake.

## Cold catalog control

The retained frame uses the `child` artifact. The separately mapped `homeProbe`
artifact has a valid grant in child 1 and is first requested by a later input.
From a published checkpoint with the frame suspended, reopen without a delivery.
In disposable copies, remove the probe body or replace it with a different existing
artifact while retaining the trusted binding. Observe where the consumer first refuses.
Restore the body and execute the later probe, which must still report child home 7.
Record the local store contents across each refused open.
The release criterion places refusal at the first admission of that cold artifact.
