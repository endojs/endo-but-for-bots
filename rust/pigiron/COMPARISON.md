# IronHorse and PigIron

The [four native trials](../engine-trials/README.md) give the current recommendation and
paired measurements.
The [original decision analysis](ENGINE-DECISION.md) records the prior hypothesis.

IronHorse has the broader demonstrated JavaScript surface and an exercised Thixotrope deployment.
PigIron has stronger evidence for selective reads of durable state and for publishing guest state
and outbound records together under explicit consumer control.
PigIron can wake and read one value from a million-entry Map without reconstructing the collection,
but profile 69 still retains unreachable ordinary objects, cycles and backing pages.
That retention is the main architectural gap for long-lived vats.
The historical runs below measure different workloads.
The [paired SQLite trial](../engine-trials/sqlite-performance.md) compares matched workloads.

## Revisions and evidence

| Evidence | Revision and scope |
| --- | --- |
| PigIron implementation and source counts | `b59a1562103ac9e500f79684ed2578998c47b6db`, December 6, 2026. Native profile 69 adds logical collection and consumer-submitted finalizers on memory and SQLite layout 6. See the [roadmap](ROADMAP.md). |
| IronHorse implementation and source counts | `017ebfbe424fdb575b5e151d6496b8ef79774171`, December 4, 2026, `claude/hardener-index-keys` in the [sibling checkout](../../../endo-hardener-index-keys/rust/engine/). It carries meter-10 and the SES typed-array changes. The PigIron checkout carries the earlier IronHorse tree at `663c9f6e068f` with meter-9. The sibling `bots/llm` ref at `0e99e04648cd` also carries the meter-10 work through a distinct history. |
| IronHorse in Thixotrope | The [November worker workload](../../../endo-host/.worktrees/thix-session-object/packages/thixotrope-harness/designs/ironhorse-performance.md) pins binary SHA-256 `367e78ad1db3c096ff0d9d35c1cb3d1539ed14d8016471c296d9c2f8ceca2e25`. The [integration ledger](../../../endo-host/.worktrees/thix-session-object/packages/thixotrope-harness/CORE-CHANGES.md) identifies the engine, worker and host patches. The [December research summary](../../../endo-host/.worktrees/tokyo-nix/ops/supervisor-pm/research/2026-12-02-ironhorse-commits-and-costs.md) is an untracked local note about harness revision `7b36c9d31f`. |
| Full Test262 runs | PigIron profile 68 at `97c2309f4` and IronHorse `61cd656cb8d9`. See the distinct run identities and results below. |

The comparisons use committed sources and existing run records.
The December source snapshots, the November deployed worker and the October IronHorse sweep
each have their own provenance.
Links under `../engine/` use the IronHorse tree carried by this checkout.
Links into `endo-hardener-index-keys` and `endo-host` require the sibling checkouts named above.

## Architecture

