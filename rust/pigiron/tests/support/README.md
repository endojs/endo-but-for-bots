# Native SQLite page probe

From the workspace root, run the two-scale numeric Map fixture with diagnostic counters in the
same SQLite amalgamation that the Rust test links:

```sh
rust/pigiron/tests/support/sqlite-page-probe.py
```

Pass `cold_guest_map` to include all million-entry object-key fixtures.
Pass `cold_guest_map_profile` to target formats 6 and 7.
Pass `--set` to run the Set live-scale, retired-generation and sparse-order vectors.
An optional test-name filter after `--set` selects a narrower run.
Set `PIGIRON_SQLITE_HISTORICAL_LAYOUT=1` to run the same fixtures with the original shared
table schema, including the same logical formats, million-entry seeds, and controls.
Set `PIGIRON_SQLITE_PAGE_EVENTS=1` for individual acquisition and inspection events.
The harness disables individual events for its high-volume range, repeated-point and
retained-row controls.
The driver requires Python 3 and the regular native Rust and C build tools.
It verifies the SHA-256 digest of the C amalgamation shipped by `libsqlite3-sys` 0.28.0, then
uses a temporary Cargo target and a temporary source file for the instrumented build.
The Cargo registry and the shipping build stay untouched.

Each measured subprocess emits a `sqlite-probe` run identifier, five `sqlite-pages` rows,
and a `sqlite-work` row for each observed operation and purpose.
The rows classify the selected collection's membership, order and radix-mask point reads,
its heap kind and property point reads, the indexed-range control, other statements opening
a physical point table, and remaining SQLite work.
The probe classifies operations using compiled SQLite VM cursor opens and bound parameter values.
The seeder supplies the measured collection identifier and both physical root page numbers.
Index comparisons verify the cursor's actual root and decode candidate keys so mixed metadata
accesses can still be counted in either layout.
The guest still resolves the collection through its persisted global.

Each page row reports successful pager get calls, successful cache-only pager lookups, overflow page
reads that bypass the pager, and the sum of their full-page sizes.
A repeated acquisition contributes again even when the page is in cache.
The pager get hook folds any cache-only lookup it performs into the outer get.
The overflow hook counts the page requested by SQLite's B-tree overflow logic.
With individual events enabled, the output also gives the category, acquisition method, pager
handle, page number, and charged bytes between the fixture's phase markers.
Pager handles distinguish databases and connections within one subprocess.
A diagnostic-only `dbstat` pass after seeding inventories all pages owned by the dedicated
collection table, including overflow pages.
The cold subprocess opens that sidecar and checks its size without reading its contents
up front.
Only pager events read the single census byte for a touched page number, with a fixed
256-slot cache and unbuffered reads.
A separate `sqlite-ownership` line reports sidecar length, page lookups, and probe-only
bytes read.
The fixture checks that those lookups and reads are bounded by pager events.
An independent pager counter uses the database filename and page number to find collection
pages regardless of statement or cursor classification.
The ordinary wakes and traversal reads leave the collection B-tree intact.
The range control verifies that the sum of collection-owned pages and database header
acquisitions matches the pager acquisitions during the range.
The repeated-point control verifies its point acquisitions against the ownership census.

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
measured collection. The probe uses the same label for Map and Set runs. Its byte charge includes the record header, key and cell envelope.
A `mixed-acquisition` tags the latest acquisition of that page if it was charged to
`record-other`. This tag occurs once per acquisition. Repeated comparisons still charge
their candidate bytes even if the cursor keeps the page.
The candidate detector requires a matching Heap namespace because SQLite can resolve
a namespace difference before comparing the key column.
This method covers the observed index comparison paths in the pinned SQLite build.
The remaining `record-other` work still requires attribution.

The historical fixture reports direct and mixed-purpose acquisitions and conservative
scoped bytes while preserving its original scoped assertions and negative controls.
The split-layout fixture asserts both native ceilings against direct acquisitions,
mixed metadata acquisitions, and independently attributed collection acquisitions.
Its scoped byte total includes those full-page charges and the annotated inspection work.
The counters still leave unclassified work, including WAL and uninstrumented SQLite paths.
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

