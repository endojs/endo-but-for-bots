# Logical collection and explicit notification

Revision `f2470ea8c` implements the [M6G1 trial](../../../../spec/registries/native-collection-trial.md).
The trial reuses the VM's full marker, ephemeron fixpoint, slot sweep and chunk compactor.
An indexed Map contributes its current edges when the marker reaches its owner.
The store transaction can retire the owner's directory entry while keeping the old physical rows.

## What the native tests observe

The same guest ran on memory and SQLite.
With three current Map rows, the charge was one entry unit plus the committed live-slot
count plus three.
Dropping the last root to the Map reduced the row charge to zero.
A one-short budget left the collection unpublished.
An exact budget reproduced the result, including after a failed subsequent input forced
the consumer to reconstruct the staged collection.

The guest observed both live aliases and cleared weak references after reopening.
It unregistered one pending cell between collection and notification.
Only explicit notification ran the reachable registry's callbacks and the jobs they queued.
Replaying a staged notification reproduced its receipt and ordered bytes.
A later empty notification advanced the input frontier without repeating any callback.
An unreachable registry produced no output.

SQLite child processes exercised a failed commit, a lost reply and exit on either side of
commit. A further lost-reply case reused the retired owner's slot in the same group.
The old rows remained on disk. Reopening and collecting again proved that those rows did
not keep later occupants of the reused slots alive.
An oversized set of changed pages left the old heap and publication intact on both stores.
The guest read previously committed data after the failed publication.

Run the consumer witnesses from the repository root.

```sh
RUST_MIN_STACK=33554432 cargo test --offline --locked -p endo \
  --features native-delivery,publication-test-hooks --test ironhorse_collection
```

The [consumer witnesses](../../../../../endo/tests/ironhorse_collection.rs) and the
[native Map control recipe](../../recipes/native-map-controls.json) include the budget,
replay, read-failure and commit-failure checks.

## Native verification

At implementation revision `f2470ea8c`, the native workflow ran and verified 115 Map and
collection checks, 99 delivery checks and three hardening pilot checks.
Every named case passed.
The direct snapshot suite passed 754 tests with 22 ignored.
The SQLite suite passed 158 with seven ignored.
The focused VM run passed 438 with one ignored.

## Remaining qualification

This trial admits one initial indexed Map, starts collection at a committed boundary
and enforces small geometry and publication-write limits.
A large but admitted heap may still exceed the number of changed pages publication allows.
The recovery reserve models work for this operating envelope.
Work between interruption checks, physical I/O, larger heaps and optional deletion of retired
index rows remain open.
Before enabling deletion, compare two schedules on identical inputs,
including the next edit at the retained-history quota.

Use a live owner for the first comparison.
With a disposable test quota of three rows, seed two entries, clear the Map and insert one
current reference.
Fork the closed database.
Delete the two old rows in one copy and keep both in the other.
Both copies should refuse one more insert at the same fuel boundary.
A control that also refunds the two charged entries should admit the insert.
Deleting the single current row should then admit a replacement in both correct copies.
Compare the later GC and notification receipts and the committed output in order.
Report physical rows removed and WAL traffic.
Database file size can stay constant when SQLite reuses freed pages.
