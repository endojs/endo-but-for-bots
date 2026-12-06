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

## Physical reclamation on SQLite

Revision `cef144aab` adds a fresh M6P1 SQLite store with an explicit maintenance call.
It uses the same guest program and meter as M6G1.
The consumer supplies the expected publication head and a limit of 1 to 1,024 rows
at an exclusive boundary between operations.
The store removes obsolete Map rows in one transaction and returns the count.
A second request at the same head can remove more eligible rows.
The [graph](../../../../spec/nodes/native-physical-reclamation.md) records the slice,
equivalence and atomicity requirements.

Two copies of a closed guest heap used different maintenance schedules.
The [paired native tests](../../../../../endo/tests/ironhorse_reclamation.rs) checked
slot reuse, weak transitions, ordered effects, fuel, rollback and cold reopen.
Each maintenance call preserved its branch's complete pre-existing publication proof.
Subsequent guest commits on different copies mint independent heap tokens.
The test checks each proof chain separately and compares the guest state and outputs.
A separate fixture seeded the production logical history counter at its 4,194,304-row
limit with three real published rows.
After physical deletion both branches still refused the same insertion.
Deliberately refunding the two removed rows made the insertion succeed.
A logical deletion freed capacity for a replacement in both correct branches.

The [process-exit test](../../../../../endo/tests/ironhorse_reclamation_crash.rs)
terminated a writer immediately before and after a two-row maintenance commit.
On reopening, the earlier exit left all three stale rows available for retry.
The later exit left one.
The published head, outbox, heap manifest, current row and quota matched in both cases.

The [SQLite probe](../../map/reclamation/README.md) used the production DELETE statements
with the pinned SQLite 3.45.0 amalgamation and 4,096-byte pages.
The figures below compare 16 and 131,072 live rows for the same stale prefix.
The step counter covers the DELETE, and WAL traffic covers its transaction.
They measure different aspects of the operation.

| Stale rows removed | DELETE steps at 16 / 131,072 live | WAL frames at 16 / 131,072 live |
| ---: | ---: | ---: |
| 0 | 28 / 28 | 0 / 0 |
| 17 | 555 / 555 | 2 / 2 |
| 1,024 | 31,770 / 31,770 | 24 / 29 |

Disabling the generation bound on the index seek raised the 17-row case from 649 to
524,873 steps across those same live populations.
The [measurements](sqlite-prune-cost.json) also include pager counters and retired-owner cases.
Two runs reproduced the recorded JSON.
The end-to-end guest fixture observed 16,512 bytes of WAL growth across two single-row
transactions, and 8,272 bytes for a single-row retired-owner transaction.
These are WAL writes in the measured configuration. File truncation and device latency
require separate measurements.

The native gate verified all 120 Map, collection and reclamation cases on this revision.
The 99 delivery cases and three hardening pilot cases also passed.

## Remaining qualification

Logical collection still admits one initial indexed Map, starts at a committed boundary
and enforces small geometry and publication-write limits.
A large but admitted heap may exceed the number of changed pages publication allows.
The M6P1 physical operation reclaims retired rows of that Map.
Investigate the remaining logical collection, page writes and maintenance work with larger
heaps, then measure the complete transaction under different pager and device conditions.
