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