| Area | IronHorse | PigIron |
| --- | --- | --- |
| Compiler and execution | XS-derived bytecode and symbol linking, with separate compiler, VM and runtime adapter crates. `SourceCompiler` supplies dynamic compilation under the crank budget. Static modules and multiple compartments share one machine, with persistence admission rules for modules and execution state. [Architecture](../engine/ARCHITECTURE.md) | Strict Script compiler and a versioned, verified portable artifact. The trusted caller installs the artifact. The VM resolves the delivery's source against the compartment grant, then executes its bytecode through a store group. Modules, dynamic compilation of new source and machine-code generation are deferred. [Scope](README.md#release-scope-and-consumer-control) · [Delivery entry points](src/vm.rs) · [Program wire format](spec/registries/script-wire.md) |
| Heap and cold access | The interpreter owns index-addressed slots, chunks and native side tables. Paged storage can restore arena pages and extents on demand. Lazy open still restores the names, free-list metadata and native side tables, including the collections section. [Lazy restore](../engine/ironhorse-snapshot/src/machine.rs) · [Snapshot sections](../engine/ironhorse-snapshot/src/snapshot_roster.rs) | The heap accesses keyed objects, properties, bindings, jobs, collection entries and buffer pages through the store. Map point access and insertion-order traversal use distinct paths. This makes the access granularity part of the runtime representation. [Heap](src/heap.rs) · [Map operations](src/heap/map.rs) · [Store interface](src/store.rs) |
| Publication and recovery | The snapshot layer owns validated container images and paged heap-store checkpoints. Dirty pages and sections limit repeated encoding. The persistent session checks the predecessor checkpoint and can rewind after a failed crank. Thixotrope adds its own image publication, journal and delivery recovery. [Store contract](../engine/ironhorse-snapshot/src/store.rs) · [Thixotrope recovery boundary](../../../endo-host/.worktrees/thix-session-object/packages/thixotrope-harness/designs/ironhorse-performance.md#the-recovery-boundary) | The consumer chooses when to commit one or more quiescent deliveries. The published head binds the input frontier, state and ordered syscall batch. Fuel exhaustion rolls back that delivery while preserving earlier successful deliveries in the group. The consumer reconciles lost acknowledgements against the authoritative store. [Delivery contract](spec/nodes/turn.md) · [SQLite transactions](src/sqlite.rs) · [Consumer tests](tests/consumer_sqlite.rs) |
| Collection and cleanup | Quiescent full collection marks and sweeps arena slots and compacts chunks. The snapshot layer also exposes partial and generational collectors with different guarantees. Cleanup notification is a separate engine operation. The Thixotrope worker decides when to collect and when to run guest finalizers around delivery. [Collector](../engine/ironhorse-vm/src/gc.rs) · [Snapshot collection](../engine/ironhorse-snapshot/src/machine.rs) · [Worker policy](../../../endo-host/.worktrees/thix-session-object/packages/thixotrope-harness/CORE-CHANGES.md#cc-022-2026-11-17-ironhorse-worker---collect-garbage-on-an-allocation-schedule) | Profile 69 runs a metered inventory walk and records finalization eligibility. The consumer can publish and reopen before requesting cleanup delivery, or group both operations in one publication. Collection itself makes no guest calls. Ordinary record and page reclamation and bounded maintenance slices remain separate milestones. [Native entry points](src/vm.rs) · [Finalizer tests](tests/native_finalization.rs) · [Reclamation contract](spec/nodes/heap-reclamation.md) |
| Metering | Deterministic, release-versioned computrons aim to approximate CPU work. Compilation can debit the same budget as execution. Golden costs enforce the local meter. XS agreement is a result check, with computron deltas used as calibration evidence. The `consensus` feature selects the deterministic math provider. [Metering and determinism](../engine/DETERMINISM-METERING.md) | Versioned fuel and separate quotas bound guest work per delivery. The cache and storage path leave the guest fuel outcome unchanged. AOT compilation and provisioning are measured separately. Replay tests check exact debits and observable state, including a delivery that runs out of fuel. [Fuel decision](spec/decisions/fuel-model.md) · [Checkpoint vectors](tests/closure_checkpoint_vectors.rs) |
| Embedding and targets | Endo and Thixotrope embed native Rust. The Wasm worker spike runs against workerd with a SQLite-backed Durable Object. Its verification has a narrower host and recovery model than Thixotrope. [Native worker](../thixotrope-ironhorse-worker/src/main.rs) · [Wasm spike](../engine/wasm-worker-spike/README.md) | Native memory and SQLite plus a browser Wasm adapter over IndexedDB. Selected native-to-browser and browser-to-native checkpoints have restart evidence. Native profile 69 and the browser evidence belong to different profiles. One release tuple still needs cross-target qualification. [Closure restart tests](tests/cross_compartment_restart.rs) · [Browser wake](README.md#cold-browser-wake) |

The Map design changes where scale appears.
IronHorse has a resident collection index and persists collections as a section.
An unchanged section can skip repeated extraction at checkpoint time.
Lazy arena reads do not make that section lazy during restore.
PigIron can seek `(Map identity, encoded key)` in the backing store and fetch the selected object
body by identity, while maintaining insertion order separately.
Selective wake shifts work into key and envelope encoding, multiple indexes, transaction staging
and tracing durable references.
Measure those costs on warm inserts, updates and iteration as well as cold reads.
[IronHorse collection code](../engine/ironhorse-vm/src/interp/natives/collection.rs) ·
[IronHorse section extraction](../engine/benches/README.md#dirty-section-extraction-f043) ·
[PigIron cold Map fixture](tests/vat_wake.rs)

## Performance evidence

| Workload and version | Observation | Measurement boundary |
| --- | --- | --- |
| PigIron profile 47, SQLite layout 3, cold bound Map `get` at 1,024 and 1,000,000 entries | At both sizes, 134 logical reads, 7,143 logical read bytes, one entry read, one selected object body, zero unrelated bodies and 68 fuel credits. Scoped collection pager acquisitions were 36 and 41. Whole-process acquisitions were 855 and 1,052. | Fresh process, open through publication and last close. The scoped pager count includes cache-served visits. It does not measure device reads. [Fixture and counters](tests/support/README.md#cold-bound-map-lookup-in-native-profile-47) |
| IronHorse `3a30ab1e9`, eager and lazy attach on a wide arena | Median 2.640 ms eager and 0.639 ms lazy in the recorded Linux release baseline. | `MemoryStore`, one global plus a scalar addition, 60,000 allocated objects during fixture setup. Times cover attach and dispatch, excluding durable publication. This fixture does not exercise a large Map. [Fixture](../engine/ironhorse-snapshot/tests/wake_latency_bench.rs) · [Baseline](../engine/benches/baseline.json) |
| PigIron profile 68, SQLite, hardening an existing fixed `Uint8Array` | An eight-byte control and full 100 MiB views with sparse and dense backings use 22 credits, zero backing-page operations, 67 metadata reads and nine metadata writes. The dense case has all 25,600 pages present. Counts hold after fresh-process reopen. | Setup, allocation and population are separate. Hardening recursively fixes ordinary property values. Indexed bytes remain writable through aliases. [Workload and controls](spec/registries/native-uint8array-hardening.md#native-finalization-cell-profile-68) |
| PigIron profile 67, SQLite, hardening a fully populated 100 MiB view | One optimized measurement took 0.605 ms warm and 3.817 ms after reopening. | Fresh-process reopen can benefit from the OS cache. The timed operation starts with the backing already populated. [Profile 67 observation](spec/registries/native-uint8array-hardening.md#weak-collections-native-profile-67) |
| IronHorse hardening, November branch and December meter-10 series | November descriptor/key changes dropped isolated 24 KiB hardening from 3,830 to 174 ms. In the December release-build experiment, adding the SES pure-indexed fast path to the VM fix completed 64 KiB at 16 ms and 1 MiB at 209 ms, with 65 slots allocated per isolated view. | November and December are distinct experiments. The December route still materializes an own-key list. It exercises SES hardening in a resident VM and a wrapped-frame variant. [November measurement](../../../endo-host/.worktrees/thix-session-object/packages/thixotrope-harness/CORE-CHANGES.md#cc-007-2026-11-16-ironhorse-engine---getownpropertydescriptors-interns-no-index-names) · [December VM fixture](../../../endo-hardener-index-keys/rust/engine/ironhorse-vm/tests/harden_large_bytes.rs) · [XS result fixture](../../../endo-hardener-index-keys/rust/engine/ironhorse-262/tests/harden_large_bytes_parity.rs) |
| PigIron layout 4, indexed weak membership and value read | A late hit takes 80 SQLite VM instructions at 1,024 and 1,000,000 pairs. An `OFFSET` control takes 3,089 and 3,000,017. The lookup acquires two or three SQLite pages per searched tree. | Connection setup, pin establishment and collection are outside the observation. The indexed lookup says little about the cost of enumerating the complete profile 69 inventory. [GC query fixture and counters](spec/registries/gc-query-qualification.md) |

Commit `8c0f520709` in the sibling meter-10 checkout records the December hardening measurements.
The VM descriptor change avoids interning an index name per element.
The SES change at `6501c3d454` avoids walking each element's descriptor on purely indexed views.
An own-keys snapshot still scales with view length.
PigIron's native hardener can use the object's representation to visit ordinary descriptors
without reading the indexed payload.
The test isolates hardening an already persisted buffer.
Allocation, copies, UTF-8 encoding and inbound transport each have their own costs.
[PigIron workload](tests/workload_uint8_harden.rs)

Thixotrope traces show how host policy can dominate what a caller experiences.
Changing the worker from every-crank collection to allocation thresholds with a crank cap
reduced the recorded trivial worker delivery from 17–126 ms across session ages to 0.5–0.6 ms.
In the same change ledger `getInfo` round-trip time moved from 81 to 37 ms.
The worker still pays the full collector on a qualifying crank.
In one warmed 46-post mail trace, seven replies collected twice.
One representative reply spent 195.900 ms in the first collection, including 115.644 ms in
sweep and reclaim hooks, and 68.741 ms in the follow-up after finalizers.
The two rounds visited almost the same live graph.
The newer release design also records 5.61 s median for a cold factory create and 1.09 s for a
ready spare on the same worker, with four creates per arm.
The mail and factory windows include application work and queueing or preparation costs as
specified by the harness.
[Worker schedule ledger](../../../endo-host/.worktrees/thix-session-object/packages/thixotrope-harness/CORE-CHANGES.md) ·
[Instrumented mail and startup](../../../endo-host/.worktrees/thix-session-object/packages/thixotrope-harness/designs/ironhorse-performance.md)

The December research summary also records 133 ms at 330,000 live slots and 556 ms at
1.41 million live slots for historical full collections, and 1.29 s for a 114 MB snapshot
after a 5,000-turn session.
Whole-image checkpoint time includes work beyond the collection itself, and the host can do
additional journal, image-copy and sync work around publication.
These observations identify phases worth instrumenting in both engines.
[Research summary](../../../endo-host/.worktrees/tokyo-nix/ops/supervisor-pm/research/2026-12-02-ironhorse-commits-and-costs.md) ·
[Checkpoint and restore breakdown](../../../endo-host/.worktrees/thix-session-object/packages/thixotrope-harness/designs/ironhorse-performance.md#reducing-heap-database-copies-at-checkpoint-and-restore)

## Implementation size and complexity

These are tracked Rust files and physical lines, including comments and blank lines.
The native engine surface includes SQLite on both sides.
Generated implementation, integration programs and test locations are shown separately so the
same boundary can be applied to both revisions.

| Source surface | IronHorse files / lines | PigIron files / lines |
| --- | ---: | ---: |
| Primary Rust engine source, including SQLite | 175 / 194,679 | 432 / 182,709 |
| PigIron generated Rust library source | | 70 / 51,698 |
| Engine source total with checked-in generated libraries | 175 / 194,679 | 502 / 234,407 |
| Rust CLI and conformance runner sources | 12 / 13,587 | 34 / 6,241 |
| Thixotrope IronHorse worker | 1 / 1,042 | |
| Top-level Rust test directories for counted engine packages, excluding the IronHorse SQLite crate | 304 / 70,204 | 284 / 100,038 |

Count the Git trees at the first two pinned revisions above.
Run `git ls-tree -r --name-only <revision> -- <prefixes>`, filter by the rules below, and sum
`len(git_blob.splitlines())` for each `git show <revision>:<path>` result read as bytes.
Use `git cat-file --batch` with the same `revision:path` inputs to avoid one process per file.

- IronHorse engine prefixes are the `src/` directories of eight crates under `rust/engine/`,
  each with the `ironhorse-` prefix (`vm`, `compile`, `snapshot`, `regexp`, `runtime`, `meter`,
  `text` and `unicode`), and `rust/endo/ironhorse-store-sqlite/src/`.
  The CLI row counts `rust/engine/ironhorse-262/src/`.
  The worker row counts `rust/thixotrope-ironhorse-worker/src/`.
- PigIron engine prefixes are `rust/pigiron/src/` and `rust/pigiron/gen/*/src/`.
  The CLI row counts `rust/pigiron/conformance/` and `rust/pigiron/browser/`.
- For source rows, keep `.rs` and omit paths with components `test`, `tests`, `benches`,
  `examples`, `fixture` or `fixtures`. Inline tests in source files stay in the count.
  The test row counts every `.rs` in the eight IronHorse crates' `tests/` and in PigIron's
  `tests/`. The counts exclude build scripts, JavaScript hosts, specifications, generated
  `check/` sources, third-party code, oracle glue, fuzz tools, probes and binary artifacts.

IronHorse's meter-10 engine row adds 623 lines over the in-tree IronHorse revision by this method.
The largest IronHorse component is the VM at 114,338 lines.
The compiler, snapshot and RegExp crates contribute 24,019, 32,241 and 19,920 respectively.
In PigIron, `heap` and `vm` together account for 109,048 handwritten lines, the `store` and
`sqlite` modules for 44,975, and `program_wire` for 15,956.
The PigIron manifest lists 61 direct generated dependencies, including 33 intrinsic manifest
generations. The checked-in generated source also includes large Unicode/RegExp data.
The count describes the maintained source tree across development profiles.
A given execution exercises a subset of that source.
[IronHorse workspace](../engine/Cargo.toml) ·
[PigIron manifest](Cargo.toml) · [Independent checks](README.md#implementation-and-independent-checks)

IronHorse coordinates live arena state, derived indexes and snapshot side tables.
Its snapshot roster already centralizes several operations that must agree when a side table changes.
PigIron coordinates record encodings, profile-specific admission, reference visitors, store indexes,
publication and generated artifacts.
Retaining earlier profiles helps replay old artifacts and grows the compatibility matrix.
Both designs need a single inventory tying stored references to restore and GC. For PigIron,
the same inventory needs to support safe deletion and backend-specific indexing.
[IronHorse roster](../engine/ironhorse-snapshot/src/snapshot_roster.rs) ·
[PigIron wire registry issue](spec/holes/wire-registries.md)

## Test262 coverage

| Run and unit | Denominator and outcomes |
| --- | --- |
| IronHorse `61cd656cb8d9`, October 16, pin `be13516fb6441b950ba8a3df97eb34062c186972`. One record per file, combining relevant execution modes, with SES disabled. | 51,976 files. The audit inferred 42,714 own-verdict passes (82.2%), 7,464 fails, 1,434 unsupported and 364 not run from the oracle-off run. The separate XS agreement run classified 39,860 covered (76.7%). The audit's core subset removes proposal flags, `intl402/`, Annex B and Temporal, and yields 39,386 of 42,115 (93.5%). [Audit and method](../engine/architecture-review/2026-10-16/lenses/test262-conformance.md#method) |
| PigIron `97c2309f4`, December 4, profile 68, pin `380d42b73e4b386bdd4364655ca130b03c3ba735`. Selected locked-realm variants with the upstream harness. | 38,207 selected variants, 38,181 strict and 26 raw, with 64,944 excluded and 568 unclassified. Outcomes were 3,547 passed (3,543 parse negatives), 34,017 harness errors, 620 unimplemented and 23 failed. [Run and provenance](conformance/README.md#native-profile-68-full-run) |
| PigIron profile 68, December 6, same pinned profile, adapter and ordered selection, own-method diagnostic. | 24,966 passed, 6,672 harness errors, 669 unimplemented and 5,900 failed. The diagnostic adds an own `toString` to `Test262Error.prototype` without changing the inherited frozen property. [Diagnostic](conformance/README.md#native-profile-68-diagnostic-results) |
| PigIron profile 69, FinalizationRegistry shard, 44 selected strict variants. | Original harness produced 44 setup errors. The own-method diagnostic had 31 passes, 12 setup errors and one body failure. The remaining 13 reach the absent global `Function`. Rust tests separately exercise consumer-driven collection and cleanup. [Shard](spec/registries/finalization-registry-qualification.md#native-profile-69-development-shard) |

The area counts use the historical IronHorse own-verdict reconstruction and the PigIron
profile 68 diagnostic.
IronHorse counts files, combining modes, and PigIron counts selected variants.
The corpus revisions, realm and harness differ.

| Test262 area | IronHorse inferred own passes / files | PigIron own-method diagnostic passes / variants |
| --- | ---: | ---: |
| Language | 22,375 / 23,724 (94.3%) | 17,157 / 19,764 (86.8%) |
| Built-ins | 19,306 / 23,809 (81.1%) | 7,302 / 17,057 (42.8%) |

See the [IronHorse counts by tree](../engine/architecture-review/2026-10-16/lenses/test262-conformance.md#ironhorses-own-verdict-by-tree)
and the [PigIron diagnostic counts by directory](conformance/README.md#native-profile-68-diagnostic-results).

PigIron's original returns largely measure harness initialization.
The diagnostic moves 21,419 cases from that blocker to pass, while 5,877 move to fail and 49
to unimplemented. The remaining setup failures include 4,127 in `propertyHelper.js` (first use
of `Function`) and 1,749 in `testTypedArray.js` (unavailable constructors).
Array and String alone account for 874 and 866 of the diagnostic failures respectively.
IronHorse's historical harness also has verdict artifacts, including separate Script evaluation
of helpers and test bodies, and conflates several skip categories with XS agreement.
The October reviewer measured 376 additional passes with one-Script execution, and reported
those independently.
[PigIron diagnostic breakdown](conformance/README.md#native-profile-68-diagnostic-results) ·
[IronHorse verdict analysis](../engine/architecture-review/2026-10-16/lenses/test262-conformance.md#headline)

### Shared test paths and modes

The cached PigIron original report matches the published SHA-256 `66bf3c15d6434b88b…`.
Joining its selected rows with the October IronHorse expectation shards yields 36,821 shared
path-and-mode keys, all strict, and leaves 1,386 PigIron attempts unmatched.
The expectation tree has the same Git tree ID, `7728965422340bbd8851dd351c2501417e2c683d`, at
`61cd656cb8d9` and at the December meter-10 checkout. It records the older differential baseline.

| PigIron original outcome | IronHorse expectation `pass` | `skip` | `fail` |
| --- | ---: | ---: | ---: |
| Passed | 3,503 | 3 | 0 |
| Harness error | 31,499 | 853 | 327 |
| Unimplemented | 490 | 123 | 0 |
| Failed | 4 | 19 | 0 |

To reproduce the join, read `cases` from `pigiron-profile68-full-native-20261204.json`,
drop `excluded` and `unclassified`, and strip the leading `test/` from each path.
Read the expectation shards at `61cd656cb8d9`, excluding `manifest.txt` and comment lines.
Split each shard row into path, mode and remainder, and take the status before the first `:`.
Join on `(path, variant)` and tally the pair of outcomes.
This matches names and modes across corpus pins. Source and harness identity would require the
matching digests from both runs. The shards also supply a default mode for some cases without
per-mode verdicts. The crosswalk shows where harness setup or eligibility needs investigation.
A direct comparison requires the same source, harness, mode and realm with independent verdicts
on both engines. [PigIron run identity](conformance/README.md#native-profile-68-full-run) ·
[IronHorse shard semantics](../engine/ironhorse-262/expectations/README.md) ·
[Mode caveat](../engine/architecture-review/2026-10-16/lenses/test262-conformance.md#classification-defects-the-reports-ontology)

## What each engine can take from the other

**PigIron can reuse IronHorse's measurement and coverage practices.** Start with release-build,
same-host controls for interpreter dispatch, calls, property operations, collections and
checkpointing. Keep result and fuel checks on every timing fixture. Add allocation and
phase measurements around GC so the cost of tracing live edges, inspecting dead records,
pruning metadata and publishing changes is visible. Trace the preceding deliveries and measure
the consumer pipeline independently. This will show whether lowering collection frequency simply
moves stalls into later work. For language coverage, keep a pinned strict case-and-mode ratchet
with official outcomes, and use independent comparison results to select cases for triage.
IronHorse's audit shows the value of separating test assertions, differential agreement and runner
artifacts. [Benchmark controls](../engine/benches/README.md) ·
[Conformance report](../engine/architecture-review/2026-10-16/lenses/test262-conformance.md)

**IronHorse can reuse PigIron's storage workload and ownership tests.** Put a one-key cold Map
lookup beside the existing wide-arena wake test. Measure collection-section bytes read and
decoded, index work, and dirty bytes published. If large collections dominate restore, prototype
key-addressable or independently loadable rows for those sections and use an ordered iteration
control to price the added indexing cost. A hardening experiment could use the VM's knowledge
of ordinary descriptors and fixed-view metadata to avoid materializing integer keys. Test the
ordinary-object, prototype, expando and writable-alias semantics on that route. IronHorse's host
can also use PigIron's explicit eligibility and delivery separation as a recovery fixture when
evaluating changes to collection scheduling. [Cold Map test](tests/vat_wake.rs) ·
[Large-view checks](tests/workload_uint8_harden.rs) · [Finalization tests](tests/native_finalization.rs)

## A common benchmark and conformance protocol

1. Pin both trees, actual binaries, build flags, math providers, engine profiles, adapters,
   host, SQLite version and durability settings. Use the same strict guest sources where both
   admit them, with identical values, object shapes, outputs and restart boundaries. Give each
   engine its own sufficient budget, verify its meter separately and report both resource limits.
2. Run the engine-only lane in memory. Measure compilation, provisioning, warm dispatch and
   job drain separately. Compare latency distributions and allocations for fixed-result
   arithmetic, calls, property reads, Map operations and Promise continuation. Include one bounded
   workload per shared feature and report any engine admission limit encountered.
3. Run the native durable lane. Seed 1,024 and 1,000,000 object-keyed Map entries with distinct
   object values. Close the seeder and time fresh-process open through the same middle-key lookup,
   scalar output and durable publish, followed by a warm repeat and a one-entry replacement.
   Count logical reads, decoded bytes, pager acquisitions, VFS bytes, dirty records or pages and
   syncs. Identify last-close and WAL work separately. Run the same pure and expando hardening
   cases at shared sizes with equal setup, then a separate ingest/copy workload. Record the widest
   successful size on each engine and label a fresh process separately from a cold OS cache.
4. Hold the live object graph fixed and increase allocation history. Measure complete collection
   and cleanup costs, peak working memory, reusable capacity, deleted records and retained bytes
   over repeated cycles. Report logical eligibility, reclaimed storage and physical file size as
   distinct outcomes. Replay an interruption before publication and one after publication before
   acknowledgement, checking the same durable state, cleanup outputs and outbound ordering.
   Run immediate and grouped publication as separate arms.
5. Run a consumer lane only once both adapters can execute the same application trace. Use the
   same delivery, batching, recovery and output-retention policy. Isolate queue wait, engine work,
   maintenance, SQLite publication, image copy, journal sync and transport. Keep startup from an
   empty state, waking a saved vat and taking a prepared spare as three measurements. Alternate
   engine order and retain sample counts, medians, tail percentiles, raw counters and an
   uninstrumented control. Report resource limits, unsupported cases and timeouts explicitly.
6. For Test262, run both on one pinned corpus and an agreed strict selection keyed by path,
   variant and source plus harness digests. Record compile, harness and body outcomes per mode.
   Keep each original-harness result with its actual realm profile. Publish a separate diagnostic
   for an agreed portable helper set, and record XS comparison independently of engine verdict.
   Retain counts for excluded, undecided, unsupported, blocked, failed, passed and timed-out cases.

The [PigIron workload contract](spec/nodes/workload-measurement.md) and
[IronHorse benchmark runner](../engine/benches/README.md) provide instrumentation starting points.
The engine-only and native durable runs can isolate storage and execution costs before either
engine is evaluated as a substitute in the full Thixotrope host.
