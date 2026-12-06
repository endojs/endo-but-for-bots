# Cold append at an extent boundary

An append that starts on an extent boundary writes into a new dirty row.
The previous row has no bytes in the write range and can stay cold.
An append into a partially occupied extent still loads its stored prefix
before rewriting the row.

The [regression fixture](../../../../../../ironhorse-vm/src/value/chunk_free_summary_tests.rs)
first runs any required header discovery, then makes the preceding row
unavailable.
Before the fix, allocating the new row failed on the injected historical
read.
After the fix, the allocation and dirty-row export succeed without changing
historical residency.
The fixture compares the new row and complete BLOC bytes against the
resident allocator with the hint available and absent.
The existing partial-tail fixture still requires the old row read.

## Paired observation

The probe specializes the [original raw fixture](../README.md) to an aligned
128 MiB high-water mark.
The dense geometry has one block per historical extent after extent zero.
The sparse geometry has one large block after extent zero.
Both select the same 8-byte old payload and append the same 8-byte payload.
For each geometry both builds run with the empty free-space hint available
and absent. Every history has zero reusable blocks.
A positive hint here models a trusted paired backing and does not exercise
publication admission. The [publication tests](../../chunk-summary/README.md)
cover that boundary.

The before build restores only the old unconditional tail-read condition.
The after build uses the aligned condition at
`61e0af39035a4cde982681ddf1b9821002e55703`.
Both contain the same sparse dirty directory and hint implementation.

| Geometry | Empty hint | Header-reader requests, before and after | Arena tail requests, before → after | Total backing bytes, before → after |
| --- | --- | ---: | ---: | ---: |
| Sparse | Absent | 2 | 1 → 0 | 196,608 → 131,072 |
| Sparse | Available | 0 | 1 → 0 | 65,536 → 0 |
| Dense | Absent | 2,048 | 1 → 0 | 134,283,264 → 134,217,728 |
| Dense | Available | 0 | 1 → 0 | 65,536 → 0 |

The hintless dense case still examines 2,049 historical headers.
Those temporary reads leave arena residency unchanged.
The old product branch additionally made the last old extent resident.
The new branch leaves it cold in all four cases.
A separate 8-byte selected read still faults one 65,536-byte row on a
cold arena and zero rows on a warm arena.

Attach still initializes 134,217,728 logical zero-placeholder bytes and
4,096 resident and unbacked directory entries.
The dirty directory starts empty.
Both builds scan zero dirty entries on clean export, one on export or
clear after an old edit, and one on the two-appends export.
The two-appends export copies 24 bytes.
Logical vector capacity grows from 128 to 256 MiB in both builds.
The counters neither measure page allocation nor claim a bound on RSS or
allocator copying.

[Observed rows](observed.tsv) are derived from the archived
[before](before.trace.gz) and [after](after.trace.gz) traces.
The verifier requires the same resident-oracle outputs, offsets, and
observation counts outside the first append.
The only first-append difference is one old-row request and copy.
There is no SQLite or guest receipt scope in this raw arena probe.

## Reproduction

Use Rust 1.91.1 with the locked offline Cargo cache.
The runner archives the pinned engine revision into a disposable tree, records the
source identifiers, and instruments the two variants only in that tree.

```sh
./run.sh /path/to/endo /tmp/aligned-append-traces
python3 -B summarize.py /tmp/aligned-append-traces/before.log \
  /tmp/aligned-append-traces/after.log > /tmp/aligned-append.tsv
diff -u observed.tsv /tmp/aligned-append.tsv
```