## Split-layout comparison

The same numeric wake fixtures produced these acquisition counts with the independently
checked physical roots and page ownership. Each total includes candidate-attributed
acquisitions of mixed heap metadata.

| Operation | Shared at 1,024, limit 48 | Split at 1,024, limit 48 | Shared at 1,000,000, limit 84 | Split at 1,000,000, limit 84 |
|---|---:|---:|---:|---:|
| Four hits | 81–83 | 10–11 | 118–124 | 20–21 |
| Two misses | 52 | 10 | 69 | 20 |
| Pin | 89 | 10 | 125 | 20 |
| Follow pin | 57 | 0 | 89 | 0 |

The highest split-layout scoped byte charges for the numeric wakes were 46,716 and
88,933 bytes at the respective sizes, including full-page acquisition charges.
The million-entry numeric hit subprocesses looked up 404–409 page numbers in the
35,139-byte diagnostic sidecar and read 16–21 bytes from it.
The indexed-range and repeated-point controls still visit all entries.
The retained-row and WAL recovery controls still exceed their byte budgets.


The million-entry object fixtures show the same effect.

| Logical format | Shared hit/miss | Split hit/miss |
|---|---:|---:|
| 1 | 68 / 38 | 20 / 20 |
| 6 | 202 / 131 | 32 / 32 |
| 7 | 273 / 170 | 59 / 53 |

The format 7 split counts include 27 and 21 mixed heap metadata acquisitions,
respectively.
The scoped byte totals including those pages were 247,368 and 222,656.
The format 7 split keys steps observed 72, 88, 68 and 68 attributed acquisitions
in the same order as the earlier traversal table.
These are successor and exhaustion workloads measured against their fixed
mask/order read and fuel checks.

### WAL control charges

The split-layout recovery control processed 154 frames and 634,480 bytes at 1,024
entries, and 158 frames and 650,960 bytes at one million.
Its deferred checkpoints processed 160 frames and 1,310,720 bytes at 1,024
entries, and 166 frames and 1,359,872 bytes at one million.
These are whole-control observations, with collection content still unattributed.

## One-entry Map update

Run the format 1 update vector with physical tracing from the workspace root.

```sh
PIGIRON_SQLITE_PAGE_EVENTS=1 rust/pigiron/tests/support/sqlite-page-probe.py \
  cold_guest_map_update_at_two_scales
```

For each scale the harness seeds a globally pinned Map and closes the writer cleanly.
The cold process starts from a copy of that checkpoint with fresh SQLite and application caches.
The guest replaces the middle entry with a different, already durable object using `Map.set`,
checks the returned Map and the new value by identity, and publishes the value's marker.
The observation checks the original ordinal, two reads and one write of the same entry key, and
zero order, mask, or unrelated object-body accesses.
Before release a separate reader still sees the original entry and no output.
After last close the parent reopens the checkpoint and verifies the replacement identity, an
unchanged neighboring identity, the collection size, and the outbound payload.
The warm process starts from the same checkpoint, warms the writer by executing and rolling back
the delivery savepoint, and verifies that the original identity is restored before retrying.
Cold and warm runs at both scales agree on logical classes, distinct dirty keys and guest fuel.

The split-layout run on macOS observed the following counters.
The scoped charges include point and metadata acquisitions, dedicated collection pages acquired by
other statements, and the annotated inspection bytes.
The whole-process counters also include bookkeeping and last-close work.
Adapter records and bytes include keys and record values.

