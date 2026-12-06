# Cold allocation with nonempty chunk free space

The current cold capacity preflight reconstructs the entire free-space
index even when one fitting reusable span appears in the first historical
extent after the selected payload.
At 128 MiB it checks 4,096 block headers and requests 2,048 extent rows.
A direct allocation requests those rows and then loads the selected old
extent a second time through the arena residency path.
For the same request after preflight, only the selected extent loads.
Dirty export copies one extent and performs no backing read.

## Paired layouts and oracle

The [probe](probe.rs) runs the consensus VM at revision
`61e0af39035a4cde982681ddf1b9821002e55703`.
It holds the 8-byte selection at offset 4 and an 8-byte allocation request
fixed.
Each 64 KiB extent has two valid blocks. The nonempty fixtures are:

- **Early** and **Late** have one 16-byte reusable span in extent one or
  the penultimate extent.
- **Many** has a reusable span at the beginning of each extent after extent
  zero. Two 16-byte spans tie for best fit.
- **Exact** replaces the two tied spans with exact 12-byte fits.

The competing fixtures also have a 15-byte span that would leave an
unencodable 3-byte remainder, a 32-byte span, and spans of different
larger sizes.
The ordinary request consumes 12 bytes including its header.
A selected 16-byte span leaves a four-byte ordinary dead block.
The ceiling probe excludes the two best-fit addresses and recovers the
earlier 32-byte span, leaving a 20-byte encoded remainder.
It also checks that an address-space limit at the allocation end excludes
the span and that raising that exclusive limit by one admits it.
The width and count of blocks stay constant across the four layouts at
each prior size.

The probe calculates the expected span and address directly from layout
arithmetic and separately exercises the legacy resident allocator.
It checks the selected and allocated payload offsets, first and repeated
dirty rows byte for byte, and the legacy full-chain reference checks.
The ceiling probe compares its selected dirty row to the resident result.
The [observation counters](instrument.py) track source requests, the
temporary header reader and its per-extent cache, arena-resident reads,
selected write range, and export work.

## Observations

| Prior length | Headers at cold preflight | Temporary backing rows at preflight | Extra resident rows at direct first allocation |
| ---: | ---: | ---: | ---: |
| 1 MiB | 32 | 16 | 1 |
| 16 MiB | 512 | 256 | 1 |
| 128 MiB | 4,096 | 2,048 | 1 |

Setting the host ceiling one byte below the first admissible end refuses
the request after reading the same history and produces no dirty rows.
An exact capacity check and both address-limit checks after that
rebuild make no backing requests.
The first reuse writes 16 bytes for the ordinary short remainder or
12 bytes for an exact fit.
The ceiling-constrained larger-span reuse writes 20 bytes including the
new free marker.
All first reuses export one 65,536-byte extent and incur no backing read
during export.

A warm repeat makes no header-reader requests.
After consuming the sole hole it appends at the aligned end, so the
repeat uses no backing and creates a 12-byte dirty extent.
In the competing history it instead faults the other tied extent and
reuses that span.
Cumulative export copies 65,548 bytes in the one-hole cases and 131,072
bytes in the competing cases.
Temporary header-reader cache hits still grow with header and marker
count while total temporary transfers stay constant across the four
paired layouts at each byte length.

The [source trace](trace.gz) and [verified rows](observed.tsv) cover 12
cases and 144 phase observations.
Counts are logical calls and bytes through the actual native arena and
`PageSource` interfaces.
The scratch source generates each requested row from the same fixture
and does not retain a second history-sized backing image during the
lazy work.
The old selected payload is checked outside the read counters.
This probe excludes guest receipts, SQLite pager behavior, durable
publication and physical memory work.
The [persistent-index qualification](../../../../../spec/registries/native-chunk-free-spans.md)
records the additional evidence needed at those boundaries.

## Reproduction

Use Rust 1.91.1 and the locked offline Cargo cache.
The runner archives the pinned revision and adds source instrumentation
and the guest-free fixture only in a disposable tree.

```sh
./run.sh /path/to/endo /tmp/nonempty-chunk-spans.log
python3 -B summarize.py /tmp/nonempty-chunk-spans.log > /tmp/nonempty-chunk-spans.tsv
diff -u observed.tsv /tmp/nonempty-chunk-spans.tsv
```
