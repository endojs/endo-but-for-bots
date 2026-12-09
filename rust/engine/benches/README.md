# Performance instruments (F106/F122)

Run the general snapshot controls across five test targets, serially in release mode:

```sh
export CARGO_INCREMENTAL=0
export RUST_MIN_STACK=33554432
python3 rust/engine/benches/run.py --check-baseline --output /tmp/benchmark-report.json
```

Each workload emits its median and its ratio against `baseline.json`.
The file records the source revision, Rust compiler, and host of the measured baseline.
`--check-baseline` automatically remeasures that revision on the current host before
checking the candidate, so the committed host's absolute medians cannot decide a check.
The regression floor is 1.25x the baseline time for each measurement.
It is an early-warning floor, separate from the stage-8 geometric-mean envelope of 2x XS.
A missing, extra, duplicate, zero, or nonfinite measurement is an error.
Fixture failures remain errors, even if the benchmark printed measurements first.

Absolute timings from different machines are not comparable.
The explicit `--reference-baseline` spelling remains supported for nightly CI and
for reference measurements without a threshold check:

```sh
python3 rust/engine/benches/run.py --reference-baseline --check-baseline
```

This needs the baseline commit in local Git history and `tar` on PATH.
The reference checkout is temporary, uses a separate build directory, and is removed
when the command finishes.
The checked-in medians record the pinned baseline measurement; CI reports also
record the reference host and revision used for that run.
Reports identify same-host comparisons separately from historical context.
Both measured sides record a SHA-256 digest of the fixture sources and toolchain pin,
plus the compiler and relevant build environment; a check refuses mismatched provenance.
The archived reference uses its own build directory even if `CARGO_TARGET_DIR` is set.
The roster is 52 metrics.
`reentry_bench` added four call and re-entry workloads (guest calls, guest recursion,
`forEach` callbacks and getter reads) for the dispatch-split gate of
[`STACK-DEPTH-REFACTOR.md`](../STACK-DEPTH-REFACTOR.md) §4.3, which `dispatch_bench`'s
straight-line loops do not cross.

The baseline is pinned at `3a30ab1e9`, the end of stack-depth Phase 1, and all 52 medians
were measured there with `--write-baseline` and today's fixtures on 2026-10-01, on a shared
4-core Linux x86_64 host.
The previous pin, `51b99651`, could not build `attached_bench` and `gc_bench` once they
called `Interp::slots()` and `Interp::chunks()` (2026-09-10), so every nightly check from
2026-09-11 to 2026-10-01 failed building the reference, before it measured the candidate.
Re-pin whenever a fixture needs an API the pinned revision lacks: build the pinned revision
with today's fixtures, `benches/` and toolchain pin copied in, and run `--write-baseline`
there with `IRONHORSE_REFERENCE_COMMIT` naming it, which is what a check does to its
reference.
The 1.25x floor and the growth policies are unchanged.
[`results/repin-3a30ab1e9.json`](results/repin-3a30ab1e9.json) keeps the evidence below.
Measured against each other with today's fixtures, in four rounds alternating which runs
first (`pin_drift_ab`), the new pin is no slower than the old on any of the 13 metrics of
`dispatch_bench`, `reentry_bench` and `wake_latency_bench`: the dispatch, call and re-entry
workloads run at 0.87-1.00x of the old pin's medians, the placeholder workloads at
0.04-0.70x and the wake workloads at 0.12-0.22x.
So a check against the old pin would also have let regressions of up to those factors
through in the placeholder and wake workloads.

`run.py` runs every target `RUNS` (three) times on each side and keeps each metric's median
across those runs, and a check alternates the sides run by run, so load that changes
during a check moves both sides alike.
For each metric it prints
`BENCH_CHECK <metric> reference=<ms> candidate=<ms> ratio=<candidate/reference>`.
Both sides' medians come from the same number of runs, and the baseline records that
number (`provenance.runs`).
The reason is noise on a shared host.
Most of the GC, slide, placeholder and wake timings take a few milliseconds (the
attached-store rounds and the largest collections tens), and the medians of five to nine
samples their fixtures used to take moved by up to 2.2x between runs of one binary: 34 of
those 45 metrics exceeded 1.25x across five interleaved runs, and the nightly check of
2026-09-10 failed on `slide_500_front_ms` at 1.28x.
Their fixtures now take 21 samples per measurement (12 of 45 above 1.25x across five
runs), and the median of three runs brings the worst case of nine runs from 27 to 10 of 45.
That narrows the noise rather than removing it.
Before the runs alternated, a check measured the whole reference and then the whole
candidate, minutes apart: the first check against the new pin flagged `calls_ms`,
`recursion_ms`, `chunks_ms` and `callbacks_ms` at 1.33-1.54x and `slide_2000_tail_ms` at
1.26x, and four interleaved rounds of the same two binaries put all seven dispatch, call
and re-entry workloads at 0.96-1.05x.
On a shared host, re-run a flagged workload before treating it as a regression.
The 1A records below also retain local predecessor and original-branch comparisons.
Those additional references provide diagnostic evidence; they do not replace the
repository gate against `baseline.json` or create additional CI thresholds.
Historical candidate rejection records remain intact, including the measurements
and the stricter local methodology used for those decisions.
Reconsidering a candidate requires fresh review and validation, with its earlier
measurements preserved and its new before/after results reported explicitly.
Baseline updates are explicit, reviewable operations, never part of a check:

```sh
python3 rust/engine/benches/run.py --write-baseline
```

Run the growth-class suite separately:

```sh
cargo test --manifest-path rust/engine/Cargo.toml --locked --release \
  -p ironhorse-snapshot --test scaling_bench -- --ignored --nocapture --test-threads=1
```

It checks string indexing, Map insertion, for-in, and string for-of across consecutive
input doublings, with one warmup and seven measured runs per size.
Every fixture checks its result and deterministic computron count.
Both raw median elapsed time and computrons must grow by less than 2.5x per doubling.
Construction is included in these end-to-end workload measurements.
The F044 and F045 fixes below now pass this gate without changing its thresholds.
The existing nightly full-test262 workflow runs both instruments in an independent
job, and uploads their logs and JSON even when a gate fails.
Ordinary PR CI does not run timing assertions.

## Native stack height (Phase 0a)

The native lane of `STACK-DEPTH-REFACTOR.md` §5 Phase 0a: how much host stack each
recursion family and compiler pin uses today, so that the refactors the report proposes can
be measured against a baseline instead of estimated.

```sh
python3 rust/engine/benches/stack_height.py --check --output stack-height-report.json
```

