# Publishing a large free list

Revision `8df1be818` adds the `IH-M6A-1` native catalog and its matching memory and
SQLite store constructors. It uses the existing collector, guest fuel schedule, packed
free segments and SQLite membership table. Its SQLite application ID is `M6A1`.
The [trial contract](../../../../../spec/registries/native-allocator-collection-trial.md)
defines the inventory, changed memberships, foreground limits and recovery allowance.
Use a fresh history and reopen it with the matching catalog, store mode and limits.

## Native histories

The [cross-store fixture](../../../../../../endo/tests/ironhorse_allocator_collection.rs)
first populates one indexed Map with distinct object keys. One case clears the Map and
inserts a single entry. The other drops the indexed owner. Both run explicit collection,
retry it at exact fuel, replay it after a failed subsequent delivery, then stage an
ordinary output before publishing. They reopen, allocate a new Map from the free list
and request finalization separately. MemoryStore and SQLite compare all five delivery
receipts, the complete free lists before and after reuse, and the new owner's slot.

| Million-entry fixture | Cleared Map | Dropped owner |
| --- | ---: | ---: |
| Raw / whole guest fuel for GC | 211,025,920 / 3,220 | 210,894,848 / 3,218 |
| IDs freed and inserted in the SQLite membership index | 4,000,015 | 4,000,016 |
| New packed bytes in 977 segments | 16,000,060 | 16,000,064 |
| Observed WAL file size after publishing GC and ordinary output, bytes | 112,727,352 | 112,739,712 |
| Next foreground allocation, memberships deleted / inserted | 2,319 / 2,314 | 2,320 / 2,315 |
| Slot used for the next Map | 4,003,230 | 4,003,231 (retired owner) |

The later cold point on the cleared Map read one indexed Map row. Attachment also read
all **977 free-list segments**, transferring 16,000,060 allocator bytes before that
point completed. Untouched allocator segments stayed clean on the next publication.
This is a remaining selective-wake cost. WAL file length includes SQLite framing and
can reflect file reuse. It measures neither physical device writes nor peak transaction
scratch. Guest fuel prices the logical collection schedule independently of storage work.

On cold attach, the snapshot reader decodes the ordered free list, validates live
references against it and rebuilds the VM's membership marks. SQLite already answers
a point membership query for a selected Map reference. The next experiment should
measure whether the VM can use that index for root and reference validation and fetch
the tail of the ordered list on allocation. Compare the next slots allocated after
reopen and rollback with those from an uninterrupted VM. The
[selective-wake witness](../../../../../spec/holes/native-selective-wake-witness.md)
defines the read and memory measurements.

The [pinned release archive](native-release.tar.xz) includes per-phase counters, the
source and executable digests, exact Cargo features and an independent result checker.
The [native qualification archive](native-gates.tar.xz) records 172 Map, heap and
collection checks, 127 delivery checks and three pilot checks at revision `cbfd36c89`.
It includes their source fingerprints and per-case logs. The snapshot suite passed
757 tests with 22 ignored, SQLite passed 162 with seven ignored, and all 50 native
workflow tests passed. The registered checks explicitly ran the million-entry fixtures.

The [process-crash fixture](../../../../../../endo/tests/ironhorse_allocator_crash.rs)
uses a second guest with separate object keys and values. A child exits immediately
before or after SQLite commit, skipping normal rollback, shutdown and reply handling.
Both branches verify the recovered heap, frontier, output, packed order and every
SQLite membership row, and finish with the same separate finalization receipt.
The million-entry case published 4,000,005 free IDs. A notification consumed three.

The [policy controls](../../../../../../endo/tests/ironhorse_allocator_collection/policy.rs)
check rejection at one unit below the host recovery allowance and acceptance at the
exact allowance. They reopen a store with the matching catalog after a mismatched open
fails. A separate test prunes 4,097 retired SQLite rows from one copy of a checkpoint
and keeps them in a second copy. The next point lookup and finalization delivery
produce identical receipts and output on both copies.

## Why the foreground limit changed

G2 refused a valid wide collection at its 4,096-ID publication limit.
The first A1 experiment published it, then refused an ordinary publication during
separate notification. Allocations had crossed a 19-ID partial segment. The old quote
allowed 8,192 membership operations. The unpadded 4,097-entry fixture needed 8,204
for the cleared Map and 8,206 for the dropped owner.
The [earlier refusals](prior-limits.tar.xz) preserve the distinction.

A1 budgets for two full changed segments on both sides, or 16,384 old plus new IDs.
A staged collection at the committed predecessor can publish a much larger allocator
change. Other heap writes retain their own limits and the group publishes atomically.
G1 and G2 retain their earlier eligibility rules. Historical binaries continue to
read their own build-bound trial stores.

## Resident storage

The [MemoryStore projection probe](resident-capacity.tar.xz) used the measured
4,000,024-ID population from the earlier G2 refusal. It found capacity for 7,340,032
memberships in the initial insertion set. MemoryStore moved this set into committed
state. A later three-ID allocation needed temporary sets of capacity 3,584 each and
one 9,300-byte changed segment. These capacities count entries. Peak RSS for the
isolated probe process was 129,171,456 bytes, including input vectors and transient
growth. Full-VM scratch and device costs still require separate measurements.

## Reproduction

Use the repository's pinned Moddable submodule and generated XSnap bundles.
Run from the root with Rust 1.91.1. The ignored release cases build the full
million-entry populations.

```sh
export RUST_MIN_STACK=33554432
cargo +1.91.1 test --offline --locked --release -p endo --features native-delivery,publication-test-hooks --test ironhorse_allocator_collection -- --include-ignored --nocapture --test-threads=1
cargo +1.91.1 test --offline --locked --release -p endo --features native-delivery,publication-test-hooks --test ironhorse_allocator_crash -- --include-ignored --nocapture --test-threads=1
```
