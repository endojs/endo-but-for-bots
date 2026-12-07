# Full collection scratch in the M6 release history

The [measurement packet](measurement.tar.xz) runs the existing large collection history at
`5953667164517af56216474e6d8b1fe34e08886c` with Rust 1.91.1 in release mode.
The patch in the packet adds safe Rust instrumentation in a disposable checkout.
The histories retain 1,024 or 1,000,000 distinct object-valued Map entries with distinct object keys.
Each experiment starts after the point input and two grouped inputs were published.
A fresh SQLite process opens each copy of the same closed database.
Each fresh MemoryStore process rebuilds the same initial history before measurement.

At input 4, the collection arm stages explicit collection.
The control instead stages an empty consumer notification under the same fuel allowance.
Both publish that input, then stage and publish a consumer-initiated finalization notification at input 5.
Collection costs 547,946,496 raw fuel at 1,024 entries and 327,892,402,176 at one million, with no effects.
Both backends agree on the receipts and the later live Map result.
The notification after collection costs 8,544,168 raw and emits the finalizer and its reaction in order.
The control consumes zero raw fuel at inputs 4 and 5 and emits neither effect.

## Collector allocation counts

Each number is a measured allocation capacity in bytes or, for the sparse mark payload, a count
of occupied `u32` entries times four.
Both backends measured the same values at each size.

| Counted buffers | 1,024 entries | 1,000,000 entries |
| --- | ---: | ---: |
| Root vector | 11,008 | 11,008 |
| Peak mark worklist | 16,384 | 8,388,608 |
| Peak outgoing edge vector | 16,384 | 8,388,608 |
| Indexed radix vector | 8,196 | 8,000,004 |
| Peak ephemeron vector | 0 | 0 |
| Concurrent mark vectors | 32,768 | 16,777,216 |
| Occupied sparse mark payload at end of mark | 29,344 | 16,012,960 |
| Concurrent mark vectors plus occupied sparse mark payload | 45,744 | 24,780,872 |
| Sweep live-offset vector | 8,192 | 8,192 |
| Concurrent chunk copy, edit and prepared buffers | 158,544 | 158,544 |

The individual mark peaks can occur at different times.
The combined mark row measures the maximum observed overlap with the worklist and either the
current edge/radix buffers or the ephemeron vector.
Roots remain live across mark and sweep and add 11,008 bytes to either counted subset.
The mark vectors drop before sweep.
The sparse marks remain live during compaction.
The chunk peak combines its 65,536-byte copy buffer, 512-byte edit vector and 92,496 bytes of
prepared extents while the edit iterator still owns its allocation.
The live-offset vector remains in scope during compaction.
Adding the in-scope roots and live-offset vectors, and the occupied sparse mark payload, gives
a counted sweep overlap of 207,088 bytes at 1,024 and 16,190,704 bytes at one million.
The corresponding mark overlaps with roots are 56,752 and 24,791,880 bytes.
The mark and sweep subtotals describe successive phases.

These are counted subsets of collector allocations.
They omit B-tree node overhead and unused capacity, allocator metadata and transient reallocations,
the radix stack buckets, chunk-reader and other compactor internals, slot record residency growth,
and other VM or host work.
The measured growth in process RSS also includes materialized records and backend memory.

## Host observations

| Entries | Backend | Control peak RSS, bytes | Collection peak RSS, bytes | Control / collection operation, ms | Control / collection publication, ms |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1,024 | SQLite | 16,252,928 | 17,235,968 | 0.010 / 11.190 | 7.813 / 4.637 |
| 1,024 | MemoryStore | 16,384,000 | 16,662,528 | 0.001 / 3.301 | 0.092 / 0.333 |
| 1,000,000 | SQLite | 19,791,872 | 299,024,384 | 0.008 / 8,072.357 | 0.802 / 1.178 |
| 1,000,000 | MemoryStore | 949,043,200 | 1,208,221,696 | 0.001 / 1,787.781 | 0.120 / 0.432 |

These timings and OS high-water marks are single observations on macOS arm64.
Whole-process MemoryStore RSS includes the initial history.
Whole-process SQLite RSS includes catalog compilation, attach and the subsequent inputs.
The separate million-entry SQLite seed took 19.672 s and reached 816,676,864 bytes peak RSS.
The two measured million-entry SQLite attachments took 6.138 and 6.160 ms.
The million-entry collection operation samples reached 293,666,816 bytes RSS on SQLite
and 1,208,156,160 bytes on MemoryStore.
The 25 ms sampler missed short phases. Per-phase elapsed times remain in the packet,
including notification and its publication.

The million-entry SQLite collection process read 1,000,000 ordered Map rows across the
measured history. The control read zero ordered rows.
Each also read one selected Map row during the final point.
Across their entire fresh histories the processes transferred 189,256,967 and 201,375 logical
bytes, respectively, through the SQLite reader.
These backend counters describe Rust-facing records.
All macOS process block-I/O counters were zero, and the OS file cache was uncontrolled.
Physical device traffic, pager residency and the full VM scratch high-water remain unmeasured.

## Reproduction

Extract the packet and invoke its reproducer with the repository path.
The script requires the pinned Moddable submodule and the generated XSnap JS assets whose
hashes are recorded in the packet. The native test only links those assets.
Run with permission for macOS `time -l` and `ps` to read the local process statistics.
The script keeps the release target and outputs inside a new `/private/tmp` directory.

```sh
packet=$(mktemp -d /private/tmp/m6-packet.XXXXXX)
tar -xJf rust/engine/targets/native/evidence/m6/full-collection-scratch/measurement.tar.xz -C "$packet"
"$packet/reproduce.sh" "$PWD"
```
