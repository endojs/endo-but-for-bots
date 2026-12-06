# Trial 1 — IronHorse indexed Map storage

**The native prototype supported selective Map lookup and mutation.**
The million-object-key lookup fell from a median of 439 ms to 8 ms from fresh-process open
through checkpoint and close.
A replacement and an insertion each published one entry plus its Map header, and preserved
it across reopen.
Exact GC traced the indexed Map from the store, reclaimed an unrelated cycle, and preserved
the value reachable only through the Map.
Heap-sized metadata, page-wide decoding, and costly full traversal still matter for the
engine decision.

## Setup

IronHorse `017ebfbe424fdb575b5e151d6496b8ef79774171`, meter 10, store schema 38,
daemon-side SQLite 3.45.0 via `rusqlite` 0.31 with WAL and `synchronous=FULL`.
The release build used Rust 1.88.0, overflow checks, and the default platform math provider
on Darwin arm64, macOS 26.6.2, Apple M3 Max, 48 GB RAM.
The default ceilings are 1,000,000 slots and 256 MiB of chunk space.
Both arms use 16,000,000 slots and 512 MiB of chunk space for seed and execution.
The million numbered-key fixture occupies 2,001,123 slots, and the million object-key
fixture occupies 4,001,123.
Object keys and values have independent identities.
The guest reads the midpoint value's numeric `marker`, probes a new object with the same
shape and fields for the identity miss, and checks the sequence of markers for iteration.
The driver observes the guest's scalar completion value through the real native interpreter.

The stock lazy path was first run with store-call counters.
For the paired runs, both arms use the same benchmark binary and independent copies of
closed fixtures, with the indexed branch inactive in the stock arm.
Five fresh processes per arm and input alternate arm order.
The timer starts after compilation and covers open, lazy attachment, relink and guest execution,
durable checkpoint, session drop, and SQLite close.
It excludes cloning, seeding, and index conversion.
The OS cache was uncontrolled.
These are local wall-time observations, and the logical row counts below come from the Rust
store boundary.
All 175 paired operations agreed on the result and raw meter delta.

## Cold lookup and checkpoint

| Key fixture | Stock median total | Indexed median total | Stock slot-row reads on attach | Indexed slot-row reads on attach / guest | Stock / indexed peak RSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1,024 numbered keys | 3.67 ms | 3.82 ms | 14 | 7 / 1 | 8.1 / 7.8 MiB |
| 1,000,000 numbered keys | 335 ms | 7.12 ms | 7,818 | 7 / 1 | 470 / 15.8 MiB |
| 1,024 object keys | 3.65 ms | 3.96 ms | 22 | 7 / 1 | 8.2 / 7.9 MiB |
| 1,000,000 object keys | 439 ms | 8.04 ms | 15,631 | 7 / 1 | 514 / 12.3 MiB |
| 1,024 object keys and 1,000,000 unrelated ordinary objects | 6.11 ms | 6.08 ms | 23 | 7 / 1 | 16.4 / 15.8 MiB |

In the stock path, the `COLL` payload grows from 40,977 B to 40,000,017 B.
Bulk restore checks each reference's target kind through the slot arena, so object-valued Maps
faulted every slot page for both key modes in the large fixtures.
The first lookup also built the pending key index.
A separate million-object trace found that the first read checkpoint extracted a million
entries and spent 125 ms encoding and hashing the selected sections, with zero `COLL` bytes
submitted.
The dirty bit from restore causes that first extraction, and the unchanged digest suppresses
the SQL update.
An arithmetic-only delivery still took a 389 ms median total on that fixture.
The warm repeat of an identical midpoint lookup took a 22 µs stock median and a 17 µs indexed
median, including relink.

The prototype installs one Map header at lazy restore with a row count and the existing
metering table length.
SQLite addresses a row by `(owner, SameValueZero key)` for point access and by
`(owner, ordinal)` for order.
Each successful point operation queried one row in 18 SQLite VM instructions, and each miss
returned zero rows in 12, at either scale.
The empty legacy `COLL` section is 4 B.
The first point hit faulted one 5,120 B slot page to read the marker.
That page decodes 256 records.
Its co-resident instances include 64 key objects and 64 value objects for the object-key
fixtures, including the requested value.
For the million numbered keys it contains 128 value objects.
The extra bodies are decoded from the same page, with zero separate per-body reads.

| Million object-key operation | Stock median checkpoint | Indexed median checkpoint | Stock `COLL` bytes submitted | Indexed entry rows submitted |
| --- | ---: | ---: | ---: | ---: |
| Hit | 141 ms | 1.62 ms | 0 | 0 |
| Replace midpoint | 304 ms | 4.57 ms | 40,000,017 | 1 |
| Insert new identity | 465 ms | 1.98 ms | 40,000,057 | 1 |

