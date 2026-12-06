# SQLite allocator membership queries in debug and release builds

The normal Cargo release build reduced the cold settle's guest-phase membership queries from
148,693 to 24.
Attachment still issued 14,287 queries in release, about 99% of all membership queries in that
delivery, and is the place to measure any future improvement.

The comparison uses the shared-child pruning consumer at engine revision
`e3b224d09d544f4d023ae2b731867f60655bfd4e` and Rust 1.91.1 on arm64 macOS.
Use the same compiler output for both builds and verify the frozen bindings for the
[combined child](../../../fixtures/native-aot-combined-restart/),
[retained closure](../../../fixtures/native-aot-indexed-closure/),
[object fill](../../../fixtures/native-aot-indexed-closure-objects/), and
[pruning](../../../fixtures/native-aot-indexed-closure-pruning/) inputs.
The measured branch leaves the retired rows physically present and performs the same logical
collection before the first cold point as the original [pruning matrix](../shared-child-pruning.md).

## Physical read counts

Both initial population sizes produced the same SQLite membership query counts.
Each entry in the three phase columns is total point queries / distinct slot IDs.
These counters describe executed SQL membership queries and logical store pages or rows,
without measuring block-device activity.

| Cold point | Build | Attachment | Guest | Publication | Total queries |
| --- | --- | ---: | ---: | ---: | ---: |
| Settle await | Debug | 25,263 / 3,441 | 148,693 / 224 | 282 / 59 | 174,238 |
| Settle await | Release | 14,287 / 3,441 | 24 / 18 | 153 / 59 | 14,464 |
| After notification | Debug | 25,453 / 3,480 | 686 / 130 | 304 / 70 | 26,443 |
| After notification | Release | 14,445 / 3,480 | 20 / 14 | 175 / 70 | 14,640 |

Each cold delivery loads one ordered free-list segment in guest execution and zero during
attachment and publication.
The 1,024-object history loads segment 0, with 8,428 bytes at settle and 8,228 after
notification.
The million-object history loads segment 488, with 4,844 and 4,644 bytes respectively.
Both builds use the same segment order and make one indexed Map key query and row read in
each cold guest point.

Guest hot reads in a debug build call the allocator membership predicate from the debug
assertions in `SlotArena::get` and `get_mut`, including for already-resident records.
Release omits those assertions and retains ordinary validation, allocator behavior and fuel.
The query counts still favor investigating repeated attachment validation over a guest
membership cache.

## Receipts and verification

| Committed input | 1,024 raw | 1,000,000 raw | Dispatches |
| --- | ---: | ---: | ---: |
| Clear Map, retaining the selected closure | 2,467,186 | 10,458,994 | 33 |
| Explicit collection | 227,213,312 | 227,213,312 | 0 |
| Settle await and observe | 7,013,151,385 | 7,013,151,385 | 106,916 |
| Notify | 8,412,584 | 8,412,584 | 90 |
| Observe after notification | 15,539,713 | 15,539,713 | 216 |
| Notify again | 0 | 0 | 0 |

The [runner](run.py) builds one compiler in the default Cargo profile and both consumers
with `--no-default-features`, locked dependencies and the feature argument below.
The release consumer adds `--release`.
It prints the checkout revision, executable digests and verified binding digests.
Both consumers start from copies of the same closed populated predecessor.
Every publication runs in a separate process.
The runner compares all six parsed receipts, including whole and remaining fuel, output order,
allocator geometry and section fingerprints, and independently checks each SQLite frontier,
proof and extant batch using the pruning observer.
The runner reuses one working copy, and the two sizes run serially.

The recorded clean checkout build reported these executable SHA-256 digests.

| Executable | SHA-256 |
| --- | --- |
| Compiler | `3dc59d29ae8daeda007b5f7d92c85d313f3c7efd0a42de58480aaf9edb9b90b2` |
| Debug consumer | `1ac179a9d4057aff10fc72d57f5f75f4e7bbfdab99116230ef10c3d1addca540` |
| Release consumer | `fbc3311b3cd16eef5b6ae76b0adedb6a202ed86bd8c9398b57627f64701e7656` |

