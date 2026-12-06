# Exact collection on a native verified-child history

The [collection contract](../../../../spec/registries/native-combined-release-vector.md#catalog-scoped-shared-child-collection)
covers an exclusively attached native indexed publication with a clean committed head,
the shared root active, and a supplied catalog that matches the checkpoint.
Collection runs the existing exact trace and sweep, without dispatching guest code.
Notification has its own ordered input and uses the verified child delivery schedule.

## Trial collection and notification

The [record-backed integration test](../../../../../endo/ironhorse-store-sqlite/tests/native_aot_indexed_child.rs)
used MemoryStore and M6P1 SQLite with two indexed Map rows, a retained Child Compartment,
its async activation and closure, two weak targets, and a live finalization registry.
The catalog-free collection refused, and a different valid catalog returned an unchanged
admission error.
The dirty-session and stale-head controls refused even with the correct catalog.
On SQLite the catalog, stale-head and dirty-session refusals read zero indexed row bodies.
Catalog-authorized collection published frontier 1 without dispatching a callback.
Both stores spent the same 3,382 whole units, or 221,642,752 raw units, with sufficient
or exact fuel.
At 3,381 whole units the collector refused the 221,642,752 raw debit after settling
221,577,216 raw units.
Refusal checks preserved the committed manifest, publication metadata and outbox,
small-state sections, slot pages, chunk extents, allocator segments, Map directory
and selected Map row.
The seed had 3,434 allocated slots and a 112,676-byte chunk arena.
Collection reduced the arena to 65,675 bytes, moved the live backing from offset
110,092 to 65,558, and removed the dead backing at 93,704.
The well-funded warm candidate and the exact-fuel cold run agreed on guest homes,
suspended activations, weak references, registrations, typed views and backing bytes.
The warm candidate was discarded after observation.

After reopen, the selected numeric value was 41 and the mapped and retained-function
home probes both returned 7.
The retained weak target still matched by identity, the dead target dereferenced to
`undefined`, and the live view returned `[17, 19, 23]`.
The overlapping view returned `[19, 23]`.
Writing 31 through it changed the original view to `[17, 19, 31]`.
The registry still held deferred cleanup and its state was zero before the later
notification.
The intervening delivery published the observation and resumed async effects, with
ordered continuation records `[11]`, `[13]`, `[14]`, `[15]` and `[21]`.
The final `[1, 0]` record distinguished the shared capture from the independent capture.

At frontier 3 a catalog-authorized notification committed exactly two records, the
child callback's `[11, 7]` and its queued job's `[111, 7]`.
Missing and mismatched catalogs both refused notification with the cleanup still
pending.
A fresh attachment after publication returned no output from a second authorized
notification.

Run from the repository root.

```sh
RUST_MIN_STACK=33554432 cargo test --offline -p ironhorse-store-sqlite \
  --features ironhorse-vm/consensus,ironhorse-vm/native-view-harden \
  --test native_aot_indexed_child
```

## Large indexed closure history

The run used the development build with Rust 1.91.1 on macOS arm64.
The [scale fixture](../../fixtures/native-aot-indexed-closure-objects/collection.py) selected the
Large geometry at both frozen Map sizes on M6P1 SQLite.
It published one collection at frontier 1 and ran one point observation in each of two
fresh processes, publishing at frontiers 2 and 3.
The collection emitted no output and had zero guest dispatches.
An independent SQLite reader verified the committed frontier and output chain, the
distinct object references in every Map row, and every filler marker.
The 1,024-entry MemoryStore control ran uninterrupted and agreed with the corresponding
SQLite deliveries.

| Map entries | Raw collection fuel | Whole collection fuel | Indexed rows read | Slot records read | Allocated slots | Live slots | Free slots |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 426,835,968 | 6,513 | 1,024 | 2,073 | 5,538 | 5,488 | 50 |
| 1,000,000 | 196,833,509,376 | 3,003,441 | 1,000,000 | 2,000,025 | 2,003,490 | 2,003,440 | 50 |

The first observation emitted `[2, 2, 0, 7, 1]` and the second emitted `[3, 3, 0, 7, 1]`.
Both took 8,114,305 raw fuel, 123 whole fuel and 112 guest dispatches.
Each point performed one key lookup and transferred its selected row at 107 logical bytes.
Through close, the store recorded zero individual filler-object or filler-property slot reads.
One full slot page transferred 45 filler objects on each observation at both scales.
The fixture retains the mapped closure and suspended activation.
The [paired pruning trial](shared-child-pruning.md) checks weak cleanup, async settlement
and aliased writes after clearing the original Map and reinserting the selected closure.
Exercising those operations together with a million *live* Map values remains a release gate.

Run from the repository root.

```sh
python3 -B rust/engine/targets/native/fixtures/native-aot-indexed-closure-objects/collection.py
```
