# Rust heap allocations during public maintenance calls

The public Endo adapter collected a live Map, published that collection, ran and
published its finalizer callbacks, then ran and published an empty repeat notification.
Every call was measured separately on MemoryStore and SQLite.
The guest retained 1,024 or 1,000,000 distinct values and had either fulfilled or
rejected a prior await.
All four histories matched their uninstrumented runs on fuel, output checks, committed
frontiers and the subsequent cold lookup.
Each measured history ran twice.

## Peak bytes allocated during a call

Each cell gives the maximum overlapping Rust allocation requests born during the call.
A request still live when the method returns contributes to the peak.
Read the first and second numbers in each cell as **MemoryStore / SQLite**.

| History | Collection | Publish collection | Notify | Publish notification | Empty repeat |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1,024 fulfilled | 423,893 / 429,031 | 204,292 / 163,416 | 23,563 / 24,727 | 219,325 / 168,090 | 256 / 256 |
| 1,024 rejected | 445,544 / 450,238 | 205,066 / 163,942 | 21,742 / 23,082 | 222,155 / 168,344 | 256 / 256 |
| 1,000,000 fulfilled | 138,765,650 / 140,770,148 | 204,292 / 163,416 | 2,021,515 / 2,022,679 | 214,149 / 168,038 | 256 / 256 |
| 1,000,000 rejected | 157,306,531 / 159,311,073 | 205,066 / 163,942 | 21,742 / 23,082 | 216,979 / 168,292 | 256 / 256 |

All peak and retained counts agreed across repetitions.
One small rejected MemoryStore collection requested one extra 56-byte allocation.
The [raw observations and TSV](observations.tar.xz) include both repetitions, all six
phases, call counts, cumulative requested bytes, peak overlap, and bytes still live
at return.

At one million fulfilled values, SQLite collection issued 10,671,841 allocation requests
totaling 869,742,355 bytes, with 136,521,711 newly allocated bytes live on return.
Counting calls captures VM and adapter allocations beyond the collector vectors in the
[earlier mark and sweep study](../full-collection-scratch/README.md).
The histories and boundaries of the two studies differ.

The 2 MB notification has a separate cause.
In a third fulfilled run, each backend requested 2,003,577 bytes in one allocation.
Both allocation stacks go from the finalizer's property read to
`SlotArena::find_property` and `PropertyIndex::publish`.
The inherited property index grows its membership vectors through the largest selected slot.
The repeat notification ran no callbacks and returned with zero new live bytes on both stores.

## Scope and reproduction

The test-only allocator wraps Rust's system allocator and tags requests on the test thread
with a fresh origin for each call.
A calibration releases 512 bytes allocated before the call, overlaps 31- and 47-byte
requests inside it, and leaves 31 bytes live on return.
The expected count is two, with 78 requested, 78 peak and 31 retained.
Allocator overhead, allocations born before the call, other threads, SQLite C allocations,
OS page cache and process RSS are outside this measurement.
A separate traced build captures large notification requests after the two measured runs.

The experiment uses release builds at `444842aab52cfccd8f7884643378673d3f2af87e`.
The [build identities](build-identity.txt) pin both executables, the lockfiles and the four
generated XS bundles.
Use a checkout with those bundles, the matching initialized Moddable submodule, and cached
Cargo dependencies.
Pass the [profiler crate archive](https://static.crates.io/crates/tracking-allocator/tracking-allocator-0.4.0.crate)
as the second input.
The script verifies its digest, instruments a disposable source export and leaves the
engine checkout untouched.

```sh
packet=rust/engine/targets/native/evidence/m6/public-maintenance-allocations
bash "$packet/run.sh" . /path/to/tracking-allocator-0.4.0.crate /path/to/new-run
out=$(mktemp -d)
tar -xf "$packet/observations.tar.xz" -C "$out"
python3 -B "$packet/check.py" "$out" | diff - "$out/measurements.tsv"
```