```sh
--features=ironhorse-vm/consensus,ironhorse-vm/native-view-harden,publication-test-hooks
```

From the repository root, provide a checkout of the pinned engine revision.

```sh
python3 -B rust/engine/targets/native/evidence/m7/allocator-membership-builds/run.py \
  --repo /path/to/pinned-checkout --sizes 1024 1000000
```

## Attachment qualification vector

Compare a bounded exact-value memo for committed membership during one verified attachment,
shared by side-state admission and lazy restore, with the existing direct point queries.
Admit it after checking the exact leased allocator generation and discard it when attachment
finishes.
Keep the original query on cache misses and publish through the existing paired writer path.
Repeated probes must execute fewer SQLite queries without reading another ordered free segment,
and a dispersed workload must exercise the capacity limit and its query fallback.
Include both live and free answers, a malformed restored edge, an injected fault on a miss,
and a subsequent allocate, free, publish and reopen sequence.
Compare the resulting LIFO reuse order, allocator metadata, dirty checkpoint contents, fuel
and effects with the original path on both SQLite and MemoryStore.

### Direct and memoized release comparison

On arm64 macOS with Rust 1.91.1, the direct-query baseline at
`0474e9b4a5620de76abdec5c4f297acf81aa7872` reproduced the release counts above at 1,024
and 1,000,000 objects.
The memoized consumer was built at `bf00a821f55d02c9052a89b572f79d10f271bb6c`.
The attachment probes repeatedly check committed membership during side-table admission
and again while restoring the lazy arena.
The snapshot attachment now shares one exact memo across those two callers after the store
accepts the leased generation.
It retains the first 4,096 successful answers, including both live and free slots.
An uncached slot goes through the original point query even after the memo fills.
The attachment owns the only strong reference and drops it before execution.

Both population sizes produced the same membership query totals and distinct-ID counts.

| Cold point | Release path | Attachment | Guest | Publication | Total queries |
| --- | --- | ---: | ---: | ---: | ---: |
| Settle await | Direct | 14,287 / 3,441 | 24 / 18 | 153 / 59 | 14,464 |
| Settle await | Memo | 3,647 / 3,441 | 24 / 18 | 153 / 59 | 3,824 |
| After notification | Direct | 14,445 / 3,480 | 20 / 14 | 175 / 70 | 14,640 |
| After notification | Memo | 3,676 / 3,480 | 20 / 14 | 175 / 70 | 3,871 |

Attachment executed about 74% fewer membership queries in both points.
SQLite's indexed Array value validation still makes its own membership queries.
Attachment and publication each read zero ordered free segments.
The guest read exactly one ordered segment and made one indexed Map key lookup and row
read at each cold point.
Both builds loaded segment 0 at 1,024 objects, with 8,428 bytes at settle and 8,228 after
notification.
At 1,000,000 objects both builds loaded segment 488, with 4,844 and 4,644 bytes respectively.

The paired comparison matched all six receipts, dispatch counts, effects, allocator geometry,
section fingerprints and consumer transaction bytes.
The independent SQLite observer verified every frontier, proof and pending occurrence and
compared the final database tables with the per-run pairing tokens normalized.
The snapshot control exercised both answers, an injected miss fault, a dispersed stream past
the capacity, and a probe through the same page source after memo expiry.
The small allocator controls passed on SQLite and the eager MemoryStore reference, including
LIFO reuse after collection, allocation and publication, cold reopen, malformed free owner,
malformed ordered segment and stale generation cases.

Build the direct release executable from the pinned baseline before running the candidate.
Keep its executable at a separate path when reusing the Cargo target directory.

```sh
cargo build --locked --release --no-default-features -p ironhorse-store-sqlite \
  --features=ironhorse-vm/consensus,ironhorse-vm/native-view-harden,publication-test-hooks \
  --bin ih_aot_combined_restart
```

From the candidate checkout, pass that copied executable to the same runner.
It processes the sizes serially and releases the seed as soon as it has made the last copy.
The release comparison retains the final direct-query database until the table comparison.

```sh
python3 -B rust/engine/targets/native/evidence/m7/allocator-membership-builds/run.py \
  --repo . --sizes 1024 1000000 --release-baseline /path/to/direct-release-executable
```
