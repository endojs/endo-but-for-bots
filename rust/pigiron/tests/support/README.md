# Native SQLite page probe

From the workspace root, run the two-scale numeric Map fixture with diagnostic counters in the
same SQLite amalgamation that the Rust test links:

```sh
rust/pigiron/tests/support/sqlite-page-probe.py
```

Pass `cold_guest_map` to include all million-entry object-key fixtures.
Pass `cold_guest_map_profile` to target formats 6 and 7.
Set `PIGIRON_SQLITE_PAGE_EVENTS=1` for individual acquisition and inspection events.
The harness disables individual events for its high-volume range, repeated-point and
retained-row controls.
The driver requires Python 3 and the regular native Rust and C build tools.
It verifies the SHA-256 digest of the C amalgamation shipped by `libsqlite3-sys` 0.28.0, then
uses a temporary Cargo target and a temporary source file for the instrumented build.
The Cargo registry and the shipping build stay untouched.

Each measured subprocess emits a `sqlite-probe` run identifier, five `sqlite-pages` rows,
and a `sqlite-work` row for each observed operation and purpose.
The rows classify the Map's entry, order and radix-mask point reads, its heap kind and
property point reads, the indexed-range control, other statements naming the physical
`pigiron_record` table, and remaining SQLite work.
The probe classifies point reads using the SQLite VM's actual SQL and parameter values.
The seeder supplies the Map identifier to the diagnostic so it can distinguish the Map's metadata
from unrelated heap records in the same table.
The guest still resolves the Map through its persisted global.

Each page row reports successful pager get calls, successful cache-only pager lookups, overflow page
reads that bypass the pager, and the sum of their full-page sizes.
A repeated acquisition contributes again even when the page is in cache.
The pager get hook folds any cache-only lookup it performs into the outer get.
The overflow hook counts the page requested by SQLite's B-tree overflow logic.
With individual events enabled, the output also gives the category, acquisition method, pager
handle, page number, and charged bytes between the fixture's phase markers.
Pager handles distinguish databases and connections within one subprocess.

The work rows count comparisons, cursor advances, B-tree payload accesses, VDBE column
and header processing, VFS read and write requests, successful file mappings, and selected
WAL-index, recovery and checkpoint operations.
The comparison byte charge includes the entire candidate cell and its envelope as a
conservative bound on bytes from the serialized record.
Column processing measures the length of the field extracted even if a cached cursor already
holds the row.
The VFS and WAL measurements overlap with some pager and B-tree measurements.
Interpret them independently.

A `map-candidate` comparison reaches the key column of a heap record owned by the
measured Map. Its byte charge includes the record header, key and cell envelope.
A `mixed-acquisition` tags the latest acquisition of that page if it was charged to
`record-other`. This tag occurs once per acquisition. Repeated comparisons still charge
their candidate bytes even if the cursor keeps the page.
The candidate detector requires a matching Heap namespace because SQLite can resolve
a namespace difference before comparing the key column.
This method covers the observed index comparison paths in the pinned SQLite build.
The remaining `record-other` work still requires attribution.

The fixture checks the two wake ceilings against the Map point and metadata acquisitions
and checks a conservative sum of the bytes from scoped inspection hooks, including mixed
candidate comparisons. The `sqlite-observed-collection` line separately reports the
acquisitions identified by both direct and mixed-purpose access.
The diagnostic test succeeds when its scoped assertions and negative controls pass.
Use the reported total to assess the full acquisition criterion.
The format 7 keys probes pair pager observations with the fixed successor read limits,
key identity, and dense/sparse fuel comparisons.
Their sparse fixtures represent a deleted interval by advancing the Map's next ordinal
before committing the measured checkpoint.
The repeated-point control must exceed the same budget even when SQLite reports zero full-scan
steps.
The indexed-range control counts cursor advances, returned records and bytes.
At 1,024 keys it advances the cursor 1,024 times across 15 pager acquisitions.
The retained-row control reprocesses a materialized 128-byte BLOB 4,096 times through
`hex()` and validates the result while issuing only four pager acquisitions.
The WAL control opens an otherwise ordinary fixture with a committed, uncheckpointed WAL
from a separate child and reconstructs its missing shared-memory index.
The wake emits the expected marker, while recovery and last-close checkpoint independently
exceed the byte ceiling. With events enabled the fixture verifies recovery occurs during open
and checkpoint events occur after syscall release.

