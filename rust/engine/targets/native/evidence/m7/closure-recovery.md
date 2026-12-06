# Reopening a closure-valued Map after an interrupted publication

The [native recovery fixture](../../fixtures/native-aot-indexed-closure-objects/recovery.py)
uses the existing M6P1 SQLite store, verified child and frozen object-filled Map programs.
Key 1 holds the child's increment closure, and a second guest reference retains the
same closure. The child also has a suspended async activation.
Every filler key holds a separately allocated object.
The fixture checks the number of distinct stored references before interrupting any writer.
[Guest vectors](../../fixtures/native-aot-indexed-closure-objects/expected.json)

## Three interruption points

| Interruption | Expected recovery |
| --- | --- |
| One credit short on the first input | The selected Map row has been read. Fuel refusal leaves every durable row equal to the seed. |
| Writer exits inside SQLite, after the first input's writes and before COMMIT | A fresh process finds the original frontier and empty outbox. Funded retry produces the reference receipt and first output. |
| Writer exits immediately after COMMIT for the second input | A fresh process attaches at frontier 2 with both output records. It runs zero deliveries. |

The first funded input emits `[2, 2, 0, 7, 1]`, and the second emits `[3, 3, 0, 7, 1]`.
These values expose duplicated increments, loss of closure identity, and changes in the
isolated capture or home compartment.
The comparison includes raw fuel, whole credits, remaining fuel, dispatches, allocator
geometry and section hashes from the uninterrupted control.

The test compares every SQLite table, with comparison outside the measured guest process.
For a refused delivery and a pre-commit exit it requires exact row equality with the
original database, including the original publication token.
For the post-commit exit it forks a second writer from the very same committed predecessor.
Each successful writer mints a fresh heap token.
The comparison checks that each proof chain reaches its own token and matches the ordered
guest outputs, then pairs those two tokens only in their defined metadata fields.
All remaining bytes, including the transition digest, must match.

At 1,024 and 1,000,000 distinct Map values, the first input read its one selected row,
then refused at a budget of 122 whole credits.
The last settled raw charge was 7,983,233 and the attempted debit was 8,114,305.
The funded retry consumed 123 whole credits and 112 dispatches.
Both histories recovered the two expected outputs at frontier 2.
The comparison covers native process exits on the local store.
The [shared-child collection trial](shared-child-collection.md) extends this guest shape
through collection and two more cold points.
Combining a crash, collection and finalizer notification on one large history remains open.

Run the fixture from the repository root.
The writer alone uses the existing SQLite `publication-test-hooks` feature.

```sh
python3 -B rust/engine/targets/native/fixtures/native-aot-indexed-closure-objects/recovery.py
```
