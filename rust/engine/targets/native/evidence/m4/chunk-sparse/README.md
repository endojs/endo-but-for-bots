# Candidate-blind sparse chunk envelope

Freeze the [numeric envelope](envelope.json) at baseline revision
`1dee1e7e6`, before measuring a sparse-storage implementation.
Use the same native indexed SQLite workload at 1, 16 and 128 MiB.
The immutable inputs are the [existing cold fixture](../chunk-residency/probe.rs),
its 8-byte guest output, 3,607,624 raw receipt, and 12-byte encoded append.
The existing [Darwin baseline](../chunk-residency/observed.json) provides
the measurements used to set the allowances.
Its pinned product revision is `61e0af390`.
The paired baseline runner reruns that workload at the new freeze revision.

## Selection and ownership limits

The measured indexed cold path retains one old extent on attachment,
performs two more logical extent reads during delivery, and finishes with
three old resident extents.
Allow two old resident extents at attach and four extent-sized buffers
through the append, including any new buffer.
The combined attach and delivery backing-read limit is four.
The exact guest output, receipt and append length are fixed at every
history size.
The portable byte-model workload additionally covers two selected extents
and simultaneous live reads.

Use 262,144 bytes for retained extent allocation, 131,072 bytes for two
simultaneously admitted extent-sized range buffers, and 65,536 bytes for
sparse directory, ownership and dirty metadata.
The aggregate allowance is 458,752 bytes.
It includes allocator usable capacities where the API reports them.
No allowance is available for reserving untouched historical payload.
Directory traversal and entry initialization must depend on live or
touched entries and a bounded path in the chosen directory.
Passing a byte threshold alone cannot justify scanning an untouched
history-wide directory.

These limits apply to cold attach and fixed small work.
Full prefetch, detach, serialization, bulk reclamation and legacy
free-span discovery have separate scopes.
For a prefetched-and-evicted control, apply the retained-storage bound
after evicting all clean old extents.
The refault must preserve the exact bytes and remain within the same
working-set limits.

## Process measurements

Measure incremental live allocator bytes relative to the storage-open
pause in the same fresh child.
Run a separate no-VM child for SQLite open at each size.
Keep the no-VM and VM phases distinct.
In the prior baseline, subtracting the reported chunk Vec capacity and
same-child open reading left approximately 0.51–0.66 MiB of allocator
ownership across cold attach and append.
Allow a fixed 2 MiB for this unrelated native work above open, in addition
to the arena cap.
Use arena-attributed allocation or ownership counters to enforce the
arena envelope independently.
The process allowance alone is too coarse to detect the 1 MiB dense
placeholder in every case.

The Darwin interposer reports 512 KiB or larger allocation calls as a
negative control for whole-history backing.
Metadata also reports capacity and conceptual directory entries directly.
Capture task virtual size and current and peak RSS, but keep those as
observations rather than substitute ownership limits.
Sampling cannot establish peak transient allocator ownership, and malloc
zones may retain freed storage.
Require the same frozen ownership limits at every history size.

The disabled-sparse control is the actual dense baseline.
It must fail the arena cap at all three sizes.
Its old-tail validation and the selected bytes must remain observable
even where physical admission fails.

## Pinned release baseline

The [baseline runner](run-baseline.sh) measured the same indexed SQLite
fixture at `1dee1e7e6` with the existing Darwin interposer in a release
build.
The [recorded baseline](baseline.json.gz) retains cold, resident,
evicted and no-VM arms.
No arena work from a candidate was run or used to choose the limits.

| Prior payload | Dense attach capacity | Dense append capacity | Other live bytes over open at attach / append |
| ---: | ---: | ---: | ---: |
| 1 MiB | 1,141,074 | 2,282,148 | 527,312 / 561,808 |
| 16 MiB | 16,871,154 | 33,742,308 | 541,008 / 575,504 |
| 128 MiB | 134,322,418 | 268,644,836 | 646,224 / 680,720 |

The final column subtracts the arena's allocator-reported usable bytes and the
same child's open reading from the process allocator total.

