# Chunk storage and RSS on cold indexed wake

Measured revision `61e0af39035a4cde982681ddf1b9821002e55703` on arm64 macOS
26.6.2, with Rust 1.91.1 and Apple clang 21.
The [probe](probe.rs) prepares a separate SQLite history for each payload size.
The seed keeps one indexed Map and 1, 16 or 128 MiB of string records alive.
Boot and other retained data add roughly 0.1 MiB to the persisted chunk length.
Each measured child opens the same closed seed for its size.
The no-VM child opens SQLite and reads the head.
The cold child uses the indexed native restore and delivery entry points.
The resident control performs the same restore and prefetches all chunk extents.
The evicted control then evicts every clean extent before running the same delivery.
The delivery reads a fixed Map value and string character, appends one 8-byte
Uint8Array payload with a 4-byte header, and emits `07 0b 00 00 00 00 00 00`.
Every VM arm settled at 3,607,624 raw.

## Observed allocation and residency

Memory quantities in the table are MiB.
The complete [observations](observed.json) give byte counts, allocator and task
readings at each phase, and per-child resource usage.

| Retained payload | No-VM open owned / RSS | Cold attach owned / RSS | Cold append owned / peak RSS | Resident append owned / peak RSS |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 0.20 / 11.00 | 1.79 / 14.50 | 2.92 / 16.95 | 2.92 / 17.22 |
| 16 | 0.20 / 11.09 | 16.81 / 14.23 | 32.94 / 14.84 | 33.09 / 31.12 |
| 128 | 0.20 / 10.97 | 128.92 / 14.50 | 257.05 / 15.08 | 258.29 / 144.41 |

Fresh attach requested a zeroed allocation with capacity equal to the persisted
chunk length.
At 128 MiB it requested 134,322,418 bytes and Darwin reported 134,332,416 usable
bytes for the identified Vec pointer.
It issued two logical chunk-row reads and retained one extent.
Relative to the no-VM stage in the same process, attach increased task virtual
size by 128.11 MiB and current RSS by 3.52 MiB.
Cold allocation therefore owns the historical-length address range with nearly
all of its extent bodies still cold.

The 12-byte block append called libc `realloc` on the same Vec in all sizes and
controls.
The Vec request doubled, from 134,322,418 to 268,644,836 bytes at 128 MiB, with
268,648,448 bytes usable after growth.
The task's virtual range grew by another 128.09 MiB.
The cold 128 MiB child's RSS rose by 0.58 MiB through the append, and its reported
peak was 15.08 MiB.
The 16 and 128 MiB reallocations completed at the original pointer in all
three VM modes.
The allocator moved the 1 MiB Vec in all three.
The observed pointers establish the allocator request and whether the address
changed, and there is no proportional increase in peak RSS during the large
cold appends.
They leave libc's internal copy volume, page remaps, and allocator-owned
temporary overlap unmeasured.

At each size, cold append issued two additional chunk-row reads.
The resident control had no additional chunk-row reads after prefetch.
At 128 MiB prefetch retained 2,050 extents and reached 144 MiB RSS.
Eviction left zero logical resident extents but kept the process at the same
144.03 MiB RSS and 130.17 MiB malloc-owned.
The next append faulted two rows again.
In this arena, eviction changes reuse of the row bodies and keeps the Vec storage.

## Measurement boundary

The [external C interposer](allocator.c) records large Darwin libc `calloc` and
`realloc` calls.
A safe trace hook, added to a disposable source tree, reports the Vec's address
and capacity without faulting any extents.
The sampler verifies that the allocator calls name the identified Vec exactly.
Published addresses use stable per-child labels.
The interposer samples actual malloc-zone bytes in use and reserved, and Mach task
RSS and virtual size, at each synchronized input wait.
The parent also reads each child's final peak RSS using `wait4`.
The Darwin malloc-zone peak field was zero here, so an allocator-owned maximum
can only be read as the largest sampled live count.
Malloc-zone reserved bytes and task virtual size measure different address-space
accounting.
The process-level peak RSS includes the sampler, compiler, SQLite and VM, with
one observation per arm and size.
A fresh child leaves the OS file cache unconstrained.
Logical chunk-row and extent counts measure adapter reads and VM residency
decisions, which can differ from physical storage requests or OS page faults.
The fixture excludes seed construction and publication from measured wake memory.

## Requirements for smaller placeholder allocation

The logical length and 32-bit offsets can remain stable while lazy backing stores
only faulted or newly written extents.
A sparse Rust directory would avoid an allocation for every historical byte
and can also avoid allocating one directory entry per untouched extent.
Keep the existing contiguous resident representation for eager reads if needed.
With extent buffers, one-extent borrows can stay zero-copy.
Cross-extent headers and payloads need explicit segmented reads or scoped staging,
since the existing `ChunkSlice` and mutable-slice interfaces currently promise
contiguous memory.
The latter requires an explicit write path or an infallible staged write-back
after admitting all necessary extents.
Bound that staging and preserve the existing failure order for TypedArray,
DataView, and multi-input operations that retain simultaneous reads.

A partial extent update must preserve the old row's remaining bytes.
An aligned append can allocate fresh extent storage without pulling a preceding row.
Keep dirty and backed status separate across eviction, failed publication, and a
successful commit against either the paired store or a twin.
Preserve the free-span index's knowledge boundary, smallest-fit and tie behavior,
and ensure fault validation finishes before mutations that would survive a
recoverable failure.
Snapshot export and compacting collection can use extent iteration or explicit
materialization as appropriate for those operations.
Ordinary attachment and an incremental append need separate bounds from those
whole-heap paths.
With true extent eviction, the arena can release owned backing buffers, although
the allocator may retain some freed memory or virtual ranges for reuse.

## Reproduction

Run [run.sh](run.sh) on macOS with clang, Python 3, Rust 1.91.1, and the offline
Cargo cache available.
The runner exports the pinned source into a disposable tree and builds an
instrumented binary and native observer there.

```sh
rust/engine/targets/native/evidence/m4/chunk-residency/run.sh > /tmp/chunk-residency.json
```

The runner asserts matched receipts and payloads, the Vec attribution, and full
logical eviction.
RSS, allocator reservation, and whether libc can grow a block in place can vary
across runs.