WAL checkpoint events carry the database page number and the combined bytes to read its
frame and write the page. Page-level collection attribution for WAL copying remains open.
Other outstanding work includes byte accounting across all VDBE operations and retained Rust
values, retained-page processing outside the annotated B-tree paths, page rebalancing and
validation, and fixed per-class bounds for mixed heap and WAL operations.

## Observed runs

The instrumented native fixture on macOS recorded these full-page charges with the
shared-table SQLite runtime at `b49568117` and the fixture additions above.
The numeric dataset and delivery workload use the same seeding geometry as the original
page probe. The WAL setup runs only after the ordinary numeric fixture and its original
controls.

| Operation | 1,024 numeric keys | 1,000,000 numeric keys |
|---|---:|---:|
| Map hit or miss, including its metadata | 10 acquisitions, 40,960 bytes | 20 acquisitions, 81,920 bytes |
| Repeated point control, including Map metadata | 4,096 acquisitions, 16,777,216 bytes | 8,000,000 acquisitions, 32,768,000,000 bytes |
| Indexed range control | 15 acquisitions, 61,440 bytes | 11,746 acquisitions, 48,111,616 bytes |

On the shared `pigiron_record` B-tree, the extended probe recorded the following for the same
numeric fixture. Visit totals include only the direct reads and the acquisitions tagged by
mixed comparisons. The byte column charges one full page for each of those acquisitions.

| Operation | 1,024 numeric keys, ceiling 48 | 1,000,000 numeric keys, ceiling 84 |
|---|---:|---:|
| Four hits, direct plus mixed acquisitions | 81–83 visits, 331,776–339,968 bytes | 118–124 visits, 483,328–507,904 bytes |
| Two misses, direct plus mixed acquisitions | 52 visits, 212,992 bytes | 69 visits, 282,624 bytes |
| Pin, direct plus mixed acquisitions | 89 visits, 364,544 bytes | 125 visits, 512,000 bytes |
| Follow pin, mixed acquisitions | 57 visits, 233,472 bytes | 89 visits, 364,544 bytes |
| Ordinary hit or miss, WAL checkpoint after release | 8–14 frames, 65,536–114,688 bytes | 6–16 frames, 49,152–131,072 bytes |
| WAL control recovery | 154 frames, 634,480 bytes | 163 frames, 671,560 bytes |
| WAL control checkpoint after release | 165 frames, 1,351,680 bytes | 175 frames, 1,433,600 bytes |

Both fixtures fail the acquisition ceiling on hits and both pin operations.
The small fixture also fails on misses.
These totals exclude the WAL rows above because their collection content remains
unattributed. Within the tagged comparisons, the numeric hit or miss inspects the Map
candidate key more often than the cursor acquired its page. There were 56–117 mixed
candidate comparisons at 1,024 and 77–199 at 1,000,000.
The conservative scoped byte sums, before adding mixed pages, were 44,242–45,784 and
86,922–90,091 bytes. Those sums alone conceal the failed acquisition criterion.
The retained-row control recorded 1,576,960 bytes of `hex()` input and output work at each
size, despite only 16,384 bytes of charged acquisitions.

The million-object identity hit and fresh-object miss also charged 20 acquisitions and
81,920 bytes each in the direct Map point and metadata buckets.
The two traversal controls reported zero SQLite full-scan steps.

The million-entry object-key fixtures for formats 6 and 7 each charged 32 acquisitions
and 131,072 bytes in the direct Map buckets for both the hit and the miss.
These charges included four acquisitions for the entry point and 28 for Map metadata.
The hit read only the selected value's body, and the miss read no retained object body.
Neither point lookup read an order point or mask.
Including mixed acquisitions brings the format 6 hit and miss to 202 and 131 visits and
the format 7 hit and miss to 273 and 170 visits.

| Format 7 cold keys step | Mask reads | Order reads | Total Map page acquisitions | Guest fuel for the measured delivery |
|---|---:|---:|---:|---:|
| Adjacent successor | 16 | 1 | 72 | 68 |
| Successor beyond a million deleted positions | 20 | 1 | 89 | 68 |
| Ordinary exhaustion | 16 | 0 | 68 | 53 |
| Exhaustion with a million-position deleted suffix | 16 | 0 | 68 | 53 |

None of the measured keys steps read a point entry or a retained key or value body.
All measured deliveries reported zero SQLite full-scan steps.