| Cold update counter | 1,024 keys | 1,000,000 keys |
|---|---:|---:|
| Map entry reads / writes | 2 / 1 | 2 / 1 |
| Map entry read / write bytes | 70 / 35 | 70 / 35 |
| Total engine read bytes | 7,488 | 7,488 |
| Distinct engine dirty keys, including runtime and output staging | 18 | 18 |
| Guest fuel | 134 | 134 |
| Whole-process pager acquisitions | 352 | 605 |
| Scoped collection acquisitions / charged bytes | 25 / 106,703 | 51 / 216,771 |
| Map candidate comparisons / key and envelope bytes | 53 / 1,271 | 111 / 2,721 |
| Whole-process B-tree cursor advances | 45 | 54 |
| VFS read / write request bytes | 155,848 / 152,968 | 180,424 / 120,120 |
| Deferred checkpoint frames / read-plus-write bytes | 13 / 106,496 | 10 / 81,920 |
| Deferred checkpoint frames on seeded collection pages | 1 | 1 |
| Adapter records read / written | 96 / 31 | 96 / 31 |
| Adapter bytes read / written | 7,774 / 4,797 | 7,774 / 4,797 |
| SQLite VM steps / adapter full-scan steps | 2,810 / 0 | 2,810 / 0 |

There were no WAL recovery frames in either cold run.
With individual events enabled, the fixture also checks database reads during open and execution,
WAL sync before release, and WAL reads, database writes, and database sync during last close.
An indexed range reconstruction would exceed the cursor advance limit, repeated point
reconstruction would exceed the logical or candidate limits, and a serialized collection with
one object identity per key would exceed the fixed engine transfer budget.
The update uses a fixed-width value on an existing key.
The collection checkpoint frame is attributed with the seed's ownership census, which covers
preexisting collection pages.
The measured scope is the annotated SQLite paths and VFS request bytes for a same-size
replacement.
Physical disk traffic, unannotated SQLite opcode accesses, and leaf splits fall outside that
scope.


## Cold bound Map lookup in native profile 47

The fixture seeds a Map with distinct object keys and ordinary object values at 1,024 and
1,000,000 entries.
It binds `Map.prototype.get` to the Map, persists the bound function and middle key, and closes
the seeder.
A fresh process runs the admitted lookup, reads the selected value's marker and publishes the
syscall.
The parent checks the committed marker and selected value identity against its independent seed
records.
The observer includes the bytes exposed through the profile's bounded pre-copy reads.
The SQLite probe runs from before open through the last connection close.

```sh
CARGO_PROFILE_TEST_OPT_LEVEL=2 CARGO_PROFILE_TEST_DEBUG=1 CARGO_INCREMENTAL=0 \
  python3 rust/pigiron/tests/support/sqlite-page-probe.py \
  cold_bound_object_map_profile47_at_two_scales --exact --ignored
```

Run `cold_bound_object_map_profile44_at_two_scales` with the same command to reproduce
the historical profile 44 proof.

The profile 47 run used physical layout 3 on arm64 macOS with the pinned SQLite amalgamation.

| Counter | 1,024 entries | 1,000,000 entries |
| --- | ---: | ---: |
| Logical reads / bytes, including keys | 134 / 7,143 | 134 / 7,143 |
| Map entry reads / writes | 1 / 0 | 1 / 0 |
| Selected / unrelated value bodies read | 1 / 0 | 1 / 0 |
| Guest fuel | 68 | 68 |
| Adapter records read / written | 117 / 35 | 117 / 35 |
| Adapter bytes read / written | 7,371 / 4,759 | 7,371 / 4,759 |
| Tracked SQLite VM steps / full-scan steps | 8,750 / 0 | 8,750 / 0 |
| Separate RegExp schema VM steps / full-scan steps | 876 / 156 | 876 / 156 |
| Whole-process pager acquisitions | 855 | 1,052 |
| Scoped collection acquisitions / charged bytes | 36 / 149,547 | 41 / 171,061 |
| Mixed acquisitions included in scope | 25 | 25 |
| VFS read / write request bytes | 307,400 / 411,380 | 352,456 / 374,432 |
| Last-close checkpoint frames / frames on collection pages | 20 / 0 | 17 / 0 |

