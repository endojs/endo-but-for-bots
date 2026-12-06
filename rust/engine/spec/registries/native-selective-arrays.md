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
