# What an empty native Ironhorse vat costs

A first closed checkpoint of an initialized Thixotrope peer occupied **12,550,144 to
12,611,584 file bytes** before any guest evaluation or inbound OCapN frame.
The peer had a persistent Compartment, shell locator and live OCapN session.
Two independent initializations with the same worker ID differed on **one 4,096-byte
SQLite page**, solely because each commit minted a 16-byte token.
Among five different IDs, **435–437 pages** differed in every pair.
Two additional IDs supplied by the daemon experiment differed on **943 pages**.
Today a separate worker store holds the full file.
These comparison sizes describe opportunities for sharing.

The most effective measured way to reproduce this state was to **resume a common
pre-init checkpoint and supply the ID**.
All ten such trials reproduced every byte of the corresponding fresh worker's VM
payloads, including the meter, with no outbound frames.
This suggests that an untouched, initialized peer could be represented by its pinned
template and initialization inputs until its first guest work.
A 128-bit worker ID takes 16 bytes in binary or 32 in the tested hex encoding.
The storage and recovery costs of introducing that representation in the daemon remain
unmeasured. See [the replay experiment](#replaying-init-from-a-pre-init-checkpoint).

## Independent starting points

Two fresh processes and databases per row, two per ID in the last row.
All sizes are bytes. Each worker explicitly checkpointed with `close:true` and exited.
Allocation means macOS `st_blocks × 512`.
SQLite occupancy is `dbstat.sum(pgsize-unused)` including structure and indexes.
The spare column measures unused space inside active SQLite pages.
The first-evaluation case also had one 4,096-byte SQLite freelist page.
Every other fresh case had zero freelist pages.

| Input before first explicit checkpoint | Logical | Allocated | SQLite occupied | SQLite spare | Slot records (live / reusable) | Chunk arena / marked free span |
|---|---:|---:|---:|---:|---:|---:|
| No boot source | 86,016 | 86,016 | 41,568 | 44,448 | 804 / 0 | 15,692 / 0 |
| One bootstrap source, `void 0;` | 114,688 | 114,688 | 50,868 | 59,724 | 1,108 / 0 | 17,378 / 0 |
| Real SES boot, lockdown and host bridge | 4,362,240 | 4,362,240 | 4,167,096 | 195,144 | 9,602 / 76,206 | 1,703,951 / 1,657,568 |
| SES plus real worker-peer bundle, before init | 7,524,352 | 7,524,352 | 7,187,390 | 336,962 | 20,451 / 153,208 | 1,703,947 / 1,612,789 |
| Both bundles, then init (ID 0) | 12,550,144 | 12,648,448 | 12,195,627 | 354,517 | 31,716 / 141,943 | 6,688,517 / 6,427,181 |

The first four rows received zero deliveries.
The last received exactly one normal `deliver` containing the supervisor's
`{"t":"init","workerId":"…"}` envelope and returned `[]`.
Loading the peer bundle registers dispatch and pending-frame handling.
Its lexical `peer` remains undefined until init.
Init assigns the guest prelude to a Compartment, publishes the shell, derives pipe
identities and establishes a reader session toward the host.
The resulting **5,025,792-byte increase** over the loaded bundle includes allocation
history. It is not a size estimate for the OCapN library's code.
These are worker-only files. Host metadata, journals, shared executable, source
bundles, directories and filesystem allocation overhead outside the file are separate.
See [bootstrap](../../../../../packages/thixotrope/scripts/bundle-ironhorse-worker.mjs),
[dispatch](../../../../../packages/thixotrope/src/core/worker-peer-xs.js) and
[peer construction](../../../../../packages/thixotrope/src/core/worker-peer.js).

## What persists

The executable provides the Rust implementations of native operations and constructs
the deterministic initial intrinsic tables.
`Interp::new` allocates a real global object, interned strings, prototypes and native
function objects. The first script links the program's names to intrinsics.
Those objects have indices, properties and flags that live in the saved arenas.
Restore creates fresh boot-derived tables, attaches the persisted arenas, rebuilds the
global property index and name caches, and restores the actual SES-transformed graph.
Retained JavaScript functions, closures, bytecode segments, collections and pending
promise state travel in the image. The next process can use them without rereading
either bundle.
See [boot](../../../ironhorse-vm/src/interp/boot.rs),
[restore](../../../ironhorse-vm/src/interp/persist.rs),
[the side-table coverage ledger](../../../ironhorse-snapshot/src/sidetable.rs) and
[store layout](../../../ironhorse-snapshot/src/store.rs).

| Table, ID 0 | Rows | Bytes of keyed values | Meaning |
|---|---:|---:|---|
| `slot_pages` | 679 | 3,473,180 | 173,659 records × 20 bytes |
| `chunk_exts` | 103 | 6,688,517 | Raw chunk arena in 64 KiB extents |
| `free_segs` | 35 | 567,772 | 141,943 free slot indices in reuse order |
| `page_edges` | 679 | 23,148 | Cross-page reachability summaries |
| `small_sections` | 34 | 1,299,976 | Includes functions 1,036,333, names 107,739, collections 101,461 and arrays 47,128 |
| `meta` | 2 | 198 | Manifest 190, edge-pair epoch 8 |
| **Total keyed values** | **1,532** | **12,052,791** | Excludes keys, record headers, derived section hashes and indexes |

SQLite also held 5,787 derived integer edge pairs, their reverse lookup path and 34
section hashes of 32 bytes. The legacy `small_state` and spare `side_tables` were empty.
SQLite's total payload across tables and indexes was 12,133,686 bytes for ID 0.
The script reports every section's size and the SQLite pages per object for every run.

The 31,716 occupied slot records account for 634,320 bytes.
Reusable slot records account for 2,838,860 more, plus the above free-list entries.
Of the 6,688,517 chunk bytes, 175 marked free blocks span 6,427,181 bytes
(including their eight-byte headers). The remaining 261,336 bytes include ordinary
block headers and post-drain temporaries, as well as reachable values.
The persisted high-water lengths and free-list order affect future allocations.
Within-extent compaction can leave old data past a free marker, and freeing a slot
updates liveness and reuse order without clearing the former record.
See [arena allocation and compaction](../../../ironhorse-vm/src/value.rs) and
[collector](../../../ironhorse-vm/src/gc.rs).

## What changes with identity

All five same-ID replicate pairs had exactly 3,063 equal SQLite pages and one
different page. The 1,531 equal keyed values in ID 0 occupied 12,052,601 bytes.
The remaining 190-byte manifest differed only in the final 16-byte commit token.
A literal page or row overlay must also name its base and changed coordinates.
The token is part of commit succession, distinct from the worker's identity.

For all ten distinct-ID pairs in both trials, 2,627–2,629 of 3,064 physical pages
matched at the same offset. The changed-page total was 1,781,760–1,789,952 bytes.
Comparing the payloads by stable table and row key gave these costs:

| Comparison granularity | ID 0 → ID 1 | Range across ten distinct-ID pairs, lower numbered ID as base |
|---|---:|---:|
| Different rows / all rows | 156 / 1,532 | 156–158 / 1,532 |
| Bytes in whole different rows | 2,969,225 | 2,969,225–3,100,837 |
| Different 4 KiB blocks aligned inside each row, clipped at row end | 1,668,676 | 1,668,676–1,677,408 |
| Different rows after masking only jointly free interiors | 107 | 104–109 |
| Bytes in those whole rows | 2,718,345 | 2,718,345–2,849,957 |
| Bytes in those differing aligned 4 KiB blocks | 522,820 | 514,144–531,552 |
| Unequal byte positions outside jointly free interiors, including length changes | 12,614 | Approximately 8,263–12,809 |

The last measure counts differing positions plus the absolute difference in length.
It includes pointers, allocator layout, meter, token and ID-dependent data.
A usable delta also needs lengths, addresses or other encoding.
The joint mask exists only in analysis memory: it ignores a slot's record only when
both free lists mark that index, and bytes inside free chunk spans only where both
sides mark that offset free, excluding both eight-byte headers.
All positions, headers, list ordering and bytes outside the intersection still compare.
This calculation does not establish that a different durable representation preserves
allocator, snapshot, metering and recovery contracts.

A held-out pair of daemon-generated IDs exercised a larger image and reproduced twice.
The first ID, `3f47e69df59b266e34cbcf1c11505e39`, produced 103 chunk extents in a
12,550,144-byte heap. The second, `7846156c4a56fb07f36cc56a453e667e`, produced 104
extents in 12,611,584 bytes, with the same live and reusable slot counts.
The 61,899 additional chunk bytes included 61,890 additional marked-free bytes.
Of 3,079 destination SQLite pages, 943 differed at the same offset (15 were new).
Even allowing relocation, 869 destination pages had no equal page anywhere in the base.
At whole-row granularity, 159 different rows held 3,162,728 bytes.
At row-aligned 4 KiB granularity they needed 1,735,203 bytes.
The joint-free mask left 571,939 bytes in differing blocks and 72,788 unequal positions,
including the destination-only tail.
The first ID's two APFS allocations were 13,471,744 and 12,648,448 bytes despite
equal file lengths and identical VM state.
Both second-ID allocations measured 12,648,448 bytes.
The daemon-side observations and by-vat metadata appear in [Vat footprint](vat-footprint.md).

For ID 0 → 1, 549 slot pages, 85 extents, every free-list segment and page-edge
summary, and 27 sections matched.
Of 895,839 unequal chunk byte positions, 885,639 were inside ID 1's free block interiors.
Of 13,766 unequal slot bytes, 13,055 were in its free slots.
Just eight blocks of the 1,036,333-byte Functions section differed, covering 32,768
bytes and 724 unequal byte positions. The six other changed sections were Meter,
Arrays, Collections, Buffers, Promises and FinalizationRegistries.
The worker ID determines the initialized pipe identity and session state.
See [pipe initialization](../../../../../packages/thixotrope/src/net/pipe-network.js).

## Replaying init from a pre-init checkpoint

For each of the two closed pre-init images, make five private file copies, resume a
copy without boot bundles, send exactly one normal init for the corresponding ID,
checkpoint and close. Resume each result again, without bundles.
Each init emitted `[]`, and each restored peer reported the duplicate-init error.
Compare each result to its independently booted counterpart.

All ten comparisons matched for every slot page, extent, free segment, edge
summary, edge pair and every small section including its stored digest and meter.
The only different keyed values were the edge-pair epoch and the manifest.
The latter differed solely in epoch (3 versus 2) and fresh commit token.
The template files remained byte-identical to their pre-test digests.
The materialized outputs occupied **13,582,336 logical bytes** each, with 247 free
SQLite pages in the inspected ID 0 result. SQLite placement reflects write history.
A production recipe would need to pin the runtime/profile and exact init envelope,
identify the representable journal cut, preserve unique commit succession and durable
publication, and transition correctly when a vat first diverges.
The experiment covers the zero-guest-work cut and leaves post-work reconstruction
and wall-clock replay cost unmeasured.

## Reproduction and boundaries

From the repository root, with both bundles and the release worker already built:

```sh
python3 -B rust/engine/targets/native/research/measure_empty_heap.py > /tmp/empty-heap.json
```

The reproduction uses Unix process pipes with `select`, file allocation from
`stat.st_blocks` in 512-byte units, and Python SQLite with the `dbstat` virtual table.
It reads the database's own page size and reports measured filesystem allocation.
The script creates isolated databases under the system temporary directory, uses
read-only immutable SQL for measurement, verifies SQLite integrity, and removes its
temporary directory on exit. The JSON includes exact input and output SHA-256
digests, tokens, geometry, per-table and per-section counts, pair comparisons and
template results. All reported source inputs were local synthetic research data.

Reference run on macOS 26.6.2 arm64 with Python SQLite 3.54.1, format 26, store
schema 38. At initial capture the checkout was at
`4a957c5859b40001b1b1a1e135758483faa42b52` with the text decoder change present.
That change was subsequently committed as `d1200ecfdd9d6ccfeabd8267bb283156f2613b33`.
A fresh full rerun with the same release binary and generated bundles reproduced the
logical file sizes, changed-page counts (435–437 and 943) and all ten template matches.
The input hashes identify the measured artifacts.

| Input | Bytes | SHA-256 |
|---|---:|---|
| Worker | 11,670,000 | `0f71b864bf8253bb63e44e384b7e9647d7a7067ab052f2e45d5e508fddfc377c` |
| SES boot | 595,662 | `2832dd3dc3f1cb731432725580298540c21a6f9c0c852b8ade61ea3f287bb3b4` |
| Peer bundle | 1,473,697 | `8b125af6c464254944a965311cae763c4f5d933513005b70c69f07b4d3f573dd` |
| `void 0;` plus LF | 8 | `903de0737ff5d035e8de2cdf4700e52a6f76b0ad9b3febec5aaf092725a664f7` |

All workers received the same fixed synthetic profile input,
`798cd1a105327b131106de27b23a1e1d89cf77752646bee35b8fe553ad41ef62`.
Limits matched the native adapter defaults (10,000,000 crank, 1,000,000,000
bootstrap computrons, 1,000,000 slots, 268,435,456 chunk bytes).
The five IDs in the primary comparison were

```text
0123456789abcdef0123456789abcdef
fedcba9876543210fedcba9876543210
f17ad477c5e2fc9f818e4cd6fac51f97
d857f80a58d4bcf15ad30984d272d9ac
c687934b46698e7abb80013b2937bdfb
```

The worker creates its initial epoch during store construction. The first explicit
checkpoint used its reserved successor token and produced epoch 2.
The raw worker protocol's persisted `cranks` counter stayed zero in these fixtures,
so the driver counts deliveries directly. Neither guest evaluations nor OCapN data
frames preceded the measured cut.
Every closed heap had no journal, WAL or SHM sidecar.
Every fresh heap resumed in another process with its recorded token and no boot arguments.
Speculative probes checked native property access, frozen intrinsics and Compartment
evaluation, dispatch presence or duplicate-init rejection as appropriate.
Disconnect discarded probes and each database retained its pre-probe SHA-256.

The two initialized ID 0 reference files had SHA-256
`7f3e2f4e2efa1abf021a0608220076c6a9219743bfd5267e0916d44f6ed41916` and
`76cafe3a9f4dd261283dc38e0710d35b2274602bf77c72e0fdf1a2abf3a3f209`.
Random successor tokens change file hashes and can occasionally share a byte at
the same position. Source hashes and relative comparisons are the reproducible
quantities. Sizes depend on bundles, runtime, ID, allocator history and filesystem.
