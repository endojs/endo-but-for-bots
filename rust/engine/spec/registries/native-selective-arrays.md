---
id: native-selective-arrays
kind: registry
target: rust
depends: [native-aot-indexed-child, native-array-item-attributes, native-publication, native-selective-wake]
affects: [IH-ARR-ATTR-1, IH-ARR-SOURCE-1, IH-MAP-PUBLISH-1, IH-PUB-ATOMIC-1, IH-RSM-FUEL-1, IH-WAKE-ACCOUNTING-1, IH-WAKE-POINT-1]
---

# Select retained Array items through an indexed publication

The existing `ARRY` section stores ordered Array owners, each owner's length, and a
variable-length ordered list of item indices and values.
On indexed attachment the reader decodes the section and can fetch the owner slot of a
reference in an Array item that the next delivery never accesses.
The [pair-array comparison](../../targets/native/fixtures/native-aot-indexed-closure/cold_owner_ab.py)
demonstrates this even when the Array was a temporary used during Map construction.
Use the existing format and this comparison as controls.

An indexed Array profile must let the reader resolve the selected owner and index without
decoding all item lists or fetching a body reachable only through an untouched item.
A length read resolves the owner's length, and a missing own index follows the ordinary
prototype lookup and hole behavior.
Access to a present reference must validate the value under the store profile before the
guest consumes it.
Keep the Array's length, own attributes, sparse indices, aliases, and prototype semantics
through checkpoint and restore.
Track changed items and length atomically with the publication head, input frontier, and
effects.
Report any full-owner materialization separately by operation.

Trace reference edges through Array items even while their bodies remain cold for a point
delivery.
An aliased item retains the same object identity after restart.
Removing an item removes its own reference edge.
The same object remains reachable as long as another item or root refers to it.
Truncation removes items by index.
Later growth leaves those indices absent.
Include a trace comparison where an item is the last reference to a cold object.
Keep older histories readable through their own declared profile and reader.

## End-to-end owner selection

The successor must attach to a committed history and publish a point delivery without
reading the complete ordinary Array payload or walking its owner headers, item inventory,
or per-owner reference summaries.
Restore may select owners needed by retained roots and dependent records, such as a
Promise combinator's result Array or an iterator helper's holder.
Measure an unchanged Array observation and a publication that changes a selected Array,
so that re-encoding an ordinary Array section on a dirty checkpoint cannot pass the gate.
Vary unrelated owner count and unrelated item count independently.
Account for explicit full-owner operations, full collection, and canonical export
separately from point delivery.

Resolve Array membership by owner at the committed head, including a present empty
Array and a live instance without an Array row.
Check membership through identity, property and prototype operations and after owner
retirement or reuse.
An Array with a changed prototype retains its Array identity.
When the committed state omits the canonical empty `Array.prototype` row, use the boot
prototype. When it includes an admitted prototype row, restore its length and own items.
Check inherited index lookup after reopen and reject duplicate stored owners.
Restore branded Arguments through their existing semantics, including mapped cells,
and reject inconsistent membership or dependent rows when they are validated.

Under the same head, distinguish a present own index, a hole within length, and an
index outside length.
Check selected values, descriptor flags, and relevant heap references before guest use.
Deleting a record that committed membership says is present must fault when selected.
An independent keyed inventory or an equivalent checked proof can supply that distinction
without scanning the selected owner's item list.
For a layout that maintains a redundant projection, check a structurally valid item
whose value differs from the committed value as well.
Any selected fault must preserve the committed checkpoint, input frontier and outbox.

Preserve the guest heap charge for untouched, edited, and retired owners without
hydrating the ordinary owner inventory.
On explicit collection, preserve exact reachability through cold Array items and
rewrite or otherwise preserve surviving chunk references across compaction.
An Array side row must not root a dead owner or keep its items alive after its owner
is swept.
If the collector uses page summaries, show that they retain every required target
page after edits and retirement.
Compare allocation-boundary behavior and liveness with a resident history across
edits, truncation, collection, publication and restart.
Include a cold item as an object's only strong edge and an item containing chunk data.

## M4A1 publication transfer budget

