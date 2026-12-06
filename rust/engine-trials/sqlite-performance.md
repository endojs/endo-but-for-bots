# Paired native SQLite performance trial

A one-delivery wake to read from a 131,072-entry Map took 5.26 ms in PigIron and
55.86 ms in IronHorse.
The same engines took 157.30 ms and 0.51 ms respectively for a warm delivery summing
4,096 integers with a per-iteration binding.
The relative cost depends on whether the session wakes, computes, or edits a large collection.
This trial prices current native engine paths for the
[engine decision](../pigiron/ENGINE-DECISION.md#how-to-decide-without-funding-two-complete-engines).

## Fresh wake and warm dispatch

The Map holds distinct objects as both keys and values.
The lookup uses a retained middle key and the replacement writes a new object under that key.
A probe verifies the marker and size and checks that an equal-looking key misses.
Each single-delivery sample opens a copy of the same seed database in a fresh process, publishes,
and closes the last connection.

All times are in milliseconds.
The three phase columns show median times for PigIron (Pi)
and IronHorse (IH).
The two session columns show p50 / p95 from complete sessions.

| One delivery | Pairs | Open + attach | Delivery | Publish | Pi session | IH session |
| --- | --- | --- | --- | --- | --- | --- |
| Increment counter | 40 | 0.99 / 3.73 | 0.61 / 0.03 | 0.40 / 0.75 | 3.03 / 3.56 | 4.98 / 6.95 |
| Read 128 | 30 | 1.01 / 3.74 | 2.79 / 0.04 | 0.43 / 0.77 | 5.25 / 9.59 | 5.08 / 6.18 |
| Read 1,024 | 30 | 0.97 / 4.01 | 2.80 / 0.06 | 0.39 / 0.95 | 5.15 / 10.72 | 5.51 / 18.55 |
| Read 8,192 | 30 | 1.00 / 5.33 | 2.82 / 0.21 | 0.41 / 2.01 | 5.30 / 11.61 | 8.13 / 16.42 |
| Read 32,768 | 30 | 1.01 / 10.29 | 2.82 / 0.86 | 0.42 / 5.79 | 5.26 / 15.59 | 17.80 / 23.07 |
| Read 131,072 | 24 | 1.01 / 31.10 | 2.82 / 3.64 | 0.43 / 20.04 | 5.26 / 19.41 | 55.86 / 71.74 |
| Replace 128 | 30 | 0.98 / 3.79 | 3.38 / 0.05 | 0.48 / 0.82 | 5.92 / 12.71 | 5.17 / 8.30 |
| Replace 1,024 | 30 | 0.96 / 3.98 | 3.38 / 0.07 | 0.47 / 1.10 | 5.89 / 6.98 | 5.64 / 16.01 |
| Replace 8,192 | 30 | 0.99 / 5.41 | 3.70 / 0.23 | 0.57 / 3.40 | 6.43 / 19.61 | 9.66 / 20.41 |
| Replace 32,768 | 30 | 1.02 / 10.22 | 3.42 / 0.87 | 0.52 / 10.66 | 6.06 / 16.19 | 22.63 / 31.21 |
| Replace 131,072 | 24 | 1.04 / 31.40 | 3.44 / 3.65 | 0.53 / 40.74 | 6.14 / 18.43 | 77.87 / 88.59 |

PigIron reports 48 adapter-counted reads and zero writes per Map hit inside the delivery
boundary at every measured size.
Replacement reports 132 reads and eight writes.
These counts measure record operations inside dispatch, including cache-served reads.
Writer setup, publication and physical I/O have separate boundaries.
IronHorse loads collection rows during lazy attach and builds its index on the first lookup.
Its lookup receipt stayed at 19 computrons across the tested sizes, including the first lookup.
The collection section's stored hash stays the same after a hit and changes after replacement.
At 131,072 keys the section is 5,242,897 bytes.
The closed seed files at that size were 79.8 MiB / 15.9 MiB Pi/IH.
IronHorse's first publication after the 131,072-key read took 20.04 ms median despite
the stable collection hash.
The publication timer includes candidate encoding and bookkeeping as well as SQLite's
commit work.

Dispatch times after the first delivery show p50 / p95.

| Warm deliveries, every delivery publishes | Pairs | Pi SQLite | IH SQLite | Pi memory | IH memory |
| --- | --- | --- | --- | --- | --- |
| Increment counter | 40 | 0.42 / 0.49 | 0.002 / 0.012 | — | — |
| 32 iterations, per-iteration binding | 30 | 1.40 / 3.79 | 0.007 / 0.015 | — | — |
| 1,024 iterations, per-iteration binding | 30 | 39.02 / 50.50 | 0.13 / 0.14 | 3.77 / 4.09 | 0.12 / 0.14 |
| 4,096 iterations, per-iteration binding | 30 | 157.30 / 175.12 | 0.51 / 0.53 | 15.95 / 16.68 | 0.48 / 0.56 |
| 1,024 iterations, reuse | 30 | 9.09 / 9.60 | 0.12 / 0.15 | 1.25 / 1.42 | 0.12 / 0.13 |
| 4,096 iterations, reuse | 30 | 34.90 / 36.94 | 0.49 / 0.54 | 4.91 / 5.26 | 0.46 / 0.53 |

The loop sums 0 through N−1 and adds the sum plus one to a persisted counter.
The reuse variant moves the declaration outside the loop and uses a `while`.
For 4,096 iterations the PigIron immediate-publication arm counts 36,918 reads and 24,590 writes
with a per-iteration binding, against 24,626 reads and 8,200 writes with the reused binding.
IronHorse interprets both loops while the mutable state stays resident.
The memory control ran 30 alternating pairs per loop shape, with the same completion
and meter checks.
At 4,096 iterations, MemoryStore made PigIron dispatch 9.9 times faster with
per-iteration bindings and 7.1 times faster with reuse.
In memory it still spent 33 and 11 times as long in dispatch respectively,
with the VM's record interface and delivery semantics intact.

## Session pricing and recovery

Each warm session wakes once, does 24 deliveries and closes.
The model adds the mean wake and close, the summed mean dispatch costs and the mean costs of
24 immediate or three grouped publications.
PigIron writer begin is included per group, and IronHorse symbol relinking per delivery.
Tail latency is measured on complete sessions.
The grouped scalar arm exercises the real group-local dispatch cache.

| 24-delivery session | Group size | Pairs | Pi modeled mean | IH modeled mean | Pi observed p50 / p95 | IH observed p50 / p95 |
| --- | --- | --- | --- | --- | --- | --- |
| Counter increments | 1 | 40 | 42.36 | 29.17 | 31.31 / 117.25 | 13.60 / 150.71 |
| Counter increments | 8 | 40 | 9.06 | 8.69 | 6.89 / 14.48 | 5.99 / 19.41 |
| 32,768-key Map hits | 1 | 30 | 32.96 | 28.31 | 24.39 / 94.82 | 25.86 / 35.24 |
| 32,768-key Map replacements | 1 | 30 | 49.21 | 251.23 | 39.63 / 104.12 | 241.50 / 297.88 |
| 32,768-key Map replacements | 8 | 30 | 15.54 | 45.76 | 13.32 / 26.99 | 42.00 / 74.38 |
| 4,096-iteration sums | 1 | 30 | 4,006.24 | 55.84 | 3,927.74 / 4,713.68 | 26.38 / 187.48 |
| 4,096-iteration sums | 8 | 30 | 4,217.71 | 18.62 | 4,168.83 / 4,725.70 | 18.14 / 20.60 |
| 4,096-iteration sums, reused binding | 1 | 30 | 884.81 | 34.45 | 876.43 / 929.38 | 26.02 / 72.20 |
| 4,096-iteration sums, reused binding | 8 | 30 | 838.43 | 21.19 | 831.26 / 876.72 | 17.75 / 29.27 |

For the 24 Map hits at 32,768 keys, mean wake, dispatch plus preparation, publication,
and close contributed 1.32, 17.70, 13.20, 0.73 ms for PigIron and
10.83, 1.17, 15.54, 0.76 ms for IronHorse.
PigIron saved 12.38 ms on the one-delivery session and spent 0.73 ms more per later
immediately published delivery.
That gives a mean-cost crossover of about 18 deliveries per wake (about 39 in the quieter control).
The observed median still favored PigIron at 24 reads, while the mean and p95 favored
IronHorse.
Storage and scheduling stalls move the estimated boundary.
The 8-pair control measured 4.73 / 16.76 ms Pi/IH for one hit and
19.65 / 23.95 ms for 24 hits.
The 24 replacements took 34.42 / 229.88 ms.
Additional replacements at this size favored PigIron at both publication cadences.
Child startup, thread and driver overhead on the simple one-delivery case added a median
3.61 ms for PigIron and 3.58 ms for IronHorse.
IronHorse's once-per-child source compilation for that crank was 0.11 ms median.
PigIron's artifact compile and install happen during seeding.

The recovery probe exits the child before publishing one increment, or immediately after commit
returns and before graceful close.
A new process opens the store and checks the old or new counter and checkpoint.
PigIron also checks the corresponding reconciliation result.

| Exit point | Pairs | Pi reopen and probe | IH reopen and probe |
| --- | --- | --- | --- |
| Before publication | 40 | 2.09 / 5.29 | 4.29 / 8.33 |
| After commit, acknowledgement lost | 40 | 2.21 / 5.21 | 4.41 / 7.05 |

The [grouped rollback trial](rollback.md) covers an earlier successful input followed by failure
within the same unpublished group.

## Collection and byte views

The collection fixture has one rooted object and one discarded self-cycle per iteration.
IronHorse's full collection reclaimed 384 slots after 128 cycles and 6,144 after 2,048.
PigIron charged 26,087 and 354,407 fuel credits respectively for its logical collection and
retained all the cycle properties in both cases.
The GC inputs had no registered finalization callbacks.

| Cycles | Pairs | Pi logical GC | IH full GC | Pi session | IH session |
| --- | --- | --- | --- | --- | --- |
| 128 | 30 | 25.54 / 28.45 | 0.21 / 0.22 | 28.42 / 34.59 | 5.00 / 10.84 |
| 2048 | 30 | 400.78 / 420.84 | 0.97 / 1.02 | 404.61 / 423.44 | 5.80 / 21.81 |

A separate warm cadence control performed 24 immediately published deliveries with 16
discarded cycles per delivery and a retained counter.
Every scheduled GC got its own publication after that delivery, and both engines
verified the counter after reopening.
IronHorse reclaimed 1,152 slots across either active schedule.
PigIron's logical collections traversed the growing retained inventory and did no sweep.
Each cadence has 16 alternating pairs, timed after seed and before last close.

| GC every N deliveries | Pi GC + GC publish p50 | IH GC + GC publish p50 | Pi session p50 / p95 | IH session p50 / p95 |
| --- | --- | --- | --- | --- |
| Off | 0.000 + 0.000 | 0.000 + 0.000 | 101.98 / 288.66 | 9.21 / 32.23 |
| 12 | 95.62 + 0.87 | 0.46 + 0.63 | 199.94 / 329.14 | 10.50 / 18.93 |
| 4 | 227.66 + 2.65 | 0.99 + 1.84 | 334.15 / 459.65 | 12.12 / 13.19 |

Both engines harden a pre-existing `Uint8Array`, including a separate arm with an own
property that points to a nested object.
The setup has one marker in each 4 KiB backing page.
A separate reopen checks that the view is non-extensible, indexed bytes remain writable
through an alias, and the expando's nested objects are frozen.
Two corresponding movement arms time populating each page of an already allocated view,
and allocating a new view then copying all bytes with `Uint8Array.prototype.set`.
Those arms check persisted bytes and the copy's independence.

| Operation | View MiB | Samples | Pi dispatch p50 | IH dispatch p50 | Pi session | IH session |
| --- | --- | --- | --- | --- | --- | --- |
| Harden, pure | 1 | 30 | 3.34 | 555.02 | 5.84 / 16.64 | 662.45 / 887.50 |
| Harden, pure | 100 | 24 Pi | 3.46 | HeapExhausted | 5.81 / 12.91 | — |
| Harden, expando | 1 | 30 | 3.59 | 561.87 | 6.28 / 13.78 | 679.63 / 986.48 |
| Harden, expando | 100 | 24 Pi | 3.88 | HeapExhausted | 6.40 / 17.26 | — |
| Write one byte per page | 1 | 30 | 19.47 | 0.54 | 25.91 / 43.83 | 8.20 / 20.44 |
| Write one byte per page | 100 | 16 | 4,049.09 | 70.98 | 4,307.26 / 6,297.54 | 427.73 / 722.31 |
| Allocate and copy | 1 | 30 | 8.39 | 0.59 | 14.95 / 24.47 | 8.87 / 16.45 |
| Allocate and copy | 100 | 16 | 834.86 | 56.00 | 1,061.53 / 1,955.28 | 396.69 / 646.29 |

For the 100 MiB page-write arm, median publication and close were 92.19 and 93.12 ms
in PigIron, and 348.30 and 1.96 ms in IronHorse.
For the 100 MiB copy, the same phases took 77.98 and 156.36 ms in PigIron, and
330.78 and 1.64 ms in IronHorse.

The 100 MiB IronHorse native hardener hit `HeapExhausted` under the tested limits for both
view shapes, so the table gives PigIron's time as an unpaired control.
The native path materializes own keys even where it later skips freezing indexed properties.
The typed-array traversal allocates a string-backed key per index, and scratch admission
charges 24 bytes per slot.
A 100 MiB view needs at least 2.34 GiB of scratch admission just for one complete key
list, exceeding the tested 256 MiB chunk ceiling and the 512 MiB consensus maximum.
This is an engine resource halt.
[Native harden](../../../endo-hardener-index-keys/rust/engine/ironhorse-vm/src/interp/property/integrity.rs) ·
[Own keys](../../../endo-hardener-index-keys/rust/engine/ironhorse-vm/src/interp/property.rs) ·
[Scratch admission](../../../endo-hardener-index-keys/rust/engine/ironhorse-vm/src/interp/admission.rs)

The SES hardener in the separate worker has a different code path.
See the [earlier worker evidence](../pigiron/COMPARISON.md#performance-evidence).

## Measurement

December 6, 2026.
The release harness links PigIron at `dbd671861002` with the same runtime sources as
`b59a1562103ac`, and IronHorse at `017ebfbe424f`.
Both use bundled SQLite 3.45.0 via rusqlite 0.31, WAL and `synchronous=FULL`.
PigIron is native Script profile 69 and SQLite layout 6, built with `native-sqlite`,
`native-finalization` and `conformance-cli`.
IronHorse uses lazy store schema 38, meter-10 and `consensus` software math.
The standalone crate uses Cargo's default release optimization with Rust 1.91.1 on
arm64 macOS 26.6.2 (Apple M3 Max, 48 GB).
Each PigIron input is offered 10⁹ profile-69 credits.
IronHorse applies a 10⁹-step dispatch bound and a 10⁹-computron receipt bound with
1,024-computron meter checks, and caps slots at one million and chunks at 256 MiB.
The meters are independent.
Each fixture checks strict Script completion and numeric results on every delivery, then
reopens in another process to check the published head and guest state.
The scripts use properties of `globalThis` to carry state between deliveries.
The original strict top-level lexical version could complete its IronHorse seed but the
separately compiled Script after reopen could not resolve those bindings in this harness.

Each sample starts from its own copy of a closed seed database.
The seed, its copy and the verification process are outside the measured delivery session.
The OS cache is warm and each measured child starts with new VM and SQLite state.
The driver alternates engine order within a case and shuffles case order each round.
The primary run overlapped other local trials during its opening rounds.
The independent [control samples](sqlite-performance/control.csv.gz) repeated selected cases
after the primary run.
The single-host timings include storage and scheduler variability.
The reported p95 is the nearest-rank sample percentile and equals the maximum for 16 samples.
The view movement arms measure guest work and native publication.
Host input staging and external output transport have separate cost boundaries.

PigIron deliveries use the native profile-69 input path with its conformance completion hook.
Delivery time includes artifact lookup, guest execution, job drain and staging SQL writes.
IronHorse compilation runs once before the open timer and relinking runs per delivery.
That session retains the lazy VM and SQLite connection between deliveries.
PigIron keeps the store open and begins a writer per publication group.
Its installed artifacts survive reopen and it can reuse group-local state during a batch.
In both cases publication includes the native adapter's checkpoint work and SQLite commit.
Close includes VM and connection destruction and any last-connection WAL work.
A group of eight publishes eight actual guest deliveries together.
This harness uses only synchronous guest work and an internal scalar completion check.
The measured session covers engine and SQLite work, followed by a separate process that
checks the persisted state.
The external callback, transport, outbox-delivery and host queue costs belong to the worker
boundary in the [comparison](../pigiron/COMPARISON.md#performance-evidence).

## Reproduction

The [harness directory](sqlite-performance/) has the standalone Cargo manifest and lock,
Rust sources, drivers and nanosecond samples.
`matched.csv.gz` contains individual phases and paired sample indices, seed sizes, process
wall times and adapter-level PigIron point-read/write counts where available.
`control.csv.gz` is a repeat subset, `views-pigiron.csv.gz` the unpaired 100 MiB hardening
measurements, `memory.csv.gz` the in-memory arithmetic control, and `gc-cadence.csv.gz`
the warm churn sessions.
The timing build identifiers are recorded in [run-info.txt](sqlite-performance/run-info.txt).
The raw results include separately identified failed samples.
The paired summary includes phase timings only when both children verified their results.

From the PigIron checkout root, with the pinned IronHorse checkout alongside it and Cargo
dependencies cached, run the following (Python 3.11 or newer).

```sh
trial=rust/engine-trials/sqlite-performance
build_dir="$(mktemp -d)/build"
python3 "$trial/setup.py" . ../endo-hardener-index-keys "$build_dir"
(cd "$build_dir" && cargo build --release --offline --locked -j2)
"$build_dir/target/release/paired-vat-bench" sqlite-version
python3 "$trial/run.py" "$build_dir/target/release/paired-vat-bench" /tmp/paired.csv --recovery
python3 "$trial/summarize.py" /tmp/paired.csv
python3 "$trial/memory.py" "$build_dir/target/release/memory-vat-bench" /tmp/paired-memory.csv
python3 "$trial/summarize.py" /tmp/paired-memory.csv --memory
python3 "$trial/run.py" "$build_dir/target/release/paired-vat-bench" /tmp/paired-control.csv \
  --rounds 8 --size 0 --size 4096 --size 32768 --recovery counter compute compute-reuse read replace
python3 "$trial/run.py" "$build_dir/target/release/paired-vat-bench" /tmp/paired-views.csv \
  --engine pi --size 100 --rounds 24 view view-expando
python3 "$trial/gc_cadence.py" "$build_dir/target/release/gc-cadence-vat-bench" /tmp/paired-gc.csv
python3 "$trial/inspect_stores.py" "$build_dir/target/release/paired-vat-bench"
```
