# Grouped publication with a live object-valued Map

The [grouped live-Map vector](../../../../spec/registries/native-combined-release-vector.md#grouped-delivery-while-the-map-remains-live)
keeps a child closure at numeric Map key 1 and a distinct object at each remaining key.
A hardens a Uint8Array, writes through its overlapping alias and calls the closure.
B settles the child's awaited Promise. With one fewer unit of fuel B has already
changed the captured state before the delivery refuses.
The consumer retains the private A receipt, discards the failed VM, reconstructs A
from the predecessor, checks its receipt and staged state, and retries B.
Both successful inputs publish in one SQLite commit.

The [independent reader](../../fixtures/native-aot-indexed-closure-objects/staged.py)
checks every committed Map value and its marker outside the measured guest process.
During refusal the writer pauses at a stable point. The SQLite adapter holds an
exclusive lock, so the observer copies the database and its WAL while the writer is
still paused and lets SQLite recover that copy independently.
It compares the predecessor tables before allowing the writer to continue.
Separate writer exits immediately before and after commit check recovery on both sides.

The funded group emitted three records from A and five from B.
The one-short B ran 106,715 dispatches. Its last settled debit was 7,001,138,000 raw
units and the attempted total was 7,001,301,560.
Retry with exactly 106,831 whole units completed with zero remaining fuel.
Both SQLite writer exits recovered the expected heap and ordered outputs.
The postcommit reader found two consumed inputs in one publication with eight output records.
It executed zero inputs to recover that publication.

| Current live Map entries | Collection fuel, whole units | Map rows traced by GC | Direct slot records during GC | Cold selected Map rows | Cold direct filler reads | Filler objects on transferred pages |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 6,537 | 1,024 | 5,570 | 1 | 0 | 81 |
| 1,000,000 | 3,003,465 | 1,000,000 | 2,003,522 | 1 | 0 | 17 |

Collection emitted zero records. A later notification emitted the child callback's
`[11, 7]` and its reaction's `[111, 7]`. Repeating notification emitted nothing.
The cold point confirmed shared home and capture, alias bytes and the cleared weak target.
It used 407 whole units at both sizes, with 3,449 direct slot reads, one full slot page
and four chunk extents through publication.
The uninterrupted funded MemoryStore control used the same StoreSession across the group
and every subsequent publication. Its receipts, ordered output, allocator geometry and
small-section hashes matched the SQLite history. A second MemoryStore control exercised retry.

The native fixture uses M6A1, three million VM slots and a 256 MiB chunk arena.
The selected Large collector admits up to 4,194,304 slots, one million current Map rows
and 4 MiB of chunk data.
Numeric key 1 selects a child closure. The [object-key control](shared-child-pruning.md)
has separate coverage at smaller geometry.
Run both sizes from the repository root.

```sh
python3 -B rust/engine/targets/native/fixtures/native-aot-indexed-closure-objects/staged.py
```

## Physical pruning while the million entries stay live

The [physical fork observer](../../fixtures/native-aot-indexed-closure-objects/staged_pruning.py)
starts with two entries. A verified guest script saves both values, clears the Map and
reinserts them. Subsequent guest inputs fill the new generation under normal limits.
Each publication wrote at most 512 Map rows and 33,312 measured Map payload bytes.

| Current rows at fork | Preparation inputs | Publications | Closed SQLite bytes | Preparation time on measured machine |
| ---: | ---: | ---: | ---: | ---: |
| 1,024 | 17 | 3 | 634,880 | 0.20 s |
| 1,000,000 | 15,626 | 1,955 | 211,857,408 | 78.63 s |

One SQLite copy retained both retired rows. On the other, three successive one-row
maintenance requests removed one, one and zero rows.
The observer checked both removed rows' keys, identities and generation and inspected
all one million current values independently of the guest.
In both copies the one-short B refused after the same debit, the exact retry preserved
A and the grouped output matched the funded control.
The reader recomputed the publication transition digests, including the absolute input
positions above 255. Both histories reopened at frontier 15,632 and revision 1,960.
Their ordered effects and fuel agreed. The table comparison accounted for the two
retired rows and each successful commit's independently generated pairing token.

In each million-entry history GC visited all one million rows. The cold point read one
row and 3,449 direct slot records. Its one full slot page contained 35 unrelated filler
objects. None was read individually.
The fork comparison took 123.28 seconds after preparation.
Process exits around the group commit use the base history above.

A separate control checked the retained view's extensibility before A, after A,
after reconstructing A and after cold reopen.
A throwaway script omitting the harden operation emitted the same expected bytes but
failed that integrity check.

```sh
python3 -B rust/engine/targets/native/fixtures/native-aot-indexed-closure-objects/staged_pruning.py
```