The old dense implementation exceeds the 458,752-byte arena limit at
attach and append at every size.
Its receipt, selected output, append length, resident counts and backing
read counts match the frozen workload.
The [direct baseline](direct-baseline.txt) checks three byte-model cases
and fails when a disjoint cold read tries to fault while overlapping views
are live.

The retained-history Array has the same role and the Map cardinality stays
fixed across sizes.
The Array holds one string value per historical extent. Its item storage
contributes to non-arena live bytes, so the comparison reports that
residual separately from chunk storage.

The direct consensus VM fixture is
[sparse_chunk_ranges_tests.rs](../../../../../ironhorse-vm/src/value/sparse_chunk_ranges_tests.rs).
It covers two simultaneous overlapping cross-extent reads followed by a
disjoint cold fault, a split four-byte header, a two-row write refused
before mutation, and short in-extent and cross-extent suffixes of a
100 MiB payload.
It compares writes against an independent nonuniform byte model.

```sh
./run-baseline.sh > /tmp/m4-dense-baseline.json
./run-direct-baseline.sh /tmp/m4-dense-direct.log
python3 -B compare.py
```

## Pinned sparse release comparison

Measured `29a8e179fe199e4cd8a1a6bbb2d5ca54e3350681` on arm64 macOS
26.6.2 (25G83) with Rust 1.91.1 and Apple clang 21.
The [candidate observations](candidate.json.gz) and [comparison](comparison.tsv)
cover the same fresh-process arms as the pinned dense baseline.
The [checker](compare.py) applies the frozen envelope independently of
the process RSS observations.

| Prior payload | Cold attach usable chunk bytes | Cold append usable chunk bytes | Append allocation-request upper bound | Dirty/sparse entries at append |
| ---: | ---: | ---: | ---: | ---: |
| 1 MiB | 65,536 | 196,608 | 53,924 | 4 |
| 16 MiB | 65,536 | 196,608 | 56,804 | 4 |
| 128 MiB | 65,536 | 196,608 | 65,536 | 4 |

All cases kept the same 8-byte output, 3,607,624 raw receipt, and 12-byte
logical append.
They transferred two chunk rows by attachment and four through
delivery.
The requested retained capacities never exceeded the usable capacities
above, and the cold interval contained zero new allocator requests at
the 512 KiB reporting threshold.
At 128 MiB the cold process's sampled task virtual size was unchanged
from its storage-open pause through the append.

The observer sums requests from the sparse arena's checked buffer
allocation and tail reserve between pauses.
This is an upper bound on their simultaneous requested bytes, rather
than a sampled peak or a physical copy counter.
For small working sets, the Darwin interposer reports the summed
usable size of the reflected live sparse buffers.
The observer caps that pointer sample at four spans and omits the sum
during full prefetch.
The sparse metadata charge conservatively allows one 4 KiB page for
each of the four tracked span/dirty entries and four retained read-pin
slots.
The largest aggregate small-work charge was 294,912 bytes against the
458,752-byte envelope.
The paused process readings include the fixed observer allocation
work and unrelated SQLite/VM state.

After deliberately prefetching every old extent, all three sizes evict
to zero arena requested and usable bytes and zero populated
span/dirty entries.
The same append after refault retains 131,072 usable bytes and reads
two rows at each size.
The largest sampled non-arena live delta over storage open was
1,984,464 bytes in the 128 MiB refault, within the 2 MiB allowance.
At that size current RSS stayed about 144 MB immediately after
eviction, despite the released arena ownership.
Task virtual size and process RSS cannot attribute allocator remaps,
retained page caches, or true peak transient live allocations.
This independent application covers the cold short operation and
prefetch/refault contrast. The [publication control](publication.md)
covers the authoritative abort/replay/reopen path.

The pinned [consensus unit run](direct-candidate.txt) passed all ten
sparse storage and range cases.
The workflow audit and all 49 workflow unittests passed.
Feeding the actual [dense baseline](baseline.json.gz) to the candidate
checker fails the retained-storage check at the 1 MiB attach.
The [dense direct baseline](direct-baseline.txt) separately detects the
borrow failure.

```sh
./run-candidate.sh 29a8e179fe199e4cd8a1a6bbb2d5ca54e3350681 > /tmp/m4-sparse.json
python3 -B compare.py /tmp/m4-sparse.json
```