A warm M4A1 session already has the admitted canonical ordinary Array rows.
Use those rows as the predecessor for the SQLite projection during a publication.
The paired writer must still check the predecessor head and projection generation,
and advance the session's Array baseline only after a successful commit.
The canonical copy remains the independent witness for selected points, including holes.
Bootstraps and raw writers can use the canonical section path.
This step retains the M4A1 format and its eager wake admission.

The [construction-scale witness](../../targets/native/fixtures/native-aot-indexed-closure/cold_owner_ab.py)
requires one canonical Array transfer at attachment and zero at publication for each of
the frozen 2-, 1,024-, and 40,256-entry histories.
The point creates an output Array, so the validator also checks that the canonical
section changes and that committed projection items and headers match an independent
SQLite read of the canonical section.
The frozen effects, fuel, slot-read bounds and geometry refusal are unchanged.

## Frozen guest witness

Execute the same verified [Scripts](../../targets/native/fixtures/native-selective-arrays/inputs.json)
and compare the [ordered effects](../../targets/native/fixtures/native-selective-arrays/expected.json)
under resident, legacy indexed attachment, and successor indexed attachment.
Use fresh stores for each profile.
Keep fixed fuel and effect limits, and compare the per-delivery raw debit, whole receipt,
remaining fuel, and dispatch count.
Run a continuous history and a SQLite history with a fresh process at each committed frontier.

The quiet seed retains an Array of length 8.
Indices 0 and 4 both point to an object with marker 41, and index 6 points to a distinct
object with marker 99 whose only guest root is that Array item.
Index 1 is a hole, and index 2 is absent as an own item and inherits 17 from the custom
prototype.
The first observation reads the length, the hole, the inherited value, and both selected
aliases.
A separate later input reads index 6, making the selective and consumed cases observable
under the same initial Array state.
An edit updates the selected marker through its root alias, replaces index 4, and creates a
second alias at index 7.
After observing that edit, shrink the Array to length 3 and reopen.
Grow it to length 8 and reopen again to verify that the removed items stay absent.

## Storage witnesses

Record the actual store profile and layout for each run.
Report Array headers visited, item rows decoded, bytes read, and exact slot body reads, by
attachment, proof validation, delivery, and publication where supported.
For the SQLite projection, count header, reference-summary, and item records as the
production queries return them, including repeated reads and excluding missing join rows.
Distinguish scalar seeks, ordered directory scans, full-owner reads, and publication
aggregation, and report SQLite virtual-machine and full-scan steps alongside row counts.
Record the item inputs counted by truncation separately from decoded item records.
Exclude fixture diagnostics from the attach, delivery, and publication measurements.
Count page reads that overlap an object's body separately from exact record reads.
Include an unrelated Array with many items for the cross-owner point bound, and count
unrelated items also within the selected Array.
Demonstrate bounded item access independently of reductions in cold body reads.

On the existing layout report the actual eager read or admission boundary.
On the successor, compare the untouched index 6 case with the first access to that index.
Use committed disposable copies of the same fresh history for independent refusal
controls.
At index 6, retain the owner, index, record width and locator metadata while replacing the
record's payload tag with an unsupported value.
Run the first observation in a guest-only pass so that a post-delivery diagnostic lookup
cannot consume the altered row.
Then run the explicit index 6 input and record the first refusal stage.
In another copy leave the payload tag valid and change the reference to a slot outside the
committed heap geometry.
Use the same diagnostic-free sequence and record whether the unaffected first point still
succeeds.
Delete the projected item at index 6 in a third copy and keep the canonical item inventory.
The affected read must detect that discrepancy.
Check a malformed head in a separate copy before any guest action.

Use own index 1 as the valid missing-item control, index 2 as an own hole with an inherited
value, and index 8 as outside length.
Check all three through the keyed reader and compare the guest's own-property test and
prototype lookup.
An unexpected missing row must be reported at the first boundary that has independent
proof of its presence, such as a checked owner inventory.
Verify the publication head and outbox across every refusal.
Use the [existing publication and restart controls](native-aot-indexed-child.md) for
unsupported tuples and reader compatibility.
