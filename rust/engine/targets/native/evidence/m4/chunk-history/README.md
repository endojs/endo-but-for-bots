# Lazy chunk history at the native VM boundary

At 128 MiB of prior history, the first 8-byte append on a cold dense
`ChunkArena` requested 128 MiB plus one 64 KiB extent from backing.
The free-space index rebuild requested all 2,048 historical extents and
validated 2,049 block headers.
The append then requested the old tail again through the arena residency
path, although the new block started at the next extent boundary.
The second identical append made no backing requests.
The sparse control used the same high-water mark and work and requested
only three extents on its first append.

The first-use priority is the free-space index reconstruction.
A persisted index for a new representation would need to preserve reuse
ordering and corruption checks, and leave the full-chain reader available
for legacy images.
Moving the scan out of attach still leaves the first allocation exposed to
historical block count and distribution.
The duplicate tail fetch and eager placeholders are separate costs.

## Paired geometry and checks

The [probe](probe.rs) uses the actual `ChunkArena` and its native
`PageSource` boundary under the consensus feature at revision
`bbc04928f8271b8e0a13c5c6f9b418f09249ba2a`.
Each pair has the same valid BLOC header layout in extent zero, an 8-byte
payload at offset 4, and the same prior length.
After extent zero, the dense layout has an ordinary block per extent.
The sparse layout has one spanning block.
Both layouts have no reusable blocks.
The source generates only the requested extent and keeps two scalar totals.
There are no Maps, slot reads, or observer-created guest allocations.

The probe opens a fresh arena for the edit and a separate cold arena for
the appends.
It reads the selected payload cold and warm, writes the same two-byte
subrange four times, and exports and clears dirty state.
It appends two fixed 8-byte payloads in the second arena and exports once.
The legacy resident reader validates both BLOC layouts and rejects an
interior pointer.
The baseline and observed builds both match the legacy resident payloads,
append offsets, and complete dirty extent rows byte for byte.
The independent source counts agree between the builds and reconcile
with the observed backing paths.

## Logical observations

| Prior length | Extents | Attach directory entries initialized | Dirty scan after one old edit | Dense first-append requests | Sparse first-append requests |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 MiB | 16 | 48 | 16 | 17 | 3 |
| 16 MiB | 256 | 768 | 256 | 257 | 3 |
| 128 MiB | 2,048 | 6,144 | 2,048 | 2,049 | 3 |

- Attach created a zero-filled placeholder vector of the full prior length
  and three directory entries per extent across residency, dirty and unbacked
  state. It requested no backing bytes.
- A cold selected read viewed 4 header bytes and 8 payload bytes, and
  faulted one 64 KiB extent. A warm read viewed the same 12 bytes and
  requested no backing. The four writes also requested no backing.
- Dirty export and clear each traversed the full tracked directory.
  Clean export traversed the same directory and copied zero bytes.
  One dirty historical extent copied 65,536 bytes. The two appends dirtied
  one new extent, so export scanned one additional entry and copied 24 bytes.
- The cold append copied 12 new bytes in either geometry, including its
  header. The chain reader's temporary cache served one repeated initial
  header read and populated no arena-resident extents. The old tail fetch
  populated one arena extent.
- At 128 MiB the vector's reported capacity grew from 134,217,728 to
  268,435,456 bytes on the first append in both builds. These are logical
  vector capacities. The probe does not track allocator copies, committed
  pages, page faults, or peak memory.

[Observed rows](observed.tsv) separate arena and temporary-reader requests,
resident and temporary-cache service, logical views, directory scans, and
exported bytes. The archived [baseline](baseline.trace.gz) and
[observed](observed.trace.gz) traces retain the phase records used by the
verifier. Close covers dropping the arena. No allocator or source-disposal
work is attributed by these counters.

This is a subsystem experiment. It excludes publication receipts, SQLite
and operating-system I/O, slot and side-table restore, and mixed free-block
histories. The backing byte counts are requests at the `PageSource`
interface. They do not measure storage-device traffic.

## Reproduction

Use Rust 1.91.1 and the locked offline Cargo dependencies.
The runner archives the pinned engine sources into a disposable tree.
The baseline adds only the test fixture.
The observed build also instruments the chunk operations.
Both build and run with the same consensus feature set.

```sh
./run.sh /path/to/endo /tmp/chunk-history-traces
python3 -B summarize.py /tmp/chunk-history-traces/baseline.log \
  /tmp/chunk-history-traces/observed.log > /tmp/chunk-history.tsv
diff -u observed.tsv /tmp/chunk-history.tsv
```