The instrument is `ironhorse-vm/tests/stack_height.rs`.
Each case runs on a fresh thread of `NATIVE_STACK_BYTES`; before each stage under measurement
(compiling the source; running it on a fresh machine) the unused stack below the caller's
frame is painted with a sentinel, and afterwards the lowest dirtied byte gives the stage's
high-water mark in bytes.
One run per case, read to the byte, no bisection and no engine instrumentation.
The paint stops 2 KiB below the stage's frame (`STAGE_GAP` in `stack-lanes/paint.rs`), so a
stage that uses less reads 2,048 B; every case uses more, the least being an empty program's
run at 2,287 B.
The gap is measured from the stage's frame, not rounded to a page: rounded, the least a
stage could read ranged from 8.3 to 12.3 KB with the address of the stage's frame, and a
stage that used less read that instead.
The cases are the `native_recursion_budget` scenarios at their halting and accepted sizes
(the report's 25 family cases) plus the accepted compiler pins of
`ironhorse-compile/tests/recursion_bounds.rs`, and a few in-place walks as controls.
Each case reports a `.compile` mark and, unless it is a compiler pin, a `.run` mark with its
outcome (`completed`, `ReentryLimit`, ...).

Frame sizes are a property of the build, so the marks move when the compiler, target or
profile does.
`stack-height-baseline.json` records that provenance with the marks, and the check refuses a
mismatch unless `--ignore-provenance` is passed.
Within one build the marks still vary from run to run: the standard library seeds its hash
tables randomly in each process, which changes what runs at a case's deepest point.
Over 24 identical runs, 20 of the 429 marks moved, by at most 184 B, which is 0.14% of the
127,487 B mark it moved; the largest share was 152 B of 7,343 B, 2.07%.
The variation is a frame or two, a number of bytes rather than a share of the mark.
With the seeds pinned (an `LD_PRELOAD` that fixes `getrandom`) twelve runs were
byte-identical, with address-space randomization on or off; turning it off alone did not
make two runs agree.
A case fails when it grows past the baseline by more than the baseline's `slack` (2%) or its
`slack_bytes` (256 B), whichever is larger, which absorbs that variation, or when its outcome
changes; an outcome change is an acceptance change, which the report says needs a versioned
release.
A case well under the baseline is reported as a note: lower the baseline explicitly, never as
part of a check.

```sh
python3 rust/engine/benches/stack_height.py --write-baseline
```

That is the ratchet: each refactor that lands lowers the marks it claims to lower, and the
baseline follows.
The baseline names the engine tree it was measured at rather than the commit: the hash of
HEAD's `rust/engine` tree with the baseline file left out.
A rebase-merge rewrites the commit but not the tree, so the name still finds the measured
source on the target branch.
The baseline file is left out because it lies inside the tree it names; without it, writing and
committing the baseline leaves the hash where it was, so the baseline's own commit holds the
tree it records.
`--write-baseline` refuses a checkout with uncommitted engine changes, which HEAD's tree does
not hold: commit them, write the baseline, and commit it on its own.
`--allow-dirty` writes one anyway and records `"dirty": true`.
The check prints whether the checkout holds the baseline's tree.
The marks are native; they show whether a refactor shrinks frames, and they do not predict
which cases trap on Wasmtime or V8, whose frames differ (report §1.2-§1.4).
The wasm lanes of Phase 0, which run the same corpus under Wasmtime, Node and
workerd and report per-function frame sizes, live in `rust/engine/stack-lanes/`
(its README describes them).

## XS microbenchmark comparison

The separate XS microbenchmark comparison is runnable with:

```sh
CARGO_INCREMENTAL=0 RUST_MIN_STACK=33554432 python3 rust/engine/benches/xs_compare.py
```

It measures parse/code generation, property access, calls, allocation churn, and
string operations, alternating engine order over one warmup and seven samples.
Each sample checks an independently specified result.
The report retains sample order, source digests, both revisions, and build settings.
The nightly workflow measures this slice and uploads the report.
`--check-micro` additionally fails when its geometric mean exceeds 2.0x XS elapsed time.
Without that option, command success means valid measurements, not an envelope pass;
`within_microbenchmark_limit` contains the measured decision.

XS uses its pinned oracle build at optimization level 2.
Rust uses the workspace release profile.
Machine creation and teardown are excluded on both sides.
XS compilation times `fxParseScript`; execution includes script preparation, promise
jobs, and result rendering, while bytecode capture is outside both intervals.
IronHorse compilation times `compile_atoms_with`; execution includes intrinsic linking
and `Interp::run`, including completion rendering.
These are fresh-machine microbenchmarks, not steady-state daemon workloads.
Allocation churn is not a direct measurement of collection pauses or heap footprint.
The report always marks the full stage-8 envelope unavailable until its remaining
daemon and comparable heap-footprint measurements exist.

## Hardened closure objects

The characteristic object of hardened JavaScript is a maker's result: a frozen record of
methods, each a fresh closure over the instance's own state.

```js
const makeCounter = (id, start) => {
  let count = start;
  let total = 0;
  const self = harden({
    getId() { return id; },
    getCount() { return count; },
    // ... five more, one calling another of `self`'s methods, one taking another counter
  });
  return self;
};
```

Every instance has the same method names in the same order, every method value comes from the
same function code as its counterpart on every other instance, and only the captured state
differs.
An engine that recognized that shape could share one layout and one set of code pointers
across instances and keep only the captured cells per instance, much as hidden classes share
layouts across objects.
This benchmark measures that pattern so such a change shows up as a large win here, and a
change that does nothing for the pattern does not.
It is a yardstick, not a gate: it is outside `run.py`'s roster and `baseline.json`.

Run it serially in release mode (it takes about ten minutes on a 32-core host, most of it
XS at 100,000 instances):

```sh
CARGO_INCREMENTAL=0 RUST_MIN_STACK=33554432 cargo test --manifest-path rust/engine/Cargo.toml \
  --locked --release -p ironhorse-262 --test hardened_closures_bench \
  -- --ignored --nocapture --test-threads=1
```

`HARDENED_CLOSURES_ONLY=<prefix>` keeps the cases whose `variant/phase/size/` starts with the
prefix, such as `record`, `closures/calls` or `closures/construct/1000/` (the trailing slash
excludes 10,000).
The test lives in `ironhorse-262` because that crate links the XS oracle.
It needs the `c/moddable` submodule, like the other XS comparisons.

### The workload

[`hardened-closures/workload.js`](hardened-closures/workload.js) is the only source.
The driver prepends `VARIANT`, `PHASE` and `SIZE`, compiles the program once, and runs it on
a fresh machine per sample on each engine.
There are three kinds of instance (counter, account and gauge) with the same seven methods
(`getId`, `getCount`, `getTotal`, `increment`, `reset`, `bump`, `absorb`) in the same order,
each kind with its own method code.
`bump` calls two of the same object's methods; `absorb` takes another instance of the same
kind.

| Phase | Work | What dominates |
|---|---|---|
| `empty` | nothing | the fixed cost of a run, subtracted from the others |
| `construct` | make `SIZE` counters and keep them | minting a frozen object with seven fresh closures |
| `calls` | `construct`, then four rounds of six calls on every instance at one call site | property lookup on a frozen object and the call through a closure, at a site that sees one kind |
| `poly` | the same with the three kinds interleaved at one site | the same, at a site that sees three kinds with the same method names |
| `churn` | make `SIZE` counters, exercise each, keep only the last batch of 16 | allocating closures and their contexts that die young |

Each run returns `variant:phase:size:digest`, where the digest folds every call's result.
The driver takes XS's result as the expectation, asserts that Iron Horse returns the same
string, and asserts that the string names the case it ran.
All four variants of a phase and size return the same digest, which shows the controls do the
same work.

The subject variant is `closures`, at 1,000, 10,000 and 100,000 instances.
Three controls run every phase at 10,000:

- `unfrozen`: the same makers without `harden`;
- `class`: hardened classes with private fields and methods on the prototype;
- `record`: one hardened methods record per kind, with the state passed explicitly as a plain
  record (`state.methods.increment(state, delta)`), the shape a fixed-shape optimization
  would approach.

### Reading the output

Each case prints one `HARDENED_CLOSURES` line: the median execution time of seven samples
after one warmup on each engine, alternating which engine runs first; the ratio of Iron Horse
to XS; both engines' computrons; and footprint.
Times include Iron Horse's intrinsic linking and XS's script preparation, and exclude
compilation and machine creation, as in the XS microbenchmark comparison.
`HARDENED_CLOSURES_SAMPLES` lines keep the samples.
`HARDENED_CLOSURES_RATIO` lines give the headline: the closure workload's time over each
control's, both net of their `empty` runs, at 10,000 instances.

Footprint comes from one more untimed Iron Horse run per case: the live slots and chunk bytes
the run adds to a freshly linked machine, and those slots by kind (`instance`, `closure`,
`reference`, `property`, `scalar` and `other`).
Iron Horse collects nothing within a run, so for `churn` these count every instance made.
For XS the line gives `currentHeapCount` and `currentChunksSize` at the end of the run, after
whatever collections XS made during it.
Neither engine reports allocations by object, closure and environment record separately;
the Iron Horse census by slot kind is the closest measure.

Iron Horse runs with its slot ceiling raised to `CONSENSUS_MAX_SLOT_CEILING`.
The default ceiling of one million slots holds about 14,000 of these objects, so the
100,000 sizes halt with `HeapExhausted` under the default profile.
XS's time grows quadratically with the number of retained closure objects, so above 10,000
instances its oracle run is its only sample.

### Results at `458bfc565`

[`results/hardened-closures-458bfc565.txt`](results/hardened-closures-458bfc565.txt) keeps the
full output of one run on a shared 32-core Linux x86_64 host.
Absolute times from that host are not CI's; read the ratios.
All 28 cases returned the same digest on both engines.

Times in milliseconds, net of the variant's `empty` run (Iron Horse about 1.0, XS about 0.1).
"Calls only" subtracts the same size's `construct` run.

| `closures` | Iron Horse | XS | Iron Horse / XS |
|---|---|---|---|
| construct 1,000 | 29.1 | 6.05 | 4.8 |
| construct 10,000 | 300 | 613 | 0.49 |
| construct 100,000 | 3,185 | 132,274 (one sample) | 0.02 |
| calls only 1,000 | 18.5 | 2.6 | 7.1 |
| calls only 10,000 | 313 | (noise; see below) | |
| poly calls only 1,000 | 18.2 | 2.8 | 6.5 |
| poly calls only 10,000 | 328 | | |
| churn 1,000 | 35.3 | 2.75 | 12.8 |
| churn 10,000 | 432 | 37.6 | 11.5 |
| churn 100,000 | 3,695 | 259 (one sample) | 14.3 |

| 10,000 instances | `closures` | `unfrozen` | `class` | `record` |
|---|---|---|---|---|
| Iron Horse construct | 300 | 85.8 | 29.4 | 20.7 |
| Iron Horse calls only | 313 | 237 | 234 | 220 |
| Iron Horse poly calls only | 328 | 235 | 252 | 216 |
| Iron Horse churn | 432 | 142 | 99.0 | 86.6 |
| XS construct | 613 | 194 | 5.64 | 3.18 |
| XS calls only | | 34.0 | 25.6 | 27.3 |
| XS churn | 37.6 | 15.8 | 9.84 | 8.29 |

The printed headline ratios (`closures` over each control, net of `empty`, Iron Horse):
construct 3.5x `unfrozen`, 10.2x `class`, 14.5x `record`;
calls including construction 1.9x, 2.3x and 2.6x;
poly likewise 2.0x, 2.2x and 2.6x;
churn 3.0x, 4.4x and 5.0x.

Footprint per instance, from `construct` at 10,000 net of `empty` (the same at every size):

| | Iron Horse slots | Iron Horse chunk bytes | Iron Horse bytes (24 per slot) | XS slots | XS chunk bytes | XS bytes (32 per slot) |
|---|---|---|---|---|---|---|
| `closures` | 69 | 774 | 2,430 | 68.8 | 352 | 2,553 |
| `unfrozen` | 55 | 146 | 1,466 | 68.7 | 352 | 2,551 |
| `class` | 1 | 0 | 24 | 4.9 | 58 | 215 |
| `record` | 5 | 0 | 120 | 4.7 | 58 | 209 |

Iron Horse's 69 slots for a hardened instance are, by kind, 22 `instance`, 17 `scalar`,
15 `reference`, 8 `closure` and 7 `other`; the unfrozen instance has the same except 10
`scalar` and no `other`.
So `harden` adds 14 slots and 628 chunk bytes to every instance, about 960 bytes, where XS's
`harden` adds nothing (it sets flags).
The `class` row undercounts: Iron Horse keeps private fields outside the slot and chunk
arenas, which this census does not see.
Computrons per instance agree with XS within 8% in every case, so the two meters charge this
workload alike.

Where the time goes on Iron Horse:

- Construction is mostly `harden`: 300 ms hardened against 86 ms unfrozen, so about
  21 microseconds of the 30 per instance freeze one object and its seven methods.
- A call on a hardened closure object costs 1.3x to 1.4x a call on any control, and the
  unfrozen closure object calls as fast as the class and record controls.
  Since the unfrozen object makes the same closure calls, the difference points at the
  lookup of own methods on a frozen object rather than at the call.
- The three-kind site costs about the same as the one-kind site on every variant (within
  8%), so today nothing at a call site depends on seeing one kind.
- Churn costs more per instance than construction (43 against 30 microseconds), and it
  retains all of it: about 2.4 KB per instance made, until the run ends.

XS's construction time grows quadratically with the number of retained closure objects,
hardened or not (6 ms, 613 ms and 132 s for 1,000, 10,000 and 100,000), while its `class`
and `record` controls and its churn stay linear.
At 10,000 and above that cost swamps everything else in XS's time, so the XS calls-only
difference at those sizes is noise, and Iron Horse / XS below 1 there says nothing about
Iron Horse.
At 1,000, where XS is linear, Iron Horse takes 4.8x XS to construct, 7x to call and 13x to
churn.

### Pull request #1346

Pull request #1346 (exploit frozen ordinary objects) is the kind of change this benchmark
should reward, so it was measured against its parent, #1303's head, with this benchmark's
files copied into both (two passes, alternating which revision runs first;
[`results/hardened-closures-pr1346.txt`](results/hardened-closures-pr1346.txt)).
Iron Horse means of the two passes, in milliseconds:

| `closures` | parent | #1346 | ratio |
|---|---|---|---|
| construct 1,000 | 33.0 | 27.8 | 0.84 |
| construct 10,000 | 312 | 271 | 0.87 |
| calls 10,000 | 576 | 530 | 0.92 |
| poly 10,000 | 540 | 536 | 0.99 |
| churn 10,000 | 366 | 321 | 0.88 |
| `unfrozen` calls 10,000 | 300 | 331 | 1.10 |
| `record` calls 10,000 | 273 | 285 | 1.05 |

Digests, computrons and live slots are identical on both revisions.
#1346 cuts the chunk bytes a hardened instance adds from 656 to 420 and construction time by
about 14%, and leaves the 69 slots per instance and the per-call cost (calls minus construct:
265 against 260 ms) where they were.
So it moves the first item below (hardening a fresh object), not yet the second (the lookup)
or the third (the per-instance slots).
The controls' 5% and 10% slowdowns are within this host's run-to-run noise (two passes);
a decision on #1346 would need its own milestone-grade measurement.

### What an optimization has to change to win

A change wins here when it moves `closures` toward `record` without moving the controls.
The numbers say where the room is:

1. **Hardening a fresh object of a known shape.**
   Seven tenths of construction time, and 14 slots and 628 bytes per instance, are
   `harden`'s.
   If makers' results were recognized as instances of one shape (the same property names in
   the same order, each a function from the same code), the 14 slots and the integrity
   work could come from the shape rather than be rebuilt per instance.
   (This run did not attribute those slots to particular properties.)
2. **Property lookup on frozen objects.**
   Calls on frozen closure objects are 1.3x to 1.4x slower than on unfrozen ones.
   A frozen object's layout never changes, so a lookup can be resolved once per shape.
   That is the kind of change pull request #1346 makes for frozen ordinary objects.
3. **Per-instance closure records.**
   An unfrozen instance still costs 55 slots and 146 bytes against the record control's 5
   slots.
   A shape that shares the code pointers, function metadata and method table, and keeps
   only one context of captured cells per instance, would approach the `record` row:
   about 2.3 KB per instance saved at 10,000 instances, and the same for every churned
   instance.

A change that only speeds up the call itself would move every variant alike and leave the
ratios where they are.

### An Iron Horse divergence this workload found

At `458bfc565`, an array element or integer-keyed property that Iron Horse creates from the
value of a `const` binding is read-only.
In strict mode a later write to it throws `TypeError: set ?: not writable`; in sloppy mode
the write is silently dropped.
XS and the specification make the element writable.

```js
'use strict';
const value = 7;
const array = [];
array.push(value);
array[0] = 8; // Iron Horse: TypeError. XS: array[0] === 8.
```

The `const` can be one step removed: a maker that ends `return self;` with `const self`
produces values whose array elements are read-only once pushed.
A value read from a `const` binding appears to carry the binding's read-only slot flag, and
the paths that create elements keep it: for example, the `None` arm of `ordinary_index_set` in
`ironhorse-vm/src/interp/property/indexed.rs` stores the incoming value's flags unchanged.
Both `array[index] = value` and `push` show the fault; named properties do not.
The first version of `churn` overwrote a ring of 16 instances in place and diverged from XS
from its 33rd instance.
`churn` now replaces whole batches instead, so the benchmark measures what it is for; the bug
is left for its own fix.

## Code size (F106/F122)

The envelope's other footprint clause — "code size within 2x of `libxs.a`" —
now has an instrument:

```sh
python3 rust/engine/benches/code_size.py            # report
python3 rust/engine/benches/code_size.py --check-code-size   # and fail above 2x
```

