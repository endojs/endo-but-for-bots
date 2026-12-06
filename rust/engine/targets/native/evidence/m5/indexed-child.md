# Verified child execution with an indexed Map

The [native fixture](../../fixtures/native-aot-indexed-child/run.py) runs the same
precompiled async guest on MemoryStore and the M6P1 SQLite store.
Run `python3 -B rust/engine/targets/native/fixtures/native-aot-indexed-child/run.py`
from the repository root.
The compiler runs in a separate fixture preparation step.
The consumer binds the catalog and checks the digests of the supplied artifacts on open.

At `39b943476`, both resident initializers returned the seeded Map value 41.
MemoryStore could attach the indexed heap, where the resident entry refused delivery
before dispatch. SQLite refused the initial indexed publication because its envelope
required schema 38 while the current engine emitted schema 39.
The [native regression test](../../../../../endo/ironhorse-store-sqlite/tests/native_aot_indexed_child.rs)
exercises the resident entry on attached backing on both stores.
The indexed session now runs the authorized Script with the store's existing backing
authority. The fresh indexed publication checks the current schema and container version.

Both fulfillment and rejection completed nine deliveries across fresh SQLite processes.
The first six agreed with the resident control on outputs, raw debit, whole fuel cost,
remaining fuel and dispatch count. After a one-credit-short refusal the same delivery
completed on its exact budget. The final three deliveries observed 41, updated the
indexed Map, and observed 42. The same operations produced the same effects in memory.

| SQLite read window | Map headers | Key lookups | Map body rows | Other observations |
| --- | ---: | ---: | ---: | --- |
| Attach before the final read, fulfillment | 1 | 0 | 0 | 3,477 slot records and 4 chunk extents |
| Attach before the final read, rejection | 1 | 0 | 0 | 3,476 slot records and 4 chunk extents |
| Final guest point read, either branch | 1 | 1 | 1 | 105 logical bytes, zero slot and chunk reads |

The process that reopened the final checkpoint without a delivery recorded zero Map
key and body reads through close. These counts measure logical store operations.
The fixture uses one numeric row. Release qualification still requires a selected Map row
holding the retained closure, a cold unrelated artifact, and both M4 fixture sizes.
The thousands of slot records read on attachment remain a separate wake cost.

### Cold artifact dependency

The [empty-reopen control](../../fixtures/native-aot-indexed-child/cold_catalog.py)
uses the separate `homeProbe.aot` file granted to child 1. At frontier 1 the pending
frame belongs to the `child` artifact and the next probe call is five inputs away.
On the indexed consumer from `c9a2e55ea`, removing the probe file refused the empty
reopen at file open. Substituting the valid `child.aot` bytes for the probe failed at
the check against the trusted artifact digest. Both refusals preceded attachment and
preserved every SQLite table and its schema. Restoring the original body allowed an
empty reopen and the subsequent mapped call emitted `[7,1]`.
The loader currently requires the granted probe body even when the VM executes no
input. The selective profile must be able to defer that read until the first use.

The schema 38 offline conversion fixture retains its original reader at `c3475cbfc`.
Its two six-case suites passed with that reader. The current reader rejects a genuine
schema 38 source and converted copy without changing their bytes.
The current checkout exercises both refusals on
[archived SQLite files](../../../../../endo/ironhorse-store-sqlite/tests/fixtures/m4t1-v38/README.md)
created by that writer.
The schema 38 conversion and session controls use the pinned revision in the native Map
workflow and carry a separate build identity.