The 48- and 84-acquisition ceilings account for cache-served visits, and the scoped byte ceilings
are the corresponding page counts multiplied by 4,096 bytes.
The [cold-read budget decision](../../spec/decisions/cold-read-budget.md) derives those provisional
ceilings from a base-two search depth with room for auxiliary visits.
The measured counts leave both ceilings intact.
The VFS counters report requests, and the probe's scoped charges cover the annotated SQLite paths.


## Cold Set composition in native SQLite

Run the same strict guest workloads in fresh processes at 1,024 and 1,000,000 live
reference members. Each fixture also retains four older generations. The first
`has` callback receives one member. A keys-based Boolean decision tests one
membership point and closes the iterator. A throwing keys iterator exercises
capture without reading the original members. One-result intersection exercises
both the read and the durable writes for a new independent Set.

```sh
CARGO_PROFILE_TEST_DEBUG=1 CARGO_INCREMENTAL=0 \
  python3 rust/pigiron/tests/support/sqlite-page-probe.py --set \
  cold_guest_set_composition_at_two_scales --exact
```

The table records the pre-optimization physical layout 2 baseline on macOS.
Scoped page visits include cache-served acquisitions; charged bytes include
index inspection and attributable WAL checkpoint work. These figures use
the original page-ownership census. Pages acquired by a newly growing collection
tree require independent end-of-run attribution.

| Guest workload | Fuel at either size | Visits, 1,024 / 1,000,000 | Charged bytes, 1,024 / 1,000,000 |
| --- | ---: | ---: | ---: |
| Subset size shortcut | 76 | 14 / 21 | 59,460 / 89,540 |
| Superset size shortcut | 78 | 14 / 21 | 59,460 / 89,540 |
| First has hit or miss | 117 | 67 / 92 | 285,877 / 395,445 |
| First keys hit | 203 | 19 / 28 | 80,784 / 119,462 |
| First keys miss | 203 | 19 / 28 | 80,760 / 119,438 |
| First keys throw, difference / union | 153 / 152 | 14 / 21 | 59,460 / 89,540 |
| Intersection returning one member | 205 | 88 / 110 | 419,395 / 541,538 |

Each matched trace had identical logical reads, writes and guest fuel across scales,
with zero full-scan steps and zero unrelated member-body reads.
The first has decisions and one-result intersection **exceed** the inherited 48/84
page and 196,608/344,064 byte limits at both scales.
The native instrumented test enforces these limits for each fixed-prefix operation.
A separate 1,024-member full union copy consumed 9,365 fuel and wrote 1,024 result
members. Its result size requires linear work.

For the same guest programs on physical layout 3, the probe now attributes both collection
trees, pages held at either endpoint, and collection pages allocated within the trace.
The holdout preserves cardinality, deletes the first 16 live positions, reinserts those
members in reverse order, and selects different hit and miss keys.
All nine fixed-prefix workloads passed at both sizes for both insertion orders.

| Layout 3 workload | Visits, 1,024 / 1,000,000 | Charged bytes, 1,024 / 1,000,000 |
| --- | ---: | ---: |
| First has hit, original order | 23 / 40 | 98,870 / 172,013 |
| First has hit, reordered | 23 / 40 | 98,931 / 171,382 |
| Intersection returning one member, original order | 30 / 46 | 152,002 / 220,685 |
| Intersection returning one member, reordered | 30 / 46 | 152,211 / 220,095 |

The fixed-prefix adapter thresholds were set before the holdout from layout 2 calibration
maxima of 198 reads, 10,509 read bytes, 157 writes and 8,049 write bytes.
The fixture allows 256 reads, 16 KiB read bytes, 192 writes and 12 KiB write bytes.
The maximum observed whole-process traffic in that calibration was 1,755 pager visits
and 296,564 bytes of VFS writes. The independent whole-process gates allow 2,048 visits
and 512 KiB of VFS traffic in either direction. The original scoped page and byte limits
apply in addition. The result checkpoint processed three collection frames in each run.
