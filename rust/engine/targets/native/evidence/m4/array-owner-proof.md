# Trusted-store Array owner and item proof trial

This provisional packet tests a storage seam for the
[end-to-end owner-selection contract](../../../../spec/registries/native-selective-arrays.md#end-to-end-owner-selection).
The supported reader takes an independently expected head and accesses only its root
occupancy, resource total, and a bounded keyed path for each selected owner or item.
The fixture compares complete ordinary Array exports outside the measured path
against the real M4A1 Array-filled Map histories at 1,024 and 40,256 entries.
The real consumer continues to attach through canonical ARRY.
The new reader and writer run in separate storage-only processes over disposable
SQLite stores and carry no guest execution or release authority.

The trial tries authoritative keyed rows with linked bitmaps before requiring a
separate content-authentication scheme.
An unset branch is evidence of absence under the trusted-store model.
A set branch requires the child row to exist.
An owner leaf distinguishes an existing empty Array from an absent Array.
An item leaf distinguishes a hole or outside-length result from a deleted item row.
A flat optional occupancy query is an adverse control: deleting its page can mimic a
hole.
The ordinary Array charge is represented by a head total in declared capacity-class
units and changed from the selected owner transition.
The edit witness must write only touched membership paths, owner and item rows, and
a single head/outbox transaction.
The complete reconstructed ordinary export must match the independently retained
canonical bytes.
Physical transfer, GC reachability, branded Arguments, aliases under the VM, and
consensus accounting remain separate qualification work.

## Result

The test ran the real M4A1 fill and one closure delivery in fresh processes at each
size.
M4A1 transferred 26,248 and 1,026,664 canonical ARRY bytes at attachment respectively.
Its mapped closure retained the frozen effects and 8,114,305 raw debit.
The storage trial took its before and after oracle from independent complete
canonical exports of those closed stores.
Both exports at both sizes matched the complete ordered ordinary Array section
reconstructed by the prototype.
The diagnostic export pins the expected head, reconstructs occupancy independently
from canonical owner and item rows, and compares both directories and resource charge
in the same read snapshot.
It rejects deleted required rows, extra owner and directory rows, orphan items, stale
heads, and a changed total charge.
An empty owner is included in the directory and has an empty item root and zero charge.
The real closure added one five-item Array in each history.

| Storage-only operation, identical at both sizes | SELECTs / rows | Logical returned bytes | Write statements / payload bytes | SQLite VM steps |
| --- | ---: | ---: | ---: | ---: |
| Flat optional occupancy, present point | 4 / 4 | 136 | 0 / 0 | 93 |
| Linked occupancy, present point | 9 / 9 | 336 | 0 / 0 | 172 |
| Apply the real closure's five-item Array addition | 16 / 16 | 560 | 16 / 647 | 716 |
| Append one aliased slot to an existing eight-item owner | 8 / 8 | 316 | 5 / 248 | 288 |

The fresh proof reader uses a single read transaction and an independently expected
head.
It sees only prototype tables.
The writer checks the predecessor under an immediate SQLite transaction and advances
the experimental head and outbox alongside the changed paths and rows.
The tests refuse a stale head and recover the old export and empty outbox after an
injected failure after writing an owner and its paths.
The prototype outbox records its storage operation.
The real guest outbox is independently validated by the native fixture.

The 1,024-entry prototype bootstraps 131 owner rows and 405 linked directory rows.
The 40,256-entry prototype bootstraps 5,035 owner rows and 15,443 linked directory
rows.
The initial keyed logical storage is 51,757 and 2,002,203 bytes, versus 26,248 and
1,026,664 canonical ARRY bytes.
The standalone initial SQLite files are 90,112 and 2,441,216 bytes.
Those sizes show the cost of uncompressed four-level radix bitmaps and normalized
SQLite rows.
The operation counters count returned logical fields and written tuples, and the
SQLite VM-step counter includes transaction work.
They exclude SQLite pager and WAL traffic, bootstrap, complete export, and the
native consumer's own work.

The linked proof distinguishes a hole in an empty owner from an absent owner and an
index outside length.
Deleting the owner, a required item, or the occupancy page itself faults while the
root survives.
The flat comparator sees an absent owner or a hole after deletion of the relevant
row, despite the same head.
Restoring the optional lookup's distinction would require an independent presence
witness for the missing bitmap, such as the tested parent link.
The selected Array's charge class rises from eight to sixteen on the synthetic
append, adding 256 bytes using the VM's declared 32-byte item width.
The appended item preserves the original selected reference bytes.

The chosen trust boundary treats the keyed item record as its sole canonical value.
A control changing a present item to a different valid reference under the same head
returns that altered record.
The independent full-export comparison detects it.
A redundant projection would still need independent committed payload comparison,
as required by the existing reader contract.
The existing trusted-store decision makes the sole canonical keyed value authoritative.
M4A1 continues to compare its redundant projection with canonical ARRY.

## Integration decision

A successor format can use linked occupancy and keyed records as canonical ordinary
Array state under the existing trusted-store boundary.
Keep M4A1's reader and its redundant-projection checks for existing histories.
Place the root directory, aggregate charge, touched paths, and successor journal in
the production checkpoint transaction.
The trial binds its head token to an independently supplied fingerprint of the real
fixture manifest, and the real heap and outbox live in a different database.
This demonstrates a storage operation and supplies no production checkpoint or
migration.

The VM needs a lazy owner view along the existing Array identity, descriptor and
prototype access paths, with the implicit boot Array prototype as a distinct
admission case.
Brand membership and the eager mapped Arguments tables need a separate canonical
source.
Real item admission must validate payload shape, live slot/chunk coordinates, and
aliases against the committed heap.
The ordinary Array aggregate must compose with the rest of the guest allocation
ledger and be verified after edits, truncation, collection, and restart.
Cold reference aggregation, subtree retirement, item deletion and chunk compaction
remain unimplemented in the prototype.
For large truncations and GC, the successor needs counted reference and charge
summaries that travel with the retired range or owner.
Independent complete export can keep its linear purpose while the point path and
bounded publication consume touched proofs.

Run the provisional trial from the repository root.

```sh
python3 -B rust/engine/targets/native/fixtures/native-array-owner-proof/run.py
```

## Native M4AP checkpoint seam

The provisional SQLite application ID is `M4AP` and its signature is `IH-M4AP-1`.
M4AP and M4A1 reject each other's files.
M4AP maintains linked owner/item membership and the ordinary Array capacity charge
in the real native publication transaction alongside the checkpoint, frontier and
outbox.
It checks the proof generation against the heap manifest.
Its selected point verifies the header and item presence before using the existing
compact-slot and live-reference validators.
The native public store control distinguishes an empty owner from an absent owner
and detects a deleted occupied page after reopen with the publication tuple intact.

The unchanged verified Array programs passed warm and fresh-process
`proof-arrays` restart, edit, truncation, growth, and refusal histories.
They matched the resident oracle and the retained M4A1 reader's effects, raw and whole
fuel, remaining fuel and dispatch count.
The first observation performed ten scalar Array accesses, reading 80 proof rows
and 2,640 proof bytes apart from the ordinary keyed header/item reads.
The cold-tail delivery read 16 proof rows and 528 proof bytes.
The first edit read 24 proof rows and 792 proof bytes before its committed transition.
These counts expose repeated proof work in the current native reader.

The existing Array-filled Map construction witness also passed in fresh M4AP
processes at 1,024 and 40,256 values, including the 40,320 pre-bootstrap refusal.
The real consumer still transferred the full canonical ARRY at attachment
(26,248 and 1,026,664 bytes).
It retains the full canonical shadow, compares redundant rows as in M4A1, registers
all ordinary headers, and extracts the full successor Array section when dirty.
The new occupancy tables already patch touched memberships, but derive that patch
from the existing full predecessor/successor comparison.
The storage-only table above therefore remains the bounded proof result.
Native selective attachment and bounded end-to-end publication remain open.

The next VM seam must distinguish keyed membership from mutation and from explicit
full inventory traversal.
To preserve borrowed Array access without a broad call-site rewrite, a safe
fixed-depth cache can initialize per-key cells lazily and keep both positive and
negative results stable for the admitted head.
Repeated ordinary non-Array receivers need a negative-cache control, and cache fills
must leave dirty-section tracking clean.
Retire or replace the cached identity on slot reuse.
The untouched Array charge must compose with materialized and retired owners
without double charging.
On explicit collection, check a cold Array item as the sole strong edge, then
check collection after that reference is removed, including surviving chunk data
through compaction.
A touched-owner delta and a separate canonical Arguments source must be paired
with the new owner view before removing the canonical ordinary Array shadow.

```sh
python3 -B rust/engine/targets/native/fixtures/native-selective-arrays/run.py \
  --layouts resident projection proof
python3 -B rust/engine/targets/native/fixtures/native-aot-indexed-closure/cold_owner_ab.py \
  --owner-proof-scale
cargo test --offline --locked -p ironhorse-store-sqlite \
  --features ironhorse-vm/consensus --lib array_owner_proof::tests
```

## Lazy owner attachment witness

The next M4AP attachment control checks that the compact guest point starts with
zero physical ordinary Array directory queries and zero Array item rows.
The same independent control still checks the canonical shadow byte length during
this slice.
A fresh guest may select the one retained owner on first use.
The retained M4A1 run continues to require the original eager directory queries.
The cold facade test requires repeated positive and negative membership reads to
reuse the admitted result without dirtying the Arrays section, and requires local
removal and reuse to override the committed identity.
Explicit collection must still visit cold Array references, including a reference
that is the target's only strong edge.

### Physical owner registration removed

Fresh M4AP attachment now mounts the ordinary Array view over the admitted canonical
shadow.
The VM derives the shadow's charge and counted page references once and checks the
charge against the committed proof head.
An ordinary owner record and keyed header are fetched when selected, and the VM
caches both selected owners and ordinary non-Array misses.
Deriving the selected header's reference/attribute metadata from the admitted
shadow visits that owner's items once on its first lookup.
Subsequent scalar accesses use the cached header and read only their selected items.
Cache fills leave the snapshot clean.
Local mutation promotes a selected owner and transfers its charge from the baseline
to the resident overlay.
Removal prevents a reused slot from recovering its old owner identity.
Mapped Arguments remain in the eager bulk tables.
The deferred ordinary directory contains no mapped argument cells.

| Array-filled Map population at fresh wake | Eager M4AP slot records | Lazy M4AP slot records | Physical Array header / item rows | Canonical ARRY bytes |
| ---: | ---: | ---: | ---: | ---: |
| 1,024 | 3,518 | 3,387 | 0 / 0 | 26,248 |
| 40,256 | 8,422 | 3,387 | 0 / 0 | 1,026,664 |

Both wakes issued zero ordinary Array directory queries and read one proof charge
row.
The actual Map key/effects and the native Array point/edit/restart histories agreed
with their existing controls.
The native GC test collects a cold owner whose only item is a target's only strong
root, checks the surviving object and its string after reopen, removes the item, and
checks that a second collection frees the target.
It also checks the resource ledger after each staged operation.
Explicit full inventory traversal can still fault cold owners.
Dirty publication avoids promoting unrelated owners while copying their admitted
shadow rows, and still encodes the full successor section.

A direct-fill million-entry Map control with three initial Arrays also reopened
with 3,387 slot-record reads and the frozen Map point.
That control separates the Map population from the ordinary Array inventory.
The Array-filled fixture still hits the old framed-section limit at 40,320
entries.

### Charge and owner reuse after reopen

The [native SQLite regression](../../../../../endo/ironhorse-store-sqlite/src/array_owner_proof.rs)
checks five consecutive opens. The history grows an Array, publishes a frontier-only change,
collects unreachable Arrays and reuses a former owner slot for a new Array.
It computes the ordinary Array charge from canonical rows independently of the proof updater
and checks the proof generation against the durable heap.
Removing the charge update in a disposable build left 7,552 bytes recorded against an
expected 5,632.
Suppressing the unchanged-Array generation advance made the next open fail.
The combined regression also passes with lazy owner registration.

## M4AP-2 ordinary Array attachment without canonical ARRY

The provisional `IH-M4AP-2` signature distinguishes the new proof head and summaries
from the earlier trial.
M4A1 continues to use its original signature, canonical validation and complete
directory comparison.
The head-bound aggregate carries charge and the strong-reference count.
Attachment reads only the branded Arguments subset and the ordinary reference counts
grouped by target page.
It checks the resulting reference count against the head before mounting the VM.
The selected owner's length and item membership come from keyed native rows.
A complete owner read additionally compares the returned items with the owner's
occupancy pages.
The existing diagnostic canonical export retains the original ARRY frame.

The host caches 1,024 negative owner lookups by slot index.
A collision replaces the previous negative result and still admits a hot receiver
after saturation.
An evicted negative can be queried again, and slot reuse invalidates matching
entries.
The saturation regression feeds 1,025 distinct receivers before repeating the last
one 20 times and checks the source lookup count and the Array dirty bit.

The fresh closure consumer measured the following receipts.
Column sizes are logical bytes returned to the Rust adapter.

| Live Map values | Previous ARRY bytes at fresh wake | M4AP-2 ARRY bytes | M4AP-2 ordinary directory/header/item rows | Occupancy rows | Reference-page rows | Summary plus Arguments bytes |
| ---: | ---: | ---: | --- | ---: | ---: | ---: |
| 2 | 184 | 0 | 0 / 0 / 0 | 14 | 1 | 12 |
| 1,024 | 26,248 | 0 | 0 / 0 / 0 | 14 | 10 | 84 |
| 40,256 | 1,026,664 | 0 | 0 / 0 / 0 | 14 | 335 | 2,684 |

The measured wake still reads 3,387 slot records at each size.
The ordinary summary scales with the number of distinct pages carrying Array references.
The first delivery did not read any filler owner or property records, or their pages.
The dirty publication reconstructed the prior ordinary projection from authoritative
keyed rows, copied it into the full successor and read the 1,022 or 40,254 filler
owner records as part of validating their references.
The earlier M4AP trial kept its decoded shadow and avoided those reads.
The pure legacy M4A1 corruption control continues to reach the unrelated point after
a publish, while the M4AP-2 test prepares the healthy predecessor before damaging
the later point.
M4AP-2 can fail earlier during a dirty publication, which now consumes those
otherwise cold rows.
The old combined small-state cap still applies, and the 40,320 fixture refused
before bootstrap committed.

The next discriminating publication control uses the same Map history and compares
the post-edit complete canonical export to the resident history, with separate
accounting for full export and dirty publication.
The dirty native publication must visit only the affected ordinary owners, including
tombstones and newly allocated owners, and write no full canonical ARRY payload.
Its per-owner typed transition needs a checked predecessor at the same leased head.
The native checkpoint frame currently hashes and size-checks serialized small
sections and the store writes the same physical frame.
A new ordinary-row-authoritative frame needs separate Arguments serialization and
explicit canonical reconstruction in the export interface, plus rules for owner
touched-set acknowledgement after the transaction commits.

## M4AP-3 touched-owner successor

The provisional `IH-M4AP-3` signature selects a physically Arguments-only Array
section on the SQLite path.
The private checkpoint gathers local owners that were allocated, obtained for
mutation or retired under the current session baseline.
It checks each affected predecessor by durable owner membership and reads its
items before preparing a typed transition.
The keyed rows, occupancy, charge, page counts and publication head advance in
one transaction.
An acknowledged checkpoint clears the touched set.
A stale publication base and a replaced VM snapshot baseline both fail the
checkpoint gate.
The historical M4A1 still checkpoints its canonical section and derived rows.

The AOT closure fixture repeated the 2, 1,024 and 40,256 Array-filled Map
populations.
Every size transferred zero canonical ordinary ARRY bytes and zero filler owner,
property or page bodies across attachment, delivery and publication.
The AOT sparse Array edit/truncate/grow fixture also passed in resident, M4A1
and M4AP-3 layouts, including delayed refusal of the corrupted selected item.
It exports the entire canonical Array section after the measured phases.
The combined framing cap is still enforced on initial bootstrap, so the
40,320 fixture continues to refuse with a clean file.

An additional SQLite public-path control used actual guest scalar reads and one
existing Array edit after independent close/reopen at 1,024 and 40,256 Map values.
It compared all bytes in the canonical Array export to a separate resident
guest replay after each successful head, and checked refusal of a stale write.
An abort injected at the proof head update rolled back the first edit attempt,
leaving the complete Array history and old head intact before retry.
The following publication-stage counts were identical at both sizes.
They exclude the guest delivery itself and explicit export.

| Publication | Header rows | Item rows | Item reference rows | Occupancy rows | Projection bytes | Item writes | Physical Array section writes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Read without an edit | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| One existing two-item Array edit | 3 | 3 | 0 | 8 | 96 | 1 | 0 |

The diagnostic native export is deliberately linear.
It checks owner and item membership in both directions, including zero-item
owners, rejects orphan proof and item rows, compares exact page totals and
charge, and merges the physical Arguments records into canonical owner order.
A well-formed selected point can still succeed when an unrelated extra row is
outside its occupancy path, and complete export refuses that row.
The sole-edge collection and mixed Arguments regressions pass against the
new proof profile.

The attachment summary still reads the 1, 10 or 335 target-page rows above,
so startup work still grows with reference-page geometry.
Selecting a large ordinary Array reads its reference-page summary once at first
owner lookup.
Mutations can hydrate the entire touched owner, and the SQL publication reads
its predecessor items for validation.
Explicit collection and exports may enumerate the ordinary inventory.
These measurements do not establish item-sparse mutations inside a large
Array or target-page-independent attachment.

A fresh direct-fill million-entry Map also passed the public AOT closure point.
It held four Arrays after delivery and transferred 3,387 slot records on attach,
with zero filler owner, property or page transfers.