It sums `.text` across the Moddable XS translation units in `libxsoracle.a`
(excluding this repository's own `xs_shim` object) and across the release
rlibs of the engine crates, and reports the ratio against the design's bar.
`xs_compare.py` includes the same measurement in its report.

The engine is currently around **6x** XS by this measure, against a 2x bar.
That number is reported and not gated: an rlib carries every monomorphized
instantiation the crate emitted, including ones a linker would discard, so it
is an upper bound rather than a linked-binary figure, and gating a bar the
tree is nowhere near would redden every run without saying anything the
number does not. The point of the instrument is that the clause stopped being
unfalsifiable; `--check-code-size` is the gate for when the bar is reachable.

## Heap footprint (F106/F122)

The envelope's other footprint clause — "heap within 1.1x" — also has an
instrument now, and both sides of it:

```sh
RUST_MIN_STACK=33554432 cargo test --release -p ironhorse-262 \
  --test xs_footprint_bench -- --ignored --nocapture --test-threads=1
```

The oracle shim reports XS's own `currentHeapCount` and `currentChunksSize`;
the engine reports `SlotArena::xs_accounted_byte_size` (XS's 32-byte unit, so
the ratio reads the bar as written) and `SlotArena::resident_byte_size` (what
the process actually holds). `xs_compare.py` runs it and folds the result in.

The measured picture is not one number. On property access, calls and string
work the engine sits at roughly **0.2x** XS, because XS boots a much larger
intrinsics set. On allocation churn it sits at about **2.5x**, above the 1.1x
bar — which is where the design's parenthesis, "the slot accounting is
identical by construction; overhead can come only from arena bookkeeping",
stops being true: nothing collects within a crank, so churned garbage is
still resident at the boundary. That is the residue of F010/F076, and this is
the first measurement that shows its cost.

Reported, not gated, for the same reason as code size.

The one clause of the envelope still without an instrument is the
four-variant daemon benchmark, whose fourth arm stays blocked until
`endor worker -e ironhorse` speaks the worker protocol.

## Daemon arm: explicitly blocked

The fourth daemon variant cannot run yet.
`endor worker -e ironhorse` explicitly refuses the worker protocol in
`rust/endo/src/ironhorse_engine.rs`; CBOR transport, host functions, and SES boot
are still needed (F054's open host-function half and roadmap stage 4).
`packages/daemon/test/bench-daemon.js` reports that blocker, and an explicit
`--ironhorse-only` invocation fails instead of timing a substitute or silently skipping.
Per the requested scope, this change does not implement that worker protocol.
Consequently it does not claim the four-variant daemon envelope is measured or met.

## Checker tests

```sh
python3 -m unittest discover -s rust/engine/benches -p 'test_*.py'
```

## Compiler algorithms (F065, first increment)

The compiler growth gate covers a 1.024 MB branch-heavy Script and declaration-heavy
Script, sloppy eval, strict eval, and function bodies.
The original gate used `<2.5x` at every adjacent doubling for elapsed time and parse
computrons, checked deterministic bytecode and symbols, and ran in the nightly job.
The current elapsed-time policy below evaluates approximately linear growth over
the complete fixed range; adjacent metering checks remain unchanged.
The before/after measurements and exact fixture digest are recorded in
[results/f065-compiler-algorithms.json](results/f065-compiler-algorithms.json).
The baseline revision is recorded there; use its recorded fixture to reproduce the
historical measurement.
For a fresh comparison with today's fixture, copy both `performance_bench.rs` and
`common/compiler_growth.rs` into that revision's compiler tests.
Both revisions were measured serially with the same release toolchain and machine.
This increment changed algorithms without changing charges.
The later compiler-budget, runtime, and daemon increments below completed bounded
compilation charging through the F051 bridge.

```sh
cargo test --manifest-path rust/engine/Cargo.toml --locked --release \
  -p ironhorse-compile --test performance_bench -- --ignored --nocapture --test-threads=1
```

## Indexed string receivers (F044)

The receiver-length gate times 100,000 calls to each of the nine indexed String
methods and a property-index control, with construction and relinking excluded.
Lengths range from 16 to 4096 UTF-16 code units with identical dispatch counts and
raw charges for each method.
A second gate measures cold and resident lazy arenas from 32,768 to 1,048,576 units,
with 1000 calls per crank and separate metering checks for each arm.
Both use one warmup and five samples, comparing medians against the smallest size
with a `<2.5x` ceiling.
The VM unit tests additionally assert zero whole-string decodes for 100,000
`charCodeAt` calls and bounded extent faults for indexed reads across page boundaries.

[results/f044-string-indexing.json](results/f044-string-indexing.json) records all
56 before/after measurements, the baseline revision, and the identical fixture digest.
Copy this commit's `scaling_bench.rs` into the baseline revision to reproduce it.
Both timing gates fail before the fix and pass afterward; raw charges are unchanged.
These gates run with the existing nightly scaling suite.

```sh
cargo test --manifest-path rust/engine/Cargo.toml --locked --release \
  -p ironhorse-snapshot --test scaling_bench string_ \
  -- --ignored --nocapture --test-threads=1
```

## Collections and iterator buffers (F045)

[results/f045-collections-and-iteration.json](results/f045-collections-and-iteration.json)
records the before/after data for the collection index, cached live count, and shared
iterator buffers.
Map insertion and string iteration now pass the existing doubling threshold with
unchanged computrons.
At that revision, the end-to-end for-in fixture still failed because constructing
its named-property object was quadratic, independent of iterator traversal.
The follow-up construction fix below closes that remaining gate.

The additional `for_in_traversal_scales_after_construction` fixture measures traversal
separately and reports the single setup time alongside its traversal median.
It uses one warmup and seven measured cranks per size, checks raw charges and dispatch
counts, and requires both traversal time and raw charges to grow by less than 2.5x.
It fails before the iterator fix and passes afterward.
This separates evidence for the repaired traversal from the construction cost
that the subsequent increment addresses.

```sh
cargo test --manifest-path rust/engine/Cargo.toml --locked --release \
  -p ironhorse-snapshot --test scaling_bench for_in_traversal \
  -- --ignored --nocapture --test-threads=1
```

## Bytecode ownership and fresh realms (F176)

The lifecycle gate executes a caller-owned `Rc<[u8]>` 1000 times at each buffer size,
from a seven-byte program to 8 MiB with an unreachable tail.
It requires median execution time to remain within 2.5x of the smallest buffer.
The same fixture also measures 1000 fresh symbol-linked compartment evaluations.
Both use one warmup and five measured samples.
A production fixture additionally measures `Machine::evaluate`, including compilation
and default metering, in `rust/endo/tests/ironhorse_lifecycle_bench.rs`.
The production fixture is a manual measurement; the VM lifecycle gate runs nightly.

[results/f176-lifecycle.json](results/f176-lifecycle.json) records the paired runs,
revisions, fixture digests, and build prerequisites.
The shared-buffer gate fails before the fix and passes afterward.
Raw charges remain unchanged in all measured cases.
The slice-based compatibility APIs still acquire owned bytecode; callers already
holding an `Rc<[u8]>` use the shared APIs to avoid that conversion.
Creating an `Rc<[u8]>` from freshly compiled `Vec<u8>` remains one ownership conversion.

Fresh realms copy an immutable, pristine linked template into independent mutable
arenas and tables; guest execution never mutates the cached template.
The cache holds one exact symbol-table variant per machine.
Tests compare outcomes, raw charges, and metering callbacks against explicit fresh
boot, including repeated mutation, throws, meter refusals, and symbol-table changes.

```sh
cargo test --manifest-path rust/engine/Cargo.toml --locked --release \
  -p ironhorse-snapshot --test lifecycle_bench -- --ignored --nocapture --test-threads=1
cargo test --manifest-path rust/endo/Cargo.toml --locked --release \
  --test ironhorse_lifecycle_bench -- --ignored --nocapture --test-threads=1
```

## Property and call classification (F119)

The classification fixture measures 500,000 ordinary property reads, plain function
calls, array length reads, and native calls in both small and populated realms.
The populated realm retains collections, wrappers, buffers, typed views, RegExp,
Intl objects, and a proxy, so membership probes encounter populated side tables.
Compilation, linking, and VM boot are outside the timer; guest setup is included.
Each case uses one warmup and five measured runs and checks repeatable raw charges
and dispatch counts.

[results/f119-classification.json](results/f119-classification.json) records paired
measurements against the preceding commit, using the identical fixture on the same
host and release toolchain.
The fixture runs nightly and retains its timings as an artifact.
These fixed-workload measurements report changes without imposing a scaling threshold.
Populated-realm property reads and native calls improve about 6% in this run;
small-realm results are roughly unchanged.
The derived index adds about 0.65 microseconds per fresh scalar compartment (6%)
and about 0.51 microseconds per fresh intrinsic compartment (2.4%).
The artifact retains these costs alongside the improvements, with unchanged charges.

```sh
cargo test --manifest-path rust/engine/Cargo.toml --locked --release \
  -p ironhorse-snapshot --test classification_bench \
  -- --ignored --nocapture --test-threads=1
```


## Named-property construction and updates (F045, final increment)

[results/f045-property-construction.json](results/f045-property-construction.json)
records before/after measurements against the preceding commit.
The original end-to-end for-in gate now passes its unchanged doubling threshold.
Long named-property chains use a derived arena index, while enumeration continues
reading the authoritative insertion-order chain.
Pending intrinsic installation copies and scans only the new name-table suffix;
its absolute installation floor still protects guest deletions and replacements.
The install pass retains scans over intrinsic/function metadata, so this change
makes no universal constant-time claim about realms with growing function populations.

The `property_lookup_bench` control performs 10,000 updates to an existing property
on objects with 256 through 16,384 names, excluding construction and relinking.
It reports one setup time and the median of five runs after one warmup.
Its size gate fails before the fix and passes afterward, with identical raw charges
and dispatch counts across revisions and sizes.
Both this control and the original construction gate run nightly.
At 16,000 properties, end-to-end construction plus for-in improves about 38x;
10,000 updates on a 16,384-property object improve about 312x.
Dispatch controls include slowdowns up to 5.3%, while fresh-realm controls stay
within 1%; the artifact records these alongside the gains without a significance claim.
The write-path membership vector grows to the highest indexed slot, like the
arena's existing liveness metadata; it is derived rather than serialized.


```sh
cargo test --manifest-path rust/engine/Cargo.toml --locked --release \
  -p ironhorse-snapshot --test property_lookup_bench \
  -- --ignored --nocapture --test-threads=1
```

## Checkpoint sections (F043, foundation only)

The checkpoint fixture retains arrays of 1000, 10,000, and 50,000 elements and
times only the checkpoint following a `1 + 1` crank.
It checks identical raw charges, zero slot/chunk writes, and complete restored-image
equality outside the timer.
One warmup and seven measured checkpoints give the median for each size.
The consecutive-size ceiling is 2.5x; this is a sublinear-growth instrument with
unequal size steps, rather than the doubling test used by other fixtures.

[results/f043-section-foundation.json](results/f043-section-foundation.json) retains
paired measurements for the section identity and integrity primitives.
Both foundation revisions failed at 10,000 and 50,000 elements; F043 was still open.
At that revision, checkpoints still copied, encoded, hashed, and stored the whole small state.
The primitives preserved legacy framing without activating a new store schema.
The timing differences do not establish an improvement; the largest case is slower.
This MemoryStore array fixture does not establish SQLite write amplification or
coverage of all side tables.
Sectioned backend storage, migration, dirty extraction, and broader fixtures must
land before claiming the checkpoint fix.
The dirty-selection increment below makes this instrument a nightly gate.

```sh
cargo test --manifest-path rust/engine/Cargo.toml --locked --release \
  -p ironhorse-snapshot --test checkpoint_scaling_bench \
  -- --ignored --nocapture --test-threads=1
```

## Section storage and migration (F043, second increment)

Schema 28 replaces the whole-small-state leaf with a tree of 32 section leaves.
Schema 26 remains the earlier CESU-8 NAME migration.
Schema 27 retains canonical small state and authenticated manifest policy.
SQLite stores section payloads and hashes separately; migration from schema 27
verifies the old root and seal before atomically restamping without changing payloads.
The migration tests cover partial-insert rollback, table-creation rollback, retry,
and byte-preserving refusal of incompatible legacy stores.
The canonical container hash and raw-charge golden values remain unchanged;
the store seal changes because it binds the new schema and root.

[results/f043-section-storage.json](results/f043-section-storage.json) records the
original pre-rebase MemoryStore checkpoint pair under its earlier schema.
Fresh latest-base measurements follow final integration.
Both storage-only runs fail its scaling threshold; F043 was still open.
The integrated sparse protocol retains omitted sections, validates each supplied
payload canonically, and retains the shared manifest seal over the authenticated root.
MemoryStore and SQLite write only changed sections; FileStore still rewrites its file.
SQLite tests verify that a `1 + 1` crank with 10,000 live array elements updates only
the meter section on both cached and cold paths, and that a failed array write
rolls back before a successful retry.
That increment still extracted and hashed every section to discover changes.
These MemoryStore timings do not establish SQLite performance.
At 50,000 retained array elements, the measured checkpoint median falls from
14.36 ms to 3.82 ms (3.76x), but its growth remains linear and fails the gate.


## Dirty section extraction (F043)

[results/f043-dirty-selection.json](results/f043-dirty-selection.json) retains the
same-host pair against the section-storage commit, with unchanged fixture and charges.
At 50,000 retained array elements, the checkpoint median falls from 4.745 ms to
0.0183 ms (260x), and the original 2.5x growth ceiling passes at both size steps.
This is MemoryStore array timing, not a SQLite throughput measurement.

VM mutation tracking selects sections before materialization and encoding.
Mixed-state counter tests retain arrays, Map entries, and 1000 names; unchanged
checkpoints perform zero array, collection, and name extraction or encoding.
Full restored-image comparisons run outside the counted window, and a full-extraction
positive control checks that the counters observe real work.
Fresh sessions and warmed eager/lazy resumes are covered.
The first checkpoint after restore may serialize normalization changes; only its
successful commit establishes the clean baseline used by subsequent checkpoints.
SQLite migration and failed-write retry tests exercise that baseline boundary.
Session-owned tokens invalidate clean state when interpreters are swapped or another
caller acknowledges a snapshot.
FileStore retains its whole-file rewrite behavior.

The artifact also retains 80 paired dispatch, string, collection, and property
controls with identical charges and passing scaling gates.
An initial ordinary-read dispatch result was 34.4% slower; a full paired repeat
measured 2.4% for that case and up to 7.1% slower across dispatch cases.
Both runs remain in the artifact; these medians do not establish statistical significance.

## Compiler work budget (F065, second increment)

[results/f065-compiler-budget.json](results/f065-compiler-budget.json) retains all
paired legacy runs, including failures, and the new API overhead measurements.
The reviewed 32,000-branch median is 120.9 ms through the legacy API and 129.3 ms
with a live charge callback (about 7% overhead); bytecode and symbols are identical.
All three new fixture modes pass the unchanged 2.5x time/charge growth ceiling.
The legacy baseline and candidate both had noisy failures in earlier pairs.
The final baseline fails at 2.535x branch growth; the final candidate passes.
These medians establish neither a legacy-path speedup nor statistical significance.

The rebased implementation uses the shared `ironhorse-meter-5` release, retaining
upstream weights while changing charging sites and enforcing checked raw limits.
Releases 1–4 and their digest pins remain immutable.
Source admission costs `COMPILE_SOURCE_BYTE_METERING` per UTF-8 byte and occurs in
the lexer before its character/offset allocations.
Tokens, scoper operations, coder nodes/records, symbol interning, and reserved scans
use the shared token/work weights.
BigInt conversion keeps upstream's incremental charges for each growing limb scan;
regexp validation retains upstream’s bounded inner-work checks, including string-set
products, and charges each reported work delta exactly once.
Repeated `using` disposal-slot searches reserve declaration count before traversal.
Optimizer and serialization passes reserve linear scans before allocation.
These weights are deterministic policy, not calibrated CPU time or XS parity.

`ParseMeter` clones retain cumulative charges across errors and compiler panics.
A hard raw allowance caps the bill; multiplication overflow or an attempted excess
consumes only the remaining allowance and refuses stickily.
Host callbacks receive the actual charged delta, with no callback after refusal.
Reentrant charging fails closed, and non-meter panics retain progress and propagate.
Only the private meter refusal is translated at the compilation boundary.
Exact-budget completion remains distinct from an attempted excess.

`compile_atoms_budgeted_with_limit` preserves upstream's `CompiledAtoms` receipt and
Module-aware goal dispatch, with both a raw allowance and a live host callback.
The retained-meter goal API also supports Module, Script, and Eval without changing
atom identity.
Legacy unlimited APIs still count all phases under the shared table.
The following increments integrate the stronger bounds with runtime and daemon meters.

The artifact above records the original pre-rebase pair and its earlier cost policy;
its timings and charges are historical evidence, not measurements of release 5.
A fresh pair against the updated base is required after integration.
The fixture's legacy `raw=0` denotes no host compilation bill, not zero parse work.

```sh
cargo test --manifest-path rust/engine/Cargo.toml --locked --release \
  -p ironhorse-compile --test compile_budget_bench \
  -- --ignored --nocapture --test-threads=1
```

## Live runtime compilation charges (F065, third increment)

`SourceCompiler` now receives a raw allowance and a borrowed live charge callback.
The VM drives it for both `eval` and `Function`, records charges before subsequent
work, and treats refusal as uncatchable `MeterAbort` before relinking or retaining
compiled code.
A successful `CompiledSource.parse_meter_raw` is a receipt checked against callback
deltas; the VM does not charge it again.
The conformance compiler retains its shared meter across its unwind boundary.
Tests compare charged and legacy compilation on the same outer program, proving
that successful, nested, and caught-syntax-error paths add exactly the compiler bill.
Compilation checks saturate the next threshold, preserving the accumulated index
when an accepting host's interval would otherwise wrap it to zero.

The integrated implementation uses the shared `ironhorse-meter-5` release.
Its upstream source/token/work weights and immutable earlier release pins remain
intact; the runtime seam adds a checked raw allowance and verifies live receipts.
Historical snapshots retain their named cost-table refusals and migration tests
continue to authenticate both the version and table digest.

The compiler-budget growth fixture now runs in the nightly compiler scaling lane.
The following increment extends these charges to top-level daemon and worker source.

[results/f065-runtime-compilation.json](results/f065-runtime-compilation.json)
records the original pre-rebase same-host release pair against the compiler-budget
commit, using its earlier cost policy; these are not release 5 measurements.
At 4,000 branches, eval measures 6.34 ms before and 6.27 ms after; Function measures
5.10 ms before and 5.61 ms after (about 10% overhead).
The 1 MB comment case refuses earlier, falling from 5.87 ms to 2.56 ms.
These medians do not establish statistical significance or an eval speedup.
A rejected live source admission retains its full reserved charge before host
refusal, which can exceed the host threshold; the artifact records all raw bills.
The fixture excludes outer compilation and realm creation/linking, while timing
nested source preparation, compilation, relinking, and execution together.
Successful fixtures pin their results (`1` for eval, `undefined` for Function).
Refusal timings compare deliberately changed outcomes: the old 1,000- and
10,000-byte comment cases complete, while the old 1 MB case already aborts later.
Earlier termination is not a same-work compiler acceleration, and timed caller
string allocation/decoding means these measurements do not establish constant-time
VM refusal.
Byte identity is established by the compiler corpus; runtime tests separately check
result equality and exact added charges.

```sh
cargo test --manifest-path rust/engine/Cargo.toml --locked --release \
  -p ironhorse-262 --test runtime_compile_bench \
  -- --ignored --nocapture --test-threads=1
```

## Top-level compilation charges (F065, fourth increment)

Daemon and worker source now enter the compiler with a hard raw allowance derived
from the crank budget and remaining meter capacity.
Source admission occurs before lexer allocation.
The stateless daemon moves the actual meter and host callback into its cached realm,
retaining the index and next consultation threshold without resetting or replaying
compilation charges.
Host consultation occurs outside the template cache borrow, allowing reentrancy.
The persistent daemon arms before compilation and symbol preparation; failures
rewind the entire pending checkpoint window, just as execution failures do.
Compile errors report their attempted raw bill even though the heap and persistent
meter rewind together.
The worker uses a budgeted Script entry point to preserve declaration semantics;
failed preparation exits before checkpointing or releasing a successful result.

[results/f065-top-level-compilation.json](results/f065-top-level-compilation.json)
records the original serial same-host release pair against `5b1e132d6`,
using the pre-rebase cost policy; it is not a release 5 measurement.
For 1,000 stateless evaluations, scalar time changes from 27.77 ms to 28.34 ms
(about 2% overhead), and intrinsic-heavy time from 44.65 ms to 51.80 ms
(about 16% overhead).
Timings cover the whole batch; raw charges and computrons are per evaluation.
The raw bills intentionally increase from 541,976 to 7,816,472 for the scalar and
from 2,149,216 to 42,453,856 for the intrinsic-heavy source.
These medians are not statistical significance claims or persistent-store timings.
Tests separately verify exact charge deltas, Script parity, cache reuse and
reentrancy, refusal before dispatch, and rollback of pending cranks.
This completes top-level integration under the shared `ironhorse-meter-5` release.
Upstream's periodic dispatch checkpoint is retained alongside compilation checks.

## Integrated verification

The [implementation report](../architecture-review/2026-09-06/PERFORMANCE-FIXES.md)
records coverage, compatibility changes, and final integration evidence.
The per-increment results above preserve their original pre-rebase source revisions;
they must not be treated as timings of the integrated release-5 implementation.
`integration_compile_bench.rs` uses the callback API common to both releases so the
same fixture can measure successful branch/declaration compilation and named refusal.
The general control runner is separate from the finding-specific scaling fixtures.

When the nightly compiler gate fails, `profile_compile.py` builds an isolated
archive of the checked-out engine with checked phase-timing probes.
It records parsing, scoping, code generation, optimization, serialization, and
teardown in `compiler-phases.log` while retaining the original gate failure.
The diagnostic has its own target directory, uses the engine toolchain pin, and
removes its temporary checkout on exit.
Probe timings include their overhead; the uninstrumented gates remain authoritative.
The compiler step uses `--no-fail-fast` so both budget and original algorithm
fixtures produce results even if one fails.

`OPT` is a submeasurement within `PHASE serialize`; those two columns overlap.
A diagnostic timeout terminates the entire compiler/benchmark process group before
removing its temporary checkout, so later measurements cannot overlap orphan work.

## Approximately linear compiler growth

Compiler verification now targets approximately linear growth over the measured
range, rather than requiring a separate optimization for each cache transition.
For elapsed time, the fixed 2.5x per-doubling allowance is applied geometrically
across the complete fixture range: `t(last) / t(first) < 2.5^log2(n(last)/n(first))`.
For 4,000–32,000 branches this allows less than 15.625x total growth across 8x input;
linear growth is 8x and quadratic growth is 64x.
The shorter 2,000–8,000 declaration range allows less than 6.25x across 4x input.
This relaxes sensitivity to a localized cache transition, and is a measured growth
envelope rather than proof of asymptotic complexity.
Every adjacent elapsed ratio remains visible, while adjacent meter checks, exact
receipts, and the separate 1.25x cross-revision controls remain unchanged.
The checker rejects incomplete or invalid samples and has synthetic linear,
cache-transition, superlinear, and quadratic regression cases.

## Interpreter decomposition: GC roster increment

[results/1a-gc-roster.json](results/1a-gc-roster.json) retains the first GC module
split's three candidate runs, including unsuccessful comparisons.
The roster generates hook borrows and both collectors' pruning from one inventory;
it also fixes full GC's omission of counted ordinary index-property rows.
The source digest identifies the measured worktree, and the reference is `96db92e23`.
This is an incremental measurement; the remaining 1A decomposition still needs its
final comparison.

An initial measurement-only run against the saved before run showed broad slowdowns,
including unchanged controls.
Its raw runner result did not enforce thresholds; the artifact separately records all
nine ratios above the 1.25x floor.
A fresh reference/candidate pair did not reproduce the large GC regression, but its
slot-allocation control crossed the unchanged 1.25x floor at 1.300x.
A subsequent candidate repeat passed all 48 controls against that fresh reference:
slot allocation was 1.010x, dispatch 0.959x, and full-first, steady full, and partial
collection at 80,000 slots were 1.020x, 1.016x, and 0.980x respectively.
No inlining or other performance tuning was applied between these runs.
These samples record the delta and host variability; they do not establish a speedup.

## Interpreter decomposition: field inventory increment

[results/1a-state-roster.json](results/1a-state-roster.json) retains four runs for
the shared field declaration and GC hook inventory, with every failed threshold.
Against freshly measured original `96db92e23`, several checkpoint controls exceeded
1.25x and repeated, while dispatch and the largest full/partial GC cases were near
parity.
A fresh parent `98946c1bd` comparison measured checkpoint controls at 0.987–1.063x,
but the largest partial-GC case spiked to 1.946x.
Its repeat measured that case at 1.002x; the smallest front-slide control failed at
1.275x and dispatch measured 1.120x.
No performance edits were made between runs.

No run passed every unchanged 1.25x threshold.
The parent comparison does not reproduce the broad checkpoint slowdown as an effect
of this increment, but these samples neither prove equivalence nor establish that
all failures are host noise.
The overall branch performance gate remains unresolved pending final decomposition
measurement.

## Interpreter decomposition: chunk visitation increment

[results/1a-chunk-roster.json](results/1a-chunk-roster.json) records a fresh
parent/candidate comparison for chunk-compaction policies generated from the field
inventory.
All 48 unchanged 1.25x thresholds passed against parent `cf31605bf`.
Dispatch measured 0.980x, slot allocation 1.022x, and full-first, steady full, and
partial collection at 80,000 slots measured 1.007x, 1.039x, and 0.989x respectively.
This is one incremental comparison, not statistical equivalence or final acceptance
of the whole branch's performance.

## Interpreter decomposition: slot visitation increment

[results/1a-slot-roster.json](results/1a-slot-roster.json) retains both measured runs
for the shared full/partial table walks against parent `9b899a9b0`.
The fresh pair measured the largest full-first, steady-full, and partial GC cases at
1.001x, 1.007x, and 0.970x, but four controls exceeded the unchanged 1.25x threshold.
The candidate repeat measured dispatch at 0.996x and those GC cases at 1.014x,
0.999x, and 0.990x; it failed the smallest tail-slide control at 1.268x and the
5,000-slot full-plus-partial control at 1.421x.
No performance edits occurred between runs, and neither run passed every threshold.
The results do not establish equivalence or prove that failures are host noise.
Final whole-branch performance acceptance remains pending.

## Interpreter decomposition: ephemeron increment

[results/1a-weak-roster.json](results/1a-weak-roster.json) retains both runs for
generated weak-table tracing and pruning against parent `47c900e93`.
The fresh pair measured dispatch at 0.998x and the largest full-first, steady-full,
and partial GC cases at 0.972x, 0.931x, and 1.025x.
The repeat measured those at 0.992x, 0.956x, 0.922x, and 1.008x respectively.
Both runs failed the 120,320-slot and 500,000-slot placeholder controls; repeat
ratios were 1.463x and 1.557x.
That fixture constructs a lazy slot arena without invoking the interpreter or GC
visitors, but this does not establish the cause of the changed timings.
The failures remain recorded, no performance tuning was applied, and final branch
acceptance remains pending.

## Full-mark owner filter (the nightly gc regression)

From 2026-10-01 the nightly check failed seven gc metrics at 1.26-1.31x the pin.
No collector code had changed.
The full mark calls `Hooks::visit_owner_slots` once per marked slot.
That call made 26 side-table probes and scanned every row of `accessors`, `private_values`
and `private_accessors`, and its cost grew with each table boot populates.
After `link_intrinsics` and a run of the `gc_bench` fixture, the pin `3a30ab1e9` holds 4
populated slot tables and 6 `accessors` rows.
`372e6adc08` holds 5 (`wrapper_data` is new) and 12.
A bisect of rebase-merged series tips put the slowdown in two steps on 2026-10-01.
About 7% came with the intrinsic-shape fixes between `77536c6327` and `89ffe0a147`,
which added accessor rows.
About 15% more came at `96b1148c7d`, which made `Array.prototype` and the wrapper
prototypes exotic.
A one-codegen-unit build keeps the ratio, so these metrics depend on how much the hook
does per slot, not on code placement alone.

The hook now walks the tables only for `Kind::Instance` slots, the only kind that keys
them.
It scans the pair-keyed tables only for an owner on a sorted list gathered once per
collection.
Three interleaved runs per side on a 32-core Linux x86_64 host, rustc 1.91.1, against
the rebuilt pin with today's fixtures:

| metric | pin | parent `372e6adc08` | candidate | candidate/pin |
|---|---|---|---|---|
| `gc_5000_full_steady_ms` | 0.675 | 0.865 | 0.456 | 0.675 |
| `gc_20000_full_steady_ms` | 2.460 | 3.331 | 1.704 | 0.693 |
| `gc_80000_full_steady_ms` | 11.08 | 14.00 | 7.594 | 0.686 |
| `gc_5000_sweep_ns_per_slot` | 20.33 | 26.50 | 13.98 | 0.687 |
| `gc_20000_sweep_ns_per_slot` | 19.66 | 26.05 | 12.32 | 0.627 |
| `gc_80000_sweep_ns_per_slot` | 22.76 | 27.30 | 13.86 | 0.609 |
| `gc_5000_full_first_ms` | 2.849 | 3.154 | 2.820 | 0.990 |
| `gc_80000_full_first_ms` | 45.08 | 49.63 | 45.35 | 1.006 |

The partial collector, the slide controls and the other four targets do not change.
`wake_lazy_ms` reads 1.27x the pin on both the parent and the candidate.
The wake fixture resumes and runs one crank without collecting, so this change cannot
move it, and it remains a separate regression.


## Completed F052 roster checkpoint

[results/1a-f052-roster.json](results/1a-f052-roster.json) measures clean commit
`7c3aea6b7` against a fresh same-host measurement of the original 1A baseline,
`96db92e2`.
The two revisions ran serially with identical fixtures and Rust 1.91.1 on macOS
arm64, with no concurrent task builds or tests.
All 48 measurements passed the unchanged 1.25x threshold.
Dispatch was 0.990x and slot allocation was 0.989x; the 80k-slot full-first,
full-steady, and partial collections were 1.027x, 1.011x, and 0.994x respectively.
The largest ratio was 1.210x for the 20k-slot gate measurement.
The report retains every median, ratio, and both revisions' provenance.
Earlier incremental reports and their failures remain available above.
This checkpoint covers the completed roster; it is not final performance
acceptance for the remaining 1A decomposition.

Validation at this checkpoint passed 1,043 VM/snapshot tests with store integrity
(18 ignored), including the four source locks, plus clippy and documentation
builds.
The architecture review remains unchanged; an independent scope audit found the
F052 production enumerations generated, while codec wiring and migration/test
ladders remain under F128 and F141.

## Helper extraction checkpoint

[results/1a-helper-extraction.json](results/1a-helper-extraction.json) records
clean commit `59b0cdb08` after the BigInt, Temporal, Date/locale, UTF-16, and
numeric helper moves.
Both runs compare against fresh serial measurements of `96db92e2` on the same
macOS arm64 host with Rust 1.91.1 and identical fixtures.
No task builds or tests ran concurrently with either benchmark.
The first run fails five slide checkpoint measurements at 1.290–1.311x the
reference; the repeat also fails slide measurements and a placeholder metric.
Dispatch in the first run is 0.994x the reference.
The complete raw medians, failures, provenance, and derived ratios from both
runs are retained, with the repeat under `repeat`.
This is an unresolved performance checkpoint, not acceptance of the helper
extraction or the full 1A decomposition.
The slide instrument times checkpointing after collection; its failed metrics
must not be described as timings of the compaction algorithm itself.

Validation for the measured code passed 1,243 engine tests and 116 SQLite tests,
including the source locks, plus clippy, formatting, and documentation builds
with no new warning headings.

Focused historical runs are retained under `diagnostics`, including each
revision's medians and printed per-round checkpoint observations.
They do not establish a clean commit boundary: in one `59b0cdb08` process the
8k front rounds shift from roughly 6.7–6.8 ms to 5.3 ms without changing the
binary, and the tail median is 5.261 ms against 5.195 ms at `7c3aea6b7`.
This variation prevents attributing the full-run failures to a particular
helper move from these samples alone.
It does not erase the two failed acceptance runs or replace the full benchmark
gate with the focused diagnostic.

## Regexp validation without program materialization (1A, F152)

[results/1a-regexp-validation.json](results/1a-regexp-validation.json) compares
`0721fea94` with the validation-seam working tree on macOS arm64 and Rust 1.91.1.
The standalone [driver](regexp_validation.rs) checks identical compiled programs,
metadata, errors, and raw totals for nine fixtures before timing either revision.
This fixture comparison covers 379,112 bytes of formatted results.
Separate oracle-free tests cover callback refusal, budget boundaries, named-group
reparsing, resource limits, and the absence of code/program materialization.
Validation retains the compiler's logical charges and storage admission policy.

Successful validation fixtures take 0.651–0.957 times the old compilation time
in the final observation.
Compilation controls range from 0.953 to 1.039 times their prior time; the
syntax-failure validation fixture is 0.995 times its prior time.
These are observed ratios, without a statistical significance claim for small deltas.
The [initial observation](results/1a-regexp-validation-initial.json) is retained,
including its 1.018 syntax-failure validation ratio.
The final run adds exact meter-source equality and checks candidate input hashes
before and after measurement; both runs used the same runtime source contents.

The [measurement script](measure_regexp_validation.py) builds both libraries with
optimization level 3 and overflow checks, then rotates the three execution modes
across eleven samples with five warmups per process.
It targets 30 ms per sample but caps repetitions at 10,000, so cheap fixtures
can have shorter samples.
Every sample and the actual iteration counts are retained in the artifacts.
Run it without concurrent builds or tests:

```sh
python3 rust/engine/benches/measure_regexp_validation.py \
  --baseline 0721fea94 \
  --output /tmp/regexp-validation.json
```

This measurement is scoped to F152 validation and does not replace the full 1A
performance gate or resolve the retained helper-extraction benchmark failures.
The subsequent Unicode identifier extraction is recorded below.

## Shared Unicode identifier leaf (1A, F152)

`ironhorse-unicode` now owns the XS identifier tables and classifiers in a
zero-dependency, `no_std` crate.
The lexer imports it directly; `ironhorse-regexp::unicode` preserves the existing
public path by re-exporting all four symbols.
The moved implementation is byte-for-byte identical apart from crate attributes.
An oracle-free test pins the pre-extraction verdicts across all 1,114,112 Unicode
code points, including surrogates and the trailing variation-selector range.
The engine CI package list includes the leaf so its tests run on every lane.

The regexp measurement runner builds each revision's own Unicode leaf when
present and still accepts baselines from before the extraction.
Its input guard now covers candidate leaf sources.
These standalone regexp measurements do not measure frontend identifier scanning
or replace the full 1A performance gate.

[results/1a-unicode-leaf.json](results/1a-unicode-leaf.json) compares the extraction
with `c250cf311` on macOS arm64 and Rust 1.91.1 using the same nine fixtures and
sampling protocol above.
The 379,112-byte program/metadata/error/raw-total comparison remains identical.
Compilation ratios range from 0.968 to 1.059; all raw samples are retained.
Validation is compared with **baseline compilation**, not baseline validation:
its ratios range from 0.637 to 1.006, with Unicode folding at 1.006 and syntax
failure at 1.002.
Those ratios include the already-committed validation seam's benefit and do not
isolate a validation-speed change caused by this extraction.
Small timing deltas carry no statistical significance claim.

The retained 1A measurements above predate the rebase onto `14278d1b2` and the
format-18/schema-29 native-name persistence change.
They remain historical observations of their recorded source hashes; they do
not establish performance acceptance for the combined branch.
The full 1A performance gate remains outstanding.

## Stable compiler node identities (1A, F148)

[results/1a-f148-node-identities.json](results/1a-f148-node-identities.json)
compares the parser-assigned node IDs and paged vector tables with `97b352c1e`,
after the rebase and format-19/schema-30 handler persistence work.
The unchanged compiler growth test passes on both revisions.
Its 19 elapsed-time ratios are 0.879–0.982, with identical computron receipts.
These are local observations, not a claim about every compiler workload.

The initial flat-vector implementation substantially increased memory for a class
following a large ordinary program: the 16,000-statement control rose from
9,846,784 to 18,169,856 bytes of peak RSS.
That observation is retained alongside the replacement's measurements.
The final tables allocate one optional page pointer per 64 node IDs and allocate
64 value slots only for occupied pages.
This preserves direct ID indexing without allocating every preceding class-table
entry when only a late class needs those tables.

The initial paged observation retained two small early-class timing regressions.
A separate fixed three-trial audit alternates baseline/candidate process order,
with no discarded trials or adjusted thresholds.
Across its six shapes/sizes, median elapsed ratios are 0.997–1.014 and peak-RSS
ratios are 1.001–1.013; output lengths, hashes and raw receipts match.
The artifact includes all 36 audit runs and the earlier observations, including the
sandboxed runs where the tests passed but the resource recorder could not read
macOS kernel counters.
Each timing is a median of five measured rounds after one warmup, and each RSS
measurement covers an isolated test process rather than a Cargo build.

Reproduce the ordinary controls with the unchanged `performance_bench` test.
For sparse controls, build `node_identity_bench` in release mode on both revisions,
then run its binary under `/usr/bin/time -l` with `IH_NODE_BENCH_SHAPE` set to
`early_class` or `late_class` and `IH_NODE_BENCH_N` set to 4000, 16000 or 64000.
The artifact records the exact commands and process ordering.
These compiler measurements do not replace the outstanding full 1A performance
comparison or close the retained general-control regressions.

## Regexp native module extraction (1A, F142)

[results/1a-regexp-module.json](results/1a-regexp-module.json) records the move of
50 interpreter methods into `interp/natives/regexp.rs`, compared with `c5e47934a`.
A Rust-token comparison verifies that executable method content is unchanged,
allowing only parent-scoped visibility and formatter-added trailing commas.
The generic `slot_from_number` helper remains in the parent.
The GC and allocation source locks include the new module; allocation mutations
also verify that moving a method cannot hide raw reservations or sized vectors.

The initial same-host comparison failed one of 48 general controls:
`placeholder_120320_ms` measured 1.767x against the unchanged 1.25x threshold.
The artifact retains that failure explicitly, including both measured reports.
A separate fixed three-trial audit alternates baseline/candidate process order,
retains all six reports, and compares their per-metric medians without discarding
trials or changing the threshold.
All 48 audit ratios are below 1.25x, ranging from 0.772x to 1.186x.
This audit does not erase the failed initial comparison or establish its cause.

Four added regexp execution controls cover native exec, overridden-exec
replacement, split/matchAll, and empty Unicode replacement.
Their elapsed ratios are 0.981x–1.044x; guest results and raw meter totals match.
Compilation, linking and boot precede each timed run, with one warmup and five
measured repetitions.
Run `regexp_execution_bench` explicitly in release mode to reproduce them.
The artifact records the general-control commands, source hashes and measurement
provenance as well.
This is evidence for the incremental extraction; full 1A performance acceptance
against the original decomposition baseline remains outstanding.

## Rejected Intl native module extraction (1A, F142)

[results/1a-intl-module.json](results/1a-intl-module.json) retains a rejected move
of 28 Intl helpers from `interp.rs` into `interp/natives/intl.rs` at `1a42faa4f`.
Its embedded `candidate_patch` reproduces the measured runtime and source-lock
changes; those changes were reverted after measurement.
All 9,144 Rust tokens matched after allowing scoped visibility and formatting.
The engine CI suite passed 1,477 tests, SQLite passed 116 tests, and the carried
source locks, strict VM Clippy and platform Math-vector check passed.

The initial 48-control comparison failed the unchanged 1.25x gate:
front sliding at 500 elements measured 1.535x, and placeholder allocation at
1,000,000 and 4,000,000 elements measured 2.445x and 3.016x.
A separate fixed three-trial audit alternated baseline/candidate order and
retained all six runs.
Its median comparisons also failed: front and tail sliding at 2,000 elements
measured 1.263x and 1.261x.
The artifact retains both comparisons without attributing a cause or selecting
further trials to obtain a pass.
This extraction is not accepted; full 1A decomposition and performance acceptance
remain outstanding.

## Stored Slot root roster (1A, F052/F128)

[results/1a-stored-slot-roster.json](results/1a-stored-slot-roster.json) records
replacing three hand-maintained root inventories with visitors generated from the
snapshot payload roster, compared with `666141107`.
`MachineImage`, `SmallState`, and `BoundsTables` share each primary field's
`slots` or `metadata` classification; extension-only payloads require `shared`.
The generated destructuring and independent nested row classifications remain
exhaustive, and the heap walk still excludes free records.
A marker test pins the historical witness order across all three visitors.

All 48 same-host general-control ratios passed the unchanged 1.25x threshold,
ranging from 0.808x to 1.135x.
Both reports and all ratios are retained; no repeat trials were selected.
The snapshot suite passed 547 tests and SQLite passed 116 tests.
After adversarial review added compile-time rejection of invalid policy shapes,
all 219 snapshot library tests and strict Clippy passed again.
The artifact includes the validation commands and compile-policy probe results.
This incremental comparison does not replace the outstanding full 1A performance
acceptance against the original decomposition baseline.

## Rejected Promise native module extraction (1A, F142)

[results/1a-promise-module.json](results/1a-promise-module.json) retains a rejected
move of 36 Promise helpers into `interp/natives/promise.rs` at `3aba01059`.
The embedded `candidate_patch` reproduces the runtime, source locks, and ignored
Promise benchmark; all those changes were reverted after measurement.
All 10,500 moved Rust tokens matched after allowing scoped visibility and formatting.
The engine CI suite passed 1,478 tests, SQLite passed 116 tests, and the source
locks, strict VM Clippy and platform Math-vector check passed.
The new ignored benchmark was compiled and run separately from that CI suite.

The initial 48-control comparison failed seven metrics at the unchanged 1.25x gate:
front/tail sliding at 500 elements measured 1.868x/1.408x, front/tail sliding at
2,000 elements measured 1.310x/1.357x, front sliding at 8,000 elements measured
1.309x, and placeholder allocation at 1,000,000/4,000,000 measured 1.873x/2.470x.
A fixed three-trial audit alternated baseline/candidate order and retained all six runs.
Its median comparisons ranged from 0.928x to 1.284x, failing tail sliding at 8,000.
Four Promise-specific controls ranged from 0.969x to 1.049x with identical results
and raw meter totals; they do not override the general-control failure.
An earlier baseline is retained but excluded because its process was still live
when validation started, so overlap cannot be ruled out.
The replacement serial baseline completed before runtime edits.
No further trials were selected, and these observations establish no cause.
This extraction is not accepted; full 1A work and performance acceptance remain outstanding.

## Rejected BigInt runtime module extraction (1A, F142)

[results/1a-bigint-module.json](results/1a-bigint-module.json) retains a rejected
move of 17 BigInt methods and the VM-dependent radix formatter into
`interp/natives/bigint.rs`, compared with `edbb73656`.
The embedded `candidate_patch` reproduces all six measured source files,
including the source-lock inputs and ignored BigInt benchmark.
All candidate runtime and test changes were reverted after measurement.
The 4,106 moved Rust tokens matched after allowing scoped visibility and formatting.
The engine CI suite passed 1,477 tests, SQLite passed 116 tests, and both sets of
46 source-lock tests, strict VM Clippy, and the platform Math-vector check passed.

The initial 48-control comparison failed the unchanged 1.25x gate:
placeholder allocation at 4,000,000 elements measured 1.793x.
A fixed three-trial audit alternated baseline/candidate order and retained all six runs.
Its median comparisons also failed: front sliding at 2,000 elements measured
1.303x, and front/tail sliding at 8,000 elements measured 1.317x/1.286x.
The four BigInt-specific controls ranged from 0.983x to 1.028x with identical
results and raw meter totals; these do not override the general-control failures.
No further trials were selected, and these observations establish no cause.
This extraction is not accepted; full 1A decomposition and performance acceptance
remain outstanding.

## Property subsystem extraction (1A, F142)

[results/1a-property-module.json](results/1a-property-module.json) records moving
169 methods from `interp.rs` into `interp/property.rs`, compared with `880ce8195`.
The module groups property keys, indexed storage, descriptors, accessors, proxy
traps and invariants, own-key ordering, and object integrity operations.
The three generic invocation/construction helpers stay in the parent.
All 38,462 moved Rust tokens matched after allowing scoped visibility and formatting.
Independent review also compared leading comments and attributes directly with
committed source, correcting attachments stranded by the initial move.

Both source aggregates include the new module, and the allocation audit explicitly
scans it for raw reservations in addition to the historical parent interval and
regexp module.
A mutation test rejects both raw capacity spellings in moved property code.
The corrected engine CI suite passed 1,478 tests, SQLite passed 116 tests, and
strict VM Clippy and the platform Math-vector check passed.
VM rustdoc built with 61 existing warnings.

All 48 general-control ratios passed the unchanged 1.25x gate on the first
comparison, ranging from 0.791x to 1.241x.
The four property-specific controls measured 1.033x for ordinary access, 1.058x
for indexed access, 1.007x for proxy forwarding, and 1.001x for descriptors.
Their results and raw meter totals agree across revisions.
Both reports and all ratios are retained; no repeat trials were selected.
This incremental comparison does not replace outstanding full 1A performance
acceptance against the original decomposition baseline.

## Rejected Array native module extraction (1A, F142)

[results/1a-array-module.json](results/1a-array-module.json) retains a rejected
move of 89 Array methods into `interp/natives/array.rs`, compared with `6735e6ca8`.
The embedded `candidate_patch` reproduces all six measured source files,
including source-lock inputs and the ignored Array benchmark.
All candidate runtime and test changes were reverted after measurement.
All 28,690 moved Rust tokens matched after allowing scoped visibility and formatting;
review independently verified leading comments and attributes against committed source.
The engine CI suite passed 1,479 tests, SQLite passed 116 tests, and all 48
post-move source-lock checks, strict VM Clippy, and the platform Math-vector check passed.

The initial 48-control comparison failed nine metrics at the unchanged 1.25x gate.
Front/tail sliding at 500 elements measured 2.004x/1.445x, at 2,000 elements
1.315x/1.349x, and at 8,000 elements 1.321x/1.293x.
GC enumeration at 20,000 elements measured 1.257x; placeholder allocation at
1,000,000 and 4,000,000 elements measured 2.341x and 3.210x.
A fixed three-trial audit alternated baseline/candidate order and retained all six runs.
Its median comparisons failed all six sliding controls: 1.274x/1.271x at 500,
1.311x/1.276x at 2,000, and 1.308x/1.303x at 8,000 elements.
The five Array-specific controls ranged from 1.005x to 1.064x with identical
post-drain results and raw meter totals; these do not override the general failures.
No further trials were selected, and these observations establish no cause.
This extraction is not accepted; full 1A decomposition and performance acceptance
remain outstanding.

## Array checkpoint code-generation diagnostic (1A)

[results/1a-array-checkpoint-codegen.json](results/1a-array-checkpoint-codegen.json)
compares the retained baseline and rejected Array-candidate benchmark binaries.
The sliding fixture times `checkpoint_to_store` after GC; guest execution and
collection occur before its timer starts.
The two checkpoint disassemblies contain 1,332 instructions at identical
addresses, with identical mnemonic sequences.
Their 43 differing rows concern calls and data-address operands or annotations.
The artifact retains both disassemblies, binary hashes, and every differing row.

This comparison covers one function, not its callees, linked data, heap state,
or processor behavior, and does not establish a cause for the timing failures.
No additional timing trials were run and no acceptance decision changed.
The rejected Array patch and all failed observations remain in the earlier record.

## Same-source archive/workspace control (1A)

[results/1a-archive-control.json](results/1a-archive-control.json) records a fixed
three-trial comparison of the archived `6735e6ca8` baseline and the current
workspace, whose subsequent commits changed only evidence files.
The input inventory verifies 2,630 identical baseline-tracked engine files,
including the runner, benchmark support, and non-Rust assets.
Only the benchmark README differs among files tracked at the baseline commit.
Generated artifacts and later evidence files are outside that inventory.

All six runs are retained in archive/workspace, workspace/archive,
archive/workspace order.
All 48 aggregate median ratios passed 1.25x, ranging from 0.935x to 1.176x.
The four benchmark executable hashes differ across build contexts; the record
includes their paths/hashes and a post-run tool/environment snapshot.
This does not establish complete build-context identity or explain that difference.
A passing same-source control does not establish the cause of earlier Array
failures or rule out environmental effects.
The Array extraction remains rejected, and no prior timing record or acceptance
threshold changed.

## Rejected buffer native extraction (1A)

[results/1a-buffer-module.json](results/1a-buffer-module.json) retains the
39-method buffer, typed-array, DataView, and Atomics extraction and its measurements.
The candidate reduced the parent from 40,286 to 38,299 lines.
Independent review verified the moved methods, comments, attributes, and source-lock
coverage; 1,479 engine tests and 116 SQLite tests passed.
Strict VM library Clippy and the math check passed; rustdoc retained 61 warnings.

All five targeted execution controls passed, with matching guest results and raw
meter totals and timing ratios from 0.949x to 1.090x.
Four of the 48 general comparisons exceeded the unchanged 1.25x gate:
the 500-row front-garbage slide was 1.302x, and the 120,320-, 1,000,000-, and
4,000,000-byte placeholder controls were 1.676x, 1.719x, and 2.403x.
No additional timing trials were run.
The candidate runtime, source-lock, and benchmark changes were reverted.
The record preserves their complete patch, source hashes, reports, and validation
results; this extraction is not accepted.

## Native dispatch extraction (1A)

[results/1a-native-dispatch.json](results/1a-native-dispatch.json) records the
two central native dispatchers moving to `interp/natives/dispatch.rs` from
`0db0d5ff9`, reducing the parent from 40,286 to 33,939 lines.
Independent review verified unchanged method bodies, comments, and attributes,
including the no-inline attribute; the heavy-frame wrappers and iterator-setter
shortcut remain in the parent.
A wrapper comment no longer describes the moved body as being below it.

All 48 general comparisons passed the unchanged 1.25x gate, with ratios from
0.529x to 1.160x.
All eight existing property and regexp controls passed, with matching guest
results and raw meter totals and ratios from 0.950x to 1.035x.
These are measured comparisons, not a claim of an underlying speedup.
Source-lock checks passed before and after the move (47 and 48 tests), including
the new dispatch-module allocation mutation test.
Full engine CI passed 1,490 tests, SQLite passed 116, and strict VM library Clippy
and the math check passed; rustdoc retained 61 warnings.
This accepts the incremental extraction, not full 1A performance against the
original decomposition baseline.

## Persistence conversion and admission extraction (1A)

[results/1a-persist-module.json](results/1a-persist-module.json) records 73 methods
moving from `3f74f5c34` to `interp/persist.rs`, reducing the parent from 33,939 to
31,072 lines.
The module contains VM image conversion, restore repair, persistence admission,
and checkpoint state; live linking stays in the parent.
Public signatures and DTO paths are preserved, and the existing roster-generated
walks in `persistence.rs` remain the source of field enumeration.

The initial comparison failed three controls: the 500-row front-garbage slide
was 1.782x and the 1,000,000- and 4,000,000-byte placeholders were 1.974x and 1.847x.
Those observations remain in the record.
A fixed three-trial alternating audit retained all six runs and passed all 48
aggregate comparisons at the unchanged 1.25x gate, ranging from 0.790x to 1.216x.
The audit does not establish a cause for the initial failures.

VM and snapshot source locks passed before and after the move; their normal and
mutation readers now follow the moved methods without changing their assertions.
Independent review verified all method bodies, comments, attributes, and coverage.
Full engine CI passed 1,490 tests, SQLite passed 116, and strict VM library Clippy
and the math check passed; rustdoc retained 61 warnings.
This accepts the incremental extraction; full 1A performance acceptance remains
outstanding.

## Rejected live-linking extraction (1A)

[results/1a-link-module.json](results/1a-link-module.json) preserves the 12-method
`interp/link.rs` candidate from `06ce40f82`, including its complete patch.
It reduced the parent from 31,072 to 29,690 lines and preserved public signatures,
intrinsic installation order, and source-lock coverage under independent review.

All three targeted linking controls passed, ranging from 0.912x to 0.974x with
matching results and raw meter totals.
Eight initial general comparisons exceeded the unchanged 1.25x gate.
A fixed three-trial alternating audit retained all six runs and still failed the
120,320-byte placeholder control at 1.755x.
Both sets of measurements remain recorded; no further trials were run.

Source locks, 1,490 engine tests, 116 SQLite tests, strict VM library Clippy, and
the math check passed; rustdoc retained 61 warnings.
The runtime, source-lock, and benchmark candidate changes were reverted.
This extraction is rejected.

## Rejected native-identity extraction (1A)

[results/1a-native-ids.json](results/1a-native-ids.json) preserves a candidate
that moved `MathId`, `NativeMethod`, `Native`, and `impl Native` into
`interp/natives/ids.rs`, starting from `ddbf4960e`.
It reduced the parent from 31,073 to 29,817 lines while preserving public import
paths, variants, derives, intrinsic order, and method bodies under independent review.
The GC type-graph and allocation inventories followed the moved definitions.

Five sliding-checkpoint controls failed the unchanged 1.25x gate, ranging from
1.259x to 1.302x.
The initial before/after reports and complete candidate patch remain in the artifact.
No additional timing trials were run; the observations do not establish their cause.
All runtime and source-lock candidate changes were reverted.

Source locks passed before and after the move.
Full engine CI passed 1,490 tests, SQLite passed 116, and strict VM library Clippy
and the math check passed; VM rustdoc retained 61 warnings.
This extraction is rejected, and full 1A performance acceptance remains outstanding.

## Full 1A branch comparison at e98acdec8

[results/1a-current-full-goal.json](results/1a-current-full-goal.json) records a
same-host comparison of the clean `e98acdec8` tree against the original
`96db92e23` decomposition baseline.
The runner rebuilt and remeasured the reference with the current common fixtures
and toolchain; all 48 metric names and required provenance fields agree.

Five controls exceed the unchanged 1.25x gate: front-garbage slides at 500, 2,000,
and 8,000 rows (1.264x, 1.527x, and 1.304x), the 5,000-row GC enumeration
(1.307x), and lazy wake-up (1.282x).
The complete reference and candidate measurements and runner output are retained.
No follow-up timing trials were run for this comparison.

This measures the whole branch, including intervening base and persistence changes.
It does not establish which change caused a difference.
Incremental extraction results do not supersede this failed full-branch gate;
full 1A performance acceptance remains outstanding.

The subsequent [geometry analysis](results/1a-full-goal-compaction-geometry.json)
extracts all 72 compaction rows from that retained run, without new timing trials.
Each shape is stable across its six rounds.
For front garbage, the reference retains 1, 3, and 9 extents; the candidate retains
2, 5, and 17, while writing fewer slot pages.
Commit `45717727e` changed GC from whole-arena sliding to extent-local compaction,
which retains reusable interior holes and keeps crossing live blocks fixed.
Collection occurs before the fixture starts its checkpoint timer.
The timed checkpoints therefore receive different heap geometry despite identical
fixture source; row counts alone do not measure encoded bytes or total work.
This identifies a comparison difference, not the cause or size of the regression.
The failed gate and the extent-local policy's retained machinery remain in force.

[Checkpoint phase diagnostics](results/1a-checkpoint-phase-profile.json) retain a
single instrumented run of `47ea1856b`, including the patch and complete output.
For 8,000 front-garbage rows, component medians were 2.770 ms for the session ledger
and reseal, 2.940 ms for the store commit, and 0.009 ms for manifest construction,
page-edge summaries, and dirty slot/chunk encoding and copying.
These localize current checkpoint cost; they do not compare revisions or explain
the regression, and instrumentation perturbs the executable.
The backend's independent admission and authentication remain required.
The diagnostic's outer fixture timings include logging and are not acceptance data.

The same artifact retains one subsequent scratch-only run with whole-arena
compaction, keeping the checkpoint instrumentation unchanged.
For 8,000 tail-garbage rows, dirty chunk bytes rise from 31,676 to 555,960;
for front garbage they fall from 589,824 to 555,960.
This exposes the policy's different write costs for the two layouts.
The ordered pair does not isolate code layout or run-to-run variation and does not
attribute the original-baseline timing regression.
Neither diagnostic patch was applied to production, and no further trials were run.

## Rejected JSON native extraction

[results/1a-json-module.json](results/1a-json-module.json) retains the complete
candidate patch, source hashes, validation, and serial measurements from `d3cb59ec2`.
The candidate moved 27 methods and three transient types into `interp/natives/json.rs`,
reducing the parent from 31,066 to 29,649 lines.
Both source inventories and the explicit allocation-capacity scan followed the move;
a mutation test exercised both raw capacity spellings in the child.

All four direct JSON controls passed, with identical results and raw charges.
The runner's fresh same-host reference comparison failed six of 48 controls at the
unchanged 1.25x gate, with a maximum of 1.340x.
The earlier standalone baseline is retained as context; gate ratios use the runner's
remeasured reference, not that earlier report.
No follow-up trials were run, and these measurements do not establish their cause.
All six candidate runtime/test files were restored or removed.

Full engine CI passed 1,491 tests, SQLite passed 116, and strict VM Clippy and the
math check passed; VM rustdoc retained 61 warnings.
The candidate and measurement fixture underwent independent adversarial review.
The extraction is rejected; full 1A performance acceptance remains outstanding.

## JSON codegen-unit diagnostic

[results/1a-json-codegen-unit-diagnostic.json](results/1a-json-codegen-unit-diagnostic.json)
records the rejected JSON move in two scratch archives with the same VM-only
`codegen-units = 1` release override.
The compiler invocations confirm the flag, and all builds finished before the
saved binaries ran in the fixed before/after/after/before order.

All 48 aggregate extraction ratios pass 1.25x, ranging from 0.781x to 1.028x.
The four direct JSON controls range from 0.993x to 1.005x with identical results
and raw charges, including parity with the previous default-profile experiment.
This supports sensitivity to code-generation configuration, not a unique cause.

The unsplit one-CGU baseline is also slower on four controls than the earlier
default-profile reference, including the largest placeholder case at 1.739x.
That historical contrast is not a newly paired control, but prevents treating a
higher baseline as a demonstrated fix.
Peak build memory is unavailable because macOS denied the timing wrapper's system
query after a successful build; the completed binaries were reused.
Both production workspace profiles remain unchanged.
The JSON extraction and full-branch performance gate remain unaccepted.

## Paired JSON layout and codegen matrix

[results/1a-json-codegen-matrix.json](results/1a-json-codegen-matrix.json) compares
default and one-CGU profiles with both the original and extracted JSON layouts.
The eight runs follow a fixed mirrored order, with all builds completed first.
The one-CGU cells reuse the exact binaries from the preceding diagnostic.

The default extraction fails three controls, with a maximum of 1.422x.
The one-CGU extraction fails GC enumeration at 1.304x; combining the profile and
extraction against the default original fails that control at 1.309x.
All direct JSON results and raw charges match across cells.
The contemporaneous one-CGU original versus default original stays within 1.25x,
so the earlier historical placeholder slowdown is not reproduced here.

The same one-CGU binary pair passed the earlier diagnostic and fails here.
These finite measurements do not establish a stable compiler-only cause or justify
a production profile change; every sample and failed comparison remains recorded.
No additional runs were selected, and the existing rejections remain in force.

## Consecutive prototype-holder root emissions

[results/1a-root-emission.json](results/1a-root-emission.json) records a small
optimization to the generated root walk: consecutive methods on the same prototype
emit their holder once, while every method and every revisited holder still emits.
The public root vector remains sorted and deduplicated, without a retained cache.
An oracle-free regression covers null, repeated, revisited, and overlapping roots.

The focused control improves from 47.084 ms to 38.884 ms per 5,000 walks (17.4%),
with all 729 root identities identical and unchanged meter values.
Full engine tests pass (1,491 passed, 27 ignored), as do SQLite tests (116 passed,
3 ignored), source locks, strict VM library Clippy, and the math control.
VM documentation builds with its existing warnings.

The actual repository gate against pinned `51b99651` fails three controls:
GC query at 5,000 objects is 1.300x, root-page enumeration at 20,000 is 1.412x,
and lazy wake is 1.378x.
The earlier local predecessor comparison and all failed measurements are retained.
A fixed before/after/after/before diagnostic using saved binaries measures those
three local ratios at 1.042x, 0.871x, and 1.059x, respectively.
All 42 controls in that bounded diagnostic range below 1.107x.
The saved lazy-wake binaries have identical hashes, so their local timing delta
comes from repeated execution of the same executable.
These results support retaining the incremental optimization, but do not clear the
failed whole-branch pinned gate or establish a cause for its remaining failures.

## JSON extraction reconsidered

[results/1a-json-reconsidered.json](results/1a-json-reconsidered.json) records the
JSON module move on `858ed1593`, preserving the earlier rejection record above.
The 27 methods and three private helper types match the earlier candidate exactly;
only `call_json` needs parent-scoped visibility.
GC and allocation source locks include the child module, including the explicit
capacity scan and mutation checks.
Fresh validation passes 1,492 engine tests and 116 SQLite tests, plus source locks,
strict VM library Clippy, documentation builds, and the math control.

All 48 controls pass the unchanged pinned-baseline gate, with a maximum of 1.112x.
Archive preparation overlapped its final portion, which qualifies timing isolation.
The initial direct parse control was 1.418x slower, with matching results and charges.
A bounded, fixed before/after/after/before check after all builds and archive work
finished measures the four direct controls from 0.991x to 1.003x.
The complete results and raw charges agree across both revisions and every run.
The initial slowdown remains recorded; the paired check does not reproduce it.
The extraction is retained on this fresh evidence, without revising the historical
review or the prior experiment's measurements.

## Live-linking extraction reconsidered

[results/1a-link-reconsidered.json](results/1a-link-reconsidered.json) records the
12-method move into `interp/link.rs` on `cf2fa0340`.
Public entry points retain their signatures, and method bodies, attributes, and
comments are preserved apart from formatting and necessary internal visibility.
GC and allocation source locks include the child module.

Fresh validation passes 1,492 engine tests and 116 SQLite tests, plus source locks,
strict VM library Clippy, documentation builds, and the math control.
All 48 controls pass the unchanged pinned-baseline gate, with a maximum of 1.190x.
Direct full linking changes by +5.0%, growing relinking by +1.0%, and template
relinking by -5.2%, with identical results and raw charges.
The before aggregate measurements and source-lock results come from the immediately
preceding JSON candidate with the same runtime source and lock inputs as this base.
The old rejection and its measurements remain intact; this fresh evidence supports
retaining the extraction.

## Array subsystem extraction reconsidered

[results/1a-array-reconsidered.json](results/1a-array-reconsidered.json) records
89 methods moved into `interp/natives/array.rs` on `8c88bf1e2`.
Construction, async construction, iteration, and array algorithms now share that
implementation home; 57 methods retain parent-scoped caller access and the remaining
helpers stay private.
Two stale or misattached documentation blocks were removed.
GC and allocation source locks include the child, with explicit capacity coverage
and a mutation check.

Fresh validation passes 1,493 engine tests and 116 SQLite tests, plus source locks,
strict VM library Clippy, documentation builds, and the math control.
The five direct controls range from 0.984x to 1.026x, with identical results and
raw charges.
The unchanged pinned-baseline gate fails five controls: four checkpoint-slide cases
and the smallest placeholder-allocation case, with a maximum ratio of 1.478x.

A fixed before/after/after/before diagnostic using saved binaries does not reproduce
the slide slowdowns; all six local slide ratios range from 0.805x to 0.878x.
It does show placeholder ratios of 1.523x and 1.417x at the two smallest sizes.
Every observation and the earlier rejection remain recorded.
The decomposition is retained as incremental code work, but these measurements do
not clear the failed pinned gate or establish a cause for its remaining failures.

## Buffer and view subsystem extraction reconsidered

[results/1a-buffer-reconsidered.json](results/1a-buffer-reconsidered.json) records
41 methods moved into `interp/natives/buffer.rs` on `dbd480aec`, covering ArrayBuffer,
typed arrays, DataView, Atomics, and their element-conversion helpers.
Thirty-three methods retain parent-scoped caller access; the other helpers stay
private.
Comments now describe the existing BigInt paths, little-endian storage, and
unsupported/refused outcomes, including `isLockFree`'s false result.
Executable method bodies are unchanged.

Fresh validation passes 1,494 engine tests and 116 SQLite tests, plus 51 VM source
locks, seven snapshot locks, strict VM library Clippy, docs, and the math control.
All 48 controls pass the unchanged pinned-baseline gate, with a maximum of 1.230x.
The five direct controls range from 0.998x to 1.028x, with identical results and
raw charges.
Before aggregate measurements reuse the preceding Array candidate; its failed gate
and paired diagnostic remain recorded without revision.

## Promise lifecycle extraction reconsidered

[results/1a-promise-reconsidered.json](results/1a-promise-reconsidered.json) records
36 methods moved into `interp/natives/promise.rs` on `034d922e3`, covering promise
capabilities, settlement, thenable adoption, reactions, and combinators.
Fourteen methods retain parent-scoped caller access; the other helpers stay private.
Settlement documentation now describes the intrinsic `.then` fast path and
asynchronous adoption accurately.
Executable method bodies are unchanged.

Fresh validation passes 1,495 engine tests and 116 SQLite tests, plus 52 VM source
locks, seven snapshot locks, strict VM library Clippy, docs, and the math control.
All 48 controls pass the unchanged pinned-baseline gate.
The four direct controls range from 0.998x to 1.028x, with identical results and
raw charges.
Before aggregate measurements reuse the preceding Buffer candidate; before source
locks were freshly rerun.
The earlier rejected experiment remains intact.

## Calendar and locale subsystem extraction

[results/1a-calendar-reconsidered.json](results/1a-calendar-reconsidered.json) records
28 Intl, 23 Temporal, and one Date method moved into their respective native modules
on `376dd356f`.
Executable bodies are unchanged, and the `StringListFromIterable` comment now sits
on the function it describes.
GC and allocation locks include all three modules, with explicit capacity coverage
and mutation checks.

Fresh validation passes 1,498 engine tests and 116 SQLite tests, plus 55 VM source
locks, seven snapshot locks, strict VM library Clippy, docs, and the math control.
The initial four direct controls increase by 18–46%.
One fixed before/after/after/before comparison using saved binaries produces ratios
from 1.003x to 1.063x; every run retains identical results and raw charges.
All observations are retained.
The unchanged pinned-baseline gate fails the smallest placeholder-allocation control
at 1.339x; that failure remains open while the decomposition is retained incrementally.
Before aggregate measurements reuse the preceding Promise candidate; before source
locks were freshly rerun, and the older Intl experiment remains intact.

## Collection and iterator subsystem extraction

[results/1a-collection-reconsidered.json](results/1a-collection-reconsidered.json) records
45 methods moved into `interp/natives/collection.rs` on `e219790ef`, covering
collection construction, Set algebra, grouping, and iterator protocols.
Nineteen methods retain parent-scoped caller access; method bodies are unchanged.
The string iterator comment now describes its existing UTF-16BE surrogate handling.
GC and allocation locks include the child, explicit capacity coverage, and mutation
checks.

Fresh validation passes 1,499 engine tests and 116 SQLite tests, plus 56 VM source
locks, seven snapshot locks, strict VM library Clippy, docs, and the math control.
Initial direct ratios range from 1.039x to 2.050x.
One fixed before/after/after/before diagnostic using saved binaries produces ratios
from 0.904x to 1.004x, with identical results and raw charges across every run.
The unchanged pinned-baseline gate fails one checkpoint-slide control at 1.278x.
All observations remain recorded, and that failure remains open while the extraction
is retained incrementally.
Before aggregate measurements and source locks reuse the preceding Calendar candidate;
all recorded source hashes were checked for equality before the move.

## Final scalar builtin extraction and documentation audit

[results/1a-scalar-reconsidered.json](results/1a-scalar-reconsidered.json) records
38 methods moved on `740766508`: ten String, six Number/Math, nineteen BigInt, one
Reflect, and two explicit-resource methods.
Executable bodies are unchanged.
Stale support claims in native identities, callback dispatch, typed-array, Reflect,
and resource-management documentation now describe the implemented behavior.
The final source review found the F142 subsystem decomposition complete; F054's
later behavioral seams remain outside this scope.

GC and allocation inventories include all five modules.
The initial capacity check accidentally included BigInt representation routines
that lay outside its former parent interval.
The corrected check selects the two previously covered coercions, retains the whole
module in other source audits, and mutation-tests both allocation spellings in each
actual method after verifying a clean pass.
The failed attempt and its independently reviewed correction are retained.

Fresh validation passes 1,504 engine tests and 116 SQLite tests, plus 61 VM source
locks, seven snapshot locks, strict VM library Clippy, docs, and the math control.
All 48 controls pass the unchanged pinned-baseline gate.
Initial direct ratios range from 1.202x to 2.267x.
One fixed before/after/after/before diagnostic using saved binaries produces ratios
from 1.006x to 1.118x; results and raw charges match across every run.
Before aggregate measurements and source locks reuse the preceding Collection
candidate after source-hash equality checks.
Earlier failures and rejected experiments remain unchanged.

## Further interpreter and property factoring

[`results/1a-final-factoring.json`](results/1a-final-factoring.json) records the
subsequent three-commit decomposition of property algorithms, interpreter
execution helpers, and shared declarations.
The parent files shrink from 12,162 to 2,739 lines and from 6,690 to 1,794 lines,
respectively.
All 1,508 engine tests and 116 SQLite tests pass, together with strict VM library
Clippy and formatting; VM documentation builds with warnings.

The pinned check passes 47 of 48 controls.
`placeholder_500000_ms` measures 0.042834 ms versus 0.029542 ms (1.450x), exceeding
the unchanged 1.25x threshold.
Its arena implementation and fixture are byte-identical to pre-factoring
`0bf180e98`.
One fixed before/after/after/before comparison against that predecessor measures
0.943x for this control and 1.028–1.153x for the other three allocation sizes.
The diagnostic helps assess the isolated timing flag; it does not replace the
failed pinned check or justify changing its threshold.
The record retains both observations, binary hashes, measured-source hashes,
and the candidate working-tree source hashes.

## Dispatch opcode factoring (1A)

Three reviewed increments reduce `interp/dispatch.rs` from 5,693 to 3,664 lines.
Twenty-four opcode handlers now live in seven children of 133–464 lines.
The loop retains decoding, instruction advancement, control-transfer ownership,
catch-landing metering, calls, and suspension.
The short `TO_NUMERIC` and increment/decrement arms remain in the loop.
Oracle-free tests pin fourteen pre-extraction meter receipts and a getter unwind
across crank bytecode buffers; source locks require every extracted handler to use
`dispatch_result!` with the owning loop's routing arguments.

[results/1a-dispatch-factoring.json](results/1a-dispatch-factoring.json) retains the
incremental measurements and the final source hashes.
The initial all-handler candidate passed 46/48 pinned controls, failing a slide
control at 1.253x and a placeholder control at 1.812x.
The revised candidate passes 47/48, with `gc_20000_enum_ms` at 1.273x
(28 versus 22 microseconds).
The fixed short-workload comparison retains substantial slowdowns and variation
between the two runs of each candidate; restoring the hot arms did not establish
a causal performance improvement.
A separate fixed ABBA diagnostic with 20,000 iterations measures 1.005–1.016x,
with identical results and raw charges and all warmup/measured samples retained.
That longer workload changes pressure and cadence and does not disprove the short
observations or replace the pinned failure.
No original fixture, baseline, threshold, or release profile was changed.

## 2F: bounded slices and shared catch scopes

[results/2f-slices-catches.json](results/2f-slices-catches.json) retains the first
2F performance increments, including their original logs and earlier variants.
The comparison starts at `a65686fda`, after the independent F171 property fix.
It covers F044's remaining `slice`/`substring` copies and F120's catch-entry map
cloning; it does not claim completion of the other 2F findings.

For 1,000 one-unit results from a 1,048,576-unit receiver, `slice` changes from
335.797 ms to 0.640 ms and `substring` from 335.092 ms to 0.604 ms.
Receiver construction and relinking are outside the timer.
All three receiver sizes retain identical raw charges and dispatch counts.
Oracle-free tests additionally pin zero whole-receiver decodes, UTF-16 boundaries,
coercion order, bounded lazy extent reads, and heap refusal before payload access.

Catch-entry measurements with 2–400 locals improve by approximately 16–25%, with
identical per-fixture charges and dispatch counts.
`CATCH` shares the name map; binding changes copy on write, and `UNWIND` still prunes
names in proportion to map size, so complete try loops are not claimed constant-time.
A new carried cost remains: saving a frame with `mem::take` allocates an empty `Rc`.
Clearing a uniquely owned map retains its reusable capacity.
A fixed before/after/after/before run of the existing eight classification controls
measures ratios from 0.781x to 1.244x, including the 24.4% populated plain-call slowdown.
Every ratio is below the unchanged 1.25x threshold; these results do not support an
unqualified speedup claim.
The initial classification run overlapped compilation and is retained but excluded
from those fixed-order ratios.

Before the performance edits, all 48 general controls pass against a fresh same-host
measurement of `b2b78ad0`, the revision in `linux-reference-controls.json`.
This avoids comparing macOS absolute times directly with the historical Linux host.
That report establishes the starting state only; final combined-branch controls
remain required.
The full VM suite, strict all-target VM Clippy, and 20 saved-activation snapshot tests
pass for these increments.
The local VM test run disables debug symbols to fit disk capacity while retaining
debug assertions.
The historical architecture review and its status lines remain unchanged.

## 2F: final performance and error-surface follow-up

[results/2f-final.json](results/2f-final.json) records the combined branch at
`9bf005e38`, including failed controls and the follow-up investigation.
These measurements precede the rebase onto `b127466ca`, which adds reclamation,
frame admission, and key-space changes from other workstreams.
They retain their recorded revision provenance and do not measure the rebased tree.
The code addresses F044, F029, F093, F099, F119, F120, F162, F169, and F171.
The architecture review remains a historical re-verification record and is unchanged.

F119 removes the derived classification index and its refinement guards.
Dispatch reads the authoritative side tables in the same precedence order, including
restored objects with overlapping roles.
Those tables now use the existing `Tracked<HashMap<...>>` wrapper with the same
snapshot-section masks.
GC key retention still marks only actual removals and records removals before unwind.
Other mutable map access conservatively marks its sections, including a failed remove.
A fixed before/after/after/before comparison against `4ca30586a` measures 0.7–16.4%
slowdowns across eight property/call controls, with identical charges and dispatches.
Every focused ratio remains below 1.25x; the simplification is not a speedup claim.

The final general run measures all 48 controls against a fresh same-host build of
`b2b78ad0`, the revision pinned by `linux-reference-controls.json`.
It passes 44 and fails four compaction/checkpoint controls at 1.38–1.67x.
The threshold is unchanged and this report is not a passing general gate.
A subsequent fixed before/after/after/before investigation compares all six
compaction shapes with `a65686fda`, before this work unit's performance changes.
The final branch measures 0.83–0.99x that revision, finding no new compaction regression
from this work, while the difference from the older pinned reference remains visible.
The artifact retains every run and the failed comparison rather than replacing it.

The final serial slice repeat takes about 0.605 ms (`slice`) and 0.602 ms (`substring`)
for 1,000 one-unit results from a 1,048,576-unit receiver.
All three receiver lengths have identical charges and dispatches.
Compared with the historical before samples, final try loops with 50–400 locals improve
16–20%; the two-local loop is 5.3% slower.
These final/historical samples are not an ABBA pair.
The first final-repeat invocation accidentally ran its two timing tests concurrently;
its log is retained but excluded, and the recorded final repeat uses `--test-threads=1`.

Host diagnostics now read live error data properties without running guest coercion.
Accessors, proxies, and object-valued name/message fields use explicit placeholders.
Guest `String(error)` remains observable.
Construction metadata and stack frames remain serialized for snapshot compatibility;
new native diagnostics use the existing unmetered message-allocation path.
The shared catch maps retain the previously documented copy-on-write and empty-`Rc` costs.

Validation passes 762 VM tests and 559 snapshot tests (15 and 18 timing tests ignored),
strict all-target VM Clippy, and strict snapshot-library Clippy.
A broader snapshot all-target Clippy attempt reports the pre-existing
`manual_is_multiple_of` warning in `tests/gc_machine.rs` under rustc 1.91.1.
Local tests omit debug symbols for disk capacity while retaining debug assertions.
XS was unavailable locally; the oracle-test follow-up pins both diagnostic texts
explicitly and still requires the oracle CI lane.
