# Physical pending-installer work under D2

In the previous installer, an accepted duplicate spelling in a standalone snapshot
selected the positional pending-name path even after relink considered that spelling.
At 128 fresh 15-byte JSON names, that path examined 2,304 dependency rows, copied 1,920
name bytes, and tried 128 positional global bindings.
The revised installer classified 128 names and made 2,304 bounded spelling comparisons
without copying name bytes or trying positional global bindings.
The canonical and duplicate snapshots produced identical D2 receipts on both revisions.
The restored shared-environment control repaired one missing global history entry in
both revisions.

## Standalone runs

The [probe](probe.rs) runs `lockdown()` and saves a canonical container.
It constructs a second container by appending a second `all` spelling above the saved
floor without editing any heap records.
Both containers pass the native decoder and full VM restore.
Relink considers the suffix before delivery, and the duplicate spelling remains in the
restored name table.
The source's iterator method creates the fresh JSON names and returns a native Array
Iterator, so the installer runs inside D2's acquired-`next` route.
Both machines return the expected byte 7 and the same raw debit at each size.

| Fresh names | Fixed dependency queries, canonical | Dependency row visits, duplicate | Name bytes copied, duplicate | Positional global attempts, duplicate | Equal standalone raw debit |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 0 | 0 | 0 | 0 | 5,989,640 |
| 1 | 18 | 18 | 15 | 1 | 6,367,056 |
| 32 | 18 | 576 | 480 | 32 | 18,574,856 |
| 128 | 18 | 2,304 | 1,920 | 128 | 56,379,656 |

The canonical installer copied no suffix name bytes and tried no global bindings.
For each nonempty suffix, it queried 70 standard-global roster entries to select
incremental bindings and another 70 for current-environment catch-up.
The duplicate route made the same 70 catch-up queries and considered the pending rows
positionally for incremental global bindings.
Neither route produced catch-up candidates.
Both routes considered all 18 dependency spellings for every nonempty suffix.
The positional scans traversed the whole suffix for each spelling in these cases because
the fresh names were all irrelevant.
The duplicate `all` was below the floor by then.

For 1, 32, and 128 fresh names, the revised duplicate route classified 1, 32, and 128
rows and made 18, 576, and 2,304 fixed spelling comparisons respectively.
All comparisons rejected those 15-byte keys by length.
The revised route replaced the per-suffix global attempts with the same 140 fixed
global roster visits as the canonical route.
These counters isolate the changes in work units and do not establish a speed ratio.

For each nonempty suffix, both routes walked 822 entries across the five instrumented
intrinsic rosters.
Those visits comprise 717 method, 19 string data, 31 accessor, 40 numeric data,
and 15 well-known symbol entries.
No surface property or global property was placed during either installer route, and
the live slot count was unchanged.
At zero pending names, the environment catch-up cache also avoided the global roster walk.

## Long names and relevant dependency triggers

A separate armed case created a 65,536-byte non-ASCII spelling and a 3-byte CESU-8 lone
surrogate in the same suffix.
The old duplicate route copied 65,539 bytes and made 36 positional visits, offering
1,179,702 bytes to UTF-8 validation in total.
The revised classifier visited two rows and rejected the long spelling from its
length before the spelling comparisons.
It made 18 bounded spelling comparisons for the surrogate.
Three trigger spellings had the same length, so those comparisons could inspect up
to nine candidate bytes in total.
Both revisions and layouts returned the same byte and raw debit of 1,080,863,728.

The mixed restore control measures a different boundary: relink before delivery admission.
It uses an unlocked seed and a pending suffix containing a duplicate `all` with its
first occurrence below the floor, a new `union`, the long spelling, and the surrogate.
Both revisions append the same dependencies in the same order, place 87 new intrinsic
surface properties, and examine 180 property-chain slots to position the new keys.
Both preserve the old `Promise.all` absence and install `Promise.resolve` and
`Set.prototype.union`.
The revised route classifies four names, bypasses the long spelling, and makes 35
bounded spelling comparisons with up to 25 candidate bytes across equal-length pairs.
The older route copied 65,580 name bytes, including newly appended dependencies.

## Restored shared-environment control

The control uses real shared-machine restore with one existing ordinary global omitted
from the serialized environment's binding history.
The property itself is preserved and its ID remains in the pending interval.
For `N` fresh names, the fallback copied `15N + 19` name bytes, examined `18(N + 1)`
dependency rows, and attempted `N + 1` positional global bindings.
Each run repaired exactly one history entry, preserved the global property's slot and
value, and placed no properties.
It also walked the same five intrinsic rosters and considered 70 standard globals for
catch-up.

Standalone restore reconstructs binding history from the saved floor and every extant
global property's ID.
The omitted-history flag arises from restoring shared environment rows, and the native
D2 API refuses shared machines.
This control therefore measures the underlying installer after accepted shared restore
outside D2 admission.

## Reproduce and interpret

```sh
python3 -B rust/engine/targets/native/evidence/m3/installer-work/reproduce.py before
python3 -B rust/engine/targets/native/evidence/m3/installer-work/reproduce.py after
```

The runner exports the engine from the [baseline revision](base.txt) or the
[revised implementation](after-base.txt) and applies local measurement hooks.
It requires a clone with those Git revisions, the engine's Rust toolchain, and
cached Cargo dependencies.
The runner checks the [before trace](observations.txt) and the
[after trace](after-observations.txt) for exact equality with their reproduced output.

The source-level counters cover visits and copied name bytes.
Timing, allocator, and I/O measurements are outside this experiment.
Roster totals cover actual iterations of the five named roster loops and the global
selection loops.
They exclude other fixed table-wide triggers, individual hash probes, and reconstruction.
The offered byte counts add input lengths and bound how much data each measured operation
could inspect.
SQLite publication replay and a dependency trigger hit during armed delivery remain
outside this packet.
The [prior installer probe](../iterator-pending-install/README.md) independently measures
zero armed debit or polls at the installer boundary on canonical inputs.