Indexed Map edits stage in memory until the same SQLite transaction commits the dirty heap
rows and manifest.
A separate process verified the replacement and insertion in all five fixtures.
A temporary SQLite trigger aborted a 1,024-entry checkpoint at the manifest update.
A reopen saw the old value, and a separate failed-checkpoint retry preserved the staged edit
and published the replacement.
A carried iterator resumed with the next value after a replacement across reopen.
Logical writes and WAL bytes differ.
The representative million-object replacement used 86,552 B of stock WAL and 82,432 B indexed.
The insert used 40,408,992 B stock and 111,272 B indexed.
These are WAL file lengths before close, and exclude database writes, pager reads, and call counts
for synchronization.

## Iteration and exact GC

The full million-entry order check produced the same checksum and meter delta.
In one diagnostic run, guest time was 0.83 s stock, 3.26 s with one indexed query per next,
and 1.66 s with 64-row order blocks.
The blocks reduced order queries from 1,000,000 to 15,625.
An eight-item prefix used eight point queries or one block query that fetched 64 reference pairs.
Point lookup uses neither order path.

The exact collector streams reachable owners' ordered key/value references through its existing
strong-edge hook, retaining the VM's tracing and sweep.
A trial with a retained Map and a separate self-cycle witnessed the cycle's WeakRef clearing.
At 1,024 and 1,000,000 object keys the collector freed 10 slots, including the cycle, and the
checks recovered the nonresident Map-only value.
At a million entries, GC took 0.82 s, streamed 1,000,000 rows, and fetched another
15,624 slot pages (79,994,880 B).
Its next checkpoint submitted zero Map rows.
A fresh reopen then verified the cleared WeakRef and marker with one indexed entry and one
slot page.
Dropping a 1,024-entry Map let exact GC reclaim 4,097 slots, skip tracing that Map's rows,
and discard its header and entry range in the next transaction.

## Remaining costs and scope

- Lazy attach still allocates dense slot marks, dense free marks, and page directories.
  At 4,001,123 slots the two byte-per-slot vectors alone require 8,002,246 B.
  The 15,630-page directory, residency, dirty and unbacked vectors add about 297 KB.
  The arena footprint probe counted 8,336,080 B and six resident pages at indexed attach,
  versus 104,329,936 B and all 15,630 resident pages in stock.
  The zero-free-list fixtures avoid the separate scan over free-segment rows.
  Attachment still reads the tail row for the length gate.
  Checkpoint enumerates dirty-page and dirty-extent vectors and clears them after commit,
  even when no rows changed.
  The row selection and dirty-bit clearing passes visit 15,630 slot-page flags apiece
  at the million-object size.
  In the indexed million-object trace, arena row selection and encoding took 0.03–0.04 ms
  and acknowledgement took 0.02–0.04 ms.
  The large chunk arena still reserves a full-length placeholder.
- At one million entries the entry table and secondary index occupied 97.3 MB of SQLite pages.
  Allocated pages excluding the freelist grew from 120.6 to 175.1 MiB in the object-key
  database.
  The converted file also retains 38.2 MiB of freed pages for reuse.
  Conversion was a separate whole-collection operation, outside wake timings.
- The trial covers append-ordered strong Maps with Number and object-identity keys,
  immediate values or references, and the tested native paths.
  Production needs content-key equality, deletes and clear semantics, a stable format,
  and indexed-page reachability for the partial and generational collectors.
  Residual legacy collections still share their eagerly restored section.
  Exact GC avoids materializing a second entry table, while tracing and sweep still scale
  with retained edges and arena size.
  Cross-compartment execution, host outbox publication, and crash recovery after commit
  remain outside this trial.

Selective Map I/O can reuse IronHorse's VM, slot identities, native dispatch, and exact
collector.
The result supports pursuing the storage boundary.
The remaining ordinary-path work is to
remove arena-sized bookkeeping and broaden collection coverage without moving those costs into
each delivery.

## Reproduce

Download the [first run](ironhorse-map/first.txt.gz), [clean replay](ironhorse-map/replay.txt.gz)
or [additional witnesses](ironhorse-map/witnesses.txt.gz) to inspect the raw measurements.
After decompression, pass either sample log to [summarize.py](ironhorse-map/summarize.py)
to check result and meter agreement and recompute the medians.

Run the [isolated driver](ironhorse-map/run.sh) with the sibling checkout and a fresh output
directory.
From this document’s directory run
`bash ironhorse-map/run.sh /path/to/endo-hardener-index-keys /tmp/ih-map-trial`.
It archives the pinned sources, applies the [experimental patch](ironhorse-map/engine.patch)
there, and builds offline with the [trial lockfile](ironhorse-map/Cargo.lock).
It writes the samples, medians, restart and GC witnesses, checkpoint phase trace, and layout log
under the output directory.
A clean archived replay reproduced all result, meter, and restart checks and measured
432 ms versus 8.35 ms for the million-object hit.
The regression run in the patched copy passed all 55 tests across
`store_checkpoint`, `iterator_carry`, and `gc_lazy_natives` using the engine toolchain.
