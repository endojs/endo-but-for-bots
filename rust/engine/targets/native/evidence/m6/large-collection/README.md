# A million-entry native collection

At `b1cf002be`, `Program::compile_large_collection` admits an indexed Map with
1,000,000 object keys and values under the default host recovery allowance.
The catalog uses the existing memory and SQLite stores and the existing explicit
collection and notification calls. Select it when creating a fresh history.
Reopen with the same compiled catalog and limits.

## Why the larger heap fits

Raising the original geometry limits alone made the collector reserve for a full
Map traversal on each possible WeakMap pass. At the new geometry this placed the
collection component alone at 11,111,254,842,572,800 work units, above the default
allowance of 2,251,799,813,685,248. The [disposable comparison](prior-reserve.tar.xz)
shows a refusal before the first Map row read and a successful collection when the
consumer increases its host allowance to 2⁵⁵. In that comparison, one actual collection
read 1,000,000 Map rows and 4,003,268 slot records and submitted 78,156 logical heap
bytes for publication.

The collector already expands an indexed owner only on its first mark. The new catalog
reserves for that traversal once per attempt, including the terminal lookup and ordering
of its outgoing references. WeakMap and symbol-key passes retain a separate reserve.
The [formula](../../../../../spec/registries/native-large-collection.md) comes to
373,837,906,318,696 units before group costs. A private replay spends the reservation
again. An independent WeakMap chain made the owner live in the sixth round and still
produced only one row hit and one terminal lookup. A dropped owner produced neither.

## Committed history

The [native integration fixture](../../../../../../endo/tests/ironhorse_combined_history.rs)
checks the same seven receipts and guest observations on uninterrupted MemoryStore and
reopened SQLite. The Map retains distinct object keys and values. The guest also retains
overlapping byte views, a captured lexical cell, a suspended await, a weak target and
a registry with an identifiable held object.
An [independent release run](combined-runs.tar.xz) retained both build manifests,
executable hashes, nine ordinary test results and both explicit million-entry histories.
The [native gate archive](native-gates.tar.xz) verifies 155 Map and collection checks,
127 delivery checks and three hardening checks at the implementation revision.
The consensus VM passed 412 library tests and the snapshot package passed 754 tests.

| Operation | Whole guest fuel | Raw guest fuel |
| --- | ---: | ---: |
| Initial point read | 96 | 6,311,889 |
| Harden one view and update the shared cell | 132 | 8,704,721 |
| Write through the alias, resolve the await and drain jobs | 275 | 18,067,746 |
| Collect | 5,003,241 | 327,892,402,176 |
| Read the live entry and check the cleared weak target | 115 | 7,540,865 |
| Request callbacks and drain the callback's reaction | 130 | 8,544,168 |
| Request callbacks again | 0 | 0 |

The cold SQLite point read one indexed Map body. The second update refused at 274
whole units, private replay restored the first update, and an exact retry produced the
expected ordered output. Losing the successful publication reply still left that batch
at the correct input frontier after reopening. The test exercised a funded collection,
an abort, a one-short refusal, an exact retry and replay of the staged collection.
Collection emitted no guest message. Notification ran after reopen.
The raw collection price here includes the held-object identity fixture. The earlier
disposable comparison used a different held value and has its own recorded receipt.

After the million-row live collection, the fixture retired that Map generation and
forked its closed SQLite checkpoint. One copy physically removed 1,024 retired rows.
Both copies kept the same publication and produced the same later guest receipt and
output. This comparison places physical maintenance after the live collection.

The original `compile_collection` constructor continues to select the smaller G1
catalog. G1 and G2 have distinct profile digests on the same physical store format.
Cross-opening either catalog with the other's digest refuses. Historical builds still
read their own build-bound trial stores.
At the lower-level snapshot API the trusted caller supplies the geometry.
The delivery adapter obtains it from the compiled catalog for both execution and replay.

## Operating limits

The tests isolate the 1,000,001st row, a chunk arena over 4 MiB and a collection that
makes many objects unreachable. In the last case the collector finishes but publication
refuses the resulting allocator state. The committed predecessor remains usable.
This distinguishes the mostly live million-entry result from the open requirement to
publish collections with a large write set. Guest fuel measures logical work and the
host reserve governs replay admission. Neither establishes device latency or peak memory.
The [allocator publication requirements](../../../../../spec/registries/native-allocator-publication-scale.md)
describe the next wide-death comparison.

The [instrumented SQLite runs](dead-map-runs.tar.xz) cleared each Map before
collection and observed the first refusal at the 4,096-free-slot limit.
The 4,097-entry fixture produced 16,412 free IDs across five changed segments.
The million-entry fixture produced 4,000,024 across 977 segments,
totaling 16,000,096 packed bytes.
Both refused before the backend write, reopened the committed predecessor at input
frontier 1 and published an ordinary delivery at frontier 2.
The million-entry candidate would also exceed the later 8 MiB write budget.
WAL growth and membership-index costs for a successful publication remain unmeasured.
The subsequent [A1 trial](../allocator-publication/README.md) admits that class of
publication and records the observed WAL file length and actual membership-row changes.

## Reproduction

Extract `combined-runs.tar.xz` into a temporary directory. Run the
[independent checker](check.py) with that directory as its sole argument to compare
both receipt streams, output order, refusal and read counts.

Run from the repository root with the initialized Moddable submodule, generated XSnap
bundles and Rust 1.91.1. Use the release build for the two explicit scale tests.

```sh
export RUST_MIN_STACK=33554432
cargo +1.91.1 test --release --locked -p endo --features native-delivery,publication-test-hooks --test ironhorse_combined_history
cargo +1.91.1 test --release --locked -p endo --features native-delivery,publication-test-hooks --test ironhorse_combined_history large_collection_million_replays_publishes_and_notifies -- --exact --ignored --nocapture
cargo +1.91.1 test --release --locked -p endo --features native-delivery --test ironhorse_combined_history large_collection_million_memory_uninterrupted -- --exact --ignored --nocapture
```
