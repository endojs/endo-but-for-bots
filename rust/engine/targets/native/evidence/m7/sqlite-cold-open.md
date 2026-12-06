# Complete cold M6A1 SQLite open

A fresh SQLite connection opened each disposable closed checkpoint through
`SqliteHeapStore::open_allocator_collection_publication`.
The checkpoints came from the
[physical pruning preparation](live-staged-recovery.md#physical-pruning-while-the-million-entries-stay-live).
They use the combined child closure catalog with numeric keys, distinct object values
and two retired rows beside the current generation.
These are neither the new public adapter's guest object-key fixture nor its catalog.
The native and public allocator publication paths use the same M6A1 store opener.
This witness tests that opener separately from VM attachment and guest execution.

The test installed a dev-only progress handler with a one-operation interval and a statement
trace immediately after connection creation, before the first schema query.
SQLite describes that callback interval in approximate virtual-machine work.
The callback counted 2,839 invocations in each open and stopped if the count reached 4,096.
The trace captured both application-ID checks and all 45 executed statements in each connection.
The normal path checked the M6A1 class and current manifest envelope, exact supplied
publication profile, schema and projection definitions, lock mode, WAL mode, fresh
manifest/store generations, bounded small sections and meter binding, and the publication
metadata's paired checkpoint and input frontier.
The test checked the restored manifest token and crank against that publication's token and
frontier.
It also verified the directory had one current generation with the expected live count.

The SQL trace allowed only metadata and directory tables as executed query sources.
Preparing the slot, free-membership and edge point queries remained allowed.
No statement executed those queries or read a Map body, heap record, slot page, chunk extent
or free-list segment.
The test authorizer also rejected a direct count and a value-reading aggregate over the Map
body table.
With the guard removed, that same aggregate walked all current and retired rows.

| Current entries | Executed open statements | Open progress callbacks | Aggregate VDBE steps | Aggregate full-scan steps |
| ---: | ---: | ---: | ---: | ---: |
| 1,024 | 45 | 2,839 | 7,191 | 1,025 |
| 1,000,000 | 45 | 2,839 | 7,000,023 | 1,000,001 |

The run used bundled SQLite 3.45.0 and the pinned Rust 1.91.1 toolchain at base
`0474e9b4a` with the test-only measurement changes.
These are connection-cold SQL observations.
Copying or inspecting a checkpoint can warm the operating system's page cache.
The counters do not measure physical reads, pager work performed inside SQLite instructions,
or recovery of a nonempty WAL.

## Reproduce

Reuse two closed preparation checkpoints or generate them in scratch space.
The fixture runner refuses to overwrite an existing output file.

```sh
scratch=$(mktemp -d)
fixture=rust/engine/targets/native/fixtures/native-aot-indexed-closure-objects/staged_pruning.py
python3 -B "$fixture" --sizes 1024 --prepare-only --save-prepared "$scratch/small.sqlite"
python3 -B "$fixture" --sizes 1000000 --prepare-only --save-prepared "$scratch/million.sqlite"
IH_SQLITE_OPEN_SMALL="$scratch/small.sqlite" IH_SQLITE_OPEN_MILLION="$scratch/million.sqlite" \
  cargo +1.91.1 test --locked --offline --manifest-path rust/endo/Cargo.toml \
  -p ironhorse-store-sqlite --features ironhorse-vm/consensus,ironhorse-vm/native-view-harden \
  --lib cold_open_tests::allocator_publication_complete_open_is_bounded_on_populated_fixtures \
  -- --ignored --exact --nocapture
```
