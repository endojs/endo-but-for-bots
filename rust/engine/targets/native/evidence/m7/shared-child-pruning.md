# Physical pruning on a shared-child checkpoint

The [combined release vector](../../../../spec/registries/native-combined-release-vector.md#physical-pruning-with-a-retained-child)
compares two SQLite copies of the same committed heap.
Only one copy receives physical maintenance.
Each copy keeps the child closure, its suspended async activation and a pending
finalization registration.

## Trial geometry and an object key

The [native integration test](../../../../../endo/ironhorse-store-sqlite/tests/native_aot_indexed_child.rs)
retains an object key for the child closure, clears the Map and restores its three entries.
The retired generation still contains the previous three rows when the writer closes.
Both runs start from that file, with 3,442 allocated slots and 112,680 chunk bytes.
Four detached prune requests on M6P1 returned 1, 1, 1 and 0 rows.
Their observed WAL growth was 8,272, 8,272, 8,272 and 0 bytes.
The three current rows, logical Map inventory, manifest, heap and ordered output
matched the predecessor after every slice.

Both runs spent 3,385 whole fuel units on collection and compacted the chunk arena to
65,675 bytes.
With 3,384 units they refused the same attempted raw debit of 221,839,360 after
settling 221,773,824.
The first observation proved that the object key still identified the selected closure.
It read `[17, 19, 23]` through the full view and `[19, 23]` through the overlapping
view, then observed `[17, 19, 31]` through the full view after writing through the alias.
The resumed continuation emitted `[11]`, `[13]`, `[14]`, `[15]` and `[21]`.
Its final probe distinguished the shared and isolated captures with `[1, 0]`.
A later notification emitted the child callback's `[11, 7]` followed by its queued
job's `[111, 7]`.
The next notification after reopen returned an empty output list.
Each arm reconciled its own publication proofs before comparing ordered records and receipts.

Run the focused control from the repository root.

```sh
RUST_MIN_STACK=33554432 cargo test --locked -p ironhorse-store-sqlite \
  --features ironhorse-vm/consensus,ironhorse-vm/native-view-harden \
  --test native_aot_indexed_child shared_child_collection_matches_after_pruning_retired_rows \
  -- --exact --show-output
```

## Large geometry on the allocator publication profile

The [fresh-process observer](../../fixtures/native-aot-indexed-closure-objects/pruning.py)
checks all the original keys, their distinct referenced objects and their filler markers.
The guest then saves the selected closure, clears the Map and reinserts that closure.
Collection therefore sees one live Map row at both sizes.
The separate [live-Map collection test](shared-child-collection.md#large-indexed-closure-history)
covers exact tracing with all one million entries still live.

| Original Map entries | Retired rows after first 1,024-row slice | Retired rows after drain | Free VM slots after collection | SQLite free pages before / after pruning | SQLite file bytes after pruning |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 0 | 0 | 2,107 | 7 / 29 | 655,360 |
| 1,000,000 | 998,976 | 0 | 2,000,059 | 7 / 23,132 | 206,536,704 |

The million-row drain took 977 further requests including its terminal zero.
An additional request returned zero at the same publication head.
The deferred copy retained every obsolete row.
The pruned copy had more pages available for reuse and both copies had the same file size.
Collection spent 3,467 whole fuel units and ran zero guest dispatches.
At 3,466 units it refused the same attempted debit of 227,213,312 raw units after
settling 227,147,776.
After each SQLite writer reopened, the first observation settled the suspended await,
checked that the selected closure still matched its saved alias and observed the dead
target through its weak reference.
Writing through a view at offset one changed the overlapping original buffer.
The first notification published `[11, 7]` and `[111, 7]`.
The later notification had no output or guest dispatches.

At both sizes the observer interrupted a separate writer on each side of the SQLite
commit for that first notification.
Before commit, the predecessor remained intact with cleanup still pending.
After commit, a fresh process recovered both ordered records.
It observed the same closure, buffer and cleanup count as the acknowledged run,
then invoked notification again and verified that no further record appeared.
The 1,024-entry fixture also interrupts a physical pruning slice and the empty-output
collection publication on either side of commit.

At each size a MemoryStore run applied the same six inputs in one process, opening a
fresh VM session at each publication.
Its receipts, ordered output, allocator geometry and small-section fingerprints
matched SQLite through the empty second notification.

The first cold point settled the await and ran the associated jobs.
The second point checked the child and its aliases after notification.
Each selected one Map row regardless of the number of physically retained obsolete rows.
The counters below cover attachment, guest execution and publication on the SQLite store.
One logical Map row can share a physical page with additional data.

| Initial population | Cold point | Slot records | Full slot pages | Total logical bytes | Ordered free-list segment bytes | Indexed free-membership queries |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 1,024 | Settle await | 3,436 | 3 | 431,129 | 8,428 | 174,238 |
| 1,000,000 | Settle await | 3,436 | 3 | 420,633 | 4,844 | 174,238 |
| 1,024 | After notification | 3,472 | 2 | 277,731 | 8,228 | 26,443 |
| 1,000,000 | After notification | 3,472 | 2 | 272,059 | 4,644 | 26,443 |

Each point loaded one ordered free-list segment during guest execution.
Attachment and publication issued only point queries to check free-slot membership.
The phase counts matched at both sizes.

| Cold point | Attachment queries / distinct slots | Guest queries / distinct slots | Publication queries / distinct slots | Distinct slots across phases |
| --- | ---: | ---: | ---: | ---: |
| Settle await | 25,263 / 3,441 | 148,693 / 224 | 282 / 59 | 3,448 |
| After notification | 25,453 / 3,480 | 686 / 130 | 304 / 70 | 3,487 |

These figures use the Cargo debug profile, where slot access asserts liveness.
The [release-build comparison](allocator-membership-builds/README.md) traces the same
point operation with those assertions disabled and attributes the remaining queries to
attachment, guest execution and publication.
These counters measure logical store requests. Device reads require separate measurement.
At `7df263083` the guest observation completed and then publication faulted while
serializing Promise state with a borrowed SQLite writer.
At `5a4f8dd9d` the serializer obtains committed slot membership from the already
paired writer and the arena applies local allocations and frees first.
Both histories published the resumed guest state and reopened successfully.

Run both population sizes from the repository root.

```sh
python3 -B rust/engine/targets/native/fixtures/native-aot-indexed-closure-objects/pruning.py
```
