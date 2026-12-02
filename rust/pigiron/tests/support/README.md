# Native SQLite page probe

From the workspace root, run the two-scale numeric Map fixture with diagnostic counters in the
same SQLite amalgamation that the Rust test links:

```sh
rust/pigiron/tests/support/sqlite-page-probe.py
```

Pass `cold_guest_map` to include all million-entry object-key fixtures.
Pass `cold_guest_map_profile` to target formats 6 and 7.
Set `PIGIRON_SQLITE_PAGE_EVENTS=1` for individual acquisition events on bounded runs.
The driver requires Python 3 and the regular native Rust and C build tools.
It verifies the SHA-256 digest of the C amalgamation shipped by `libsqlite3-sys` 0.28.0, then
uses a temporary Cargo target and a temporary source file for the instrumented build.
The Cargo registry and the shipping build stay untouched.

Each measured subprocess emits four `sqlite-pages` rows.
They classify the Map's entry, order and radix-mask point reads, its heap kind and property
point reads, the indexed-range control, and remaining SQLite work.
The probe classifies point reads using the SQLite VM's actual SQL and parameter values.
The seeder supplies the Map identifier to the diagnostic so it can distinguish the Map's metadata
from unrelated heap records in the same table.
The guest still resolves the Map through its persisted global.

Each row reports successful pager get calls, successful cache-only pager lookups, overflow page
reads that bypass the pager, and the sum of their full-page sizes.
A repeated acquisition contributes again even when the page is in cache.
The pager get hook folds any cache-only lookup it performs into the outer get.
The overflow hook counts the page requested by SQLite's B-tree overflow logic.
With individual events enabled, the output also gives the category, acquisition method, pager
handle, page number, and charged bytes between the fixture's phase markers.
Pager handles distinguish databases and connections within one subprocess.

The fixture checks the two wake ceilings against the combined Map point and metadata page charges.
The format 7 keys probes pair pager observations with the fixed successor read limits,
key identity, and dense/sparse fuel comparisons.
Their sparse fixtures represent a deleted interval by advancing the Map's next ordinal
before committing the measured checkpoint.
The repeated-point control must exceed the same budget even when SQLite reports zero full-scan
steps.
The indexed-range control pairs the acquired pages with its separate measurement of returned
records and bytes.

This is a scoped acquisition measurement.
It still needs complementary evidence for retained-page inspection and repeated processing,
internal bytes beyond the full-page charge, and direct work outside these hooks such as WAL
maintenance.
The `other` bucket includes both fixed work and work without a known collection attribution.
The existing independent Rust counters and negative controls remain necessary for interpreting
these results.

## Observed runs

The instrumented native fixture on macOS recorded these full-page charges.

| Operation | 1,024 numeric keys | 1,000,000 numeric keys |
|---|---:|---:|
| Map hit or miss, including its metadata | 10 acquisitions, 40,960 bytes | 20 acquisitions, 81,920 bytes |
| Repeated point control, including Map metadata | 4,096 acquisitions, 16,777,216 bytes | 8,000,000 acquisitions, 32,768,000,000 bytes |
| Indexed range control | 15 acquisitions, 61,440 bytes | 11,746 acquisitions, 48,111,616 bytes |

The million-object identity hit and fresh-object miss also charged 20 acquisitions and 81,920
bytes each for the Map point and metadata reads.
The two traversal controls reported zero SQLite full-scan steps.

The million-entry object-key fixtures for formats 6 and 7 each charged 32 Map page
acquisitions and 131,072 bytes for both the hit and the miss.
These charges included four acquisitions for the entry point and 28 for Map metadata.
The hit read only the selected value's body, and the miss read no retained object body.
Neither point lookup read an order point or mask.

| Format 7 cold keys step | Mask reads | Order reads | Total Map page acquisitions | Guest fuel for the measured delivery |
|---|---:|---:|---:|---:|
| Adjacent successor | 16 | 1 | 72 | 68 |
| Successor beyond a million deleted positions | 20 | 1 | 89 | 68 |
| Ordinary exhaustion | 16 | 0 | 68 | 53 |
| Exhaustion with a million-position deleted suffix | 16 | 0 | 68 | 53 |

None of the measured keys steps read a point entry or a retained key or value body.
All measured deliveries reported zero SQLite full-scan steps.
