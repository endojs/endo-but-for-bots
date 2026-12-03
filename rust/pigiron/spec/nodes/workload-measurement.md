---
id: workload-measurement
kind: behaviour
prefix: PERF
depends: [vat-wake]
---

# Measuring a persistent workload

## Contract

The observer submits ordered inputs and measures delivery execution to quiescence and
publishing durable state and syscalls.
The consumer chooses when to commit, including how many quiescent deliveries a checkpoint groups.
No independent deliveries execute concurrently in the same vat.
Describe the input and checkpoint policy, output retention policy, initial state, profile,
artifacts, budgets, durability mode, build, host environment and cache state.
Wall time, physical memory and disk usage are observations.
The [delivery execution](turn.md), [meter](meter.md) and [cold wake](vat-wake.md) contracts
supply the conformance criteria.

```ts
export interface WorkloadWindow {
  readonly deliveryAttempts: bigint;
  readonly quiescentDeliveries: bigint;
  readonly failedDeliveries: bigint;
  readonly rolledBackDeliveries: bigint;
  readonly checkpointsCommitted: bigint;
  readonly deliveriesDurablyCommitted: bigint;
  readonly syscallsReleased: bigint;
  readonly unresolvedPublicationsAfterDrain: bigint;
  readonly elapsedIncludingDrainNs: bigint;
}
```

## Requirements

- **PERF-RECEIPT-1** — Include a warm delivery that stages one fixed-width byte syscall
  encoding a scalar as a durable baseline.
  Measure submission to quiescence, quiescence to the consumer's commit request,
  commit request to durable publication, and publication to observed output.
  Attribute queue wait, host input and syscall handling, guest execution, runtime maintenance
  and storage publication where observable.
  Label nested or concurrent intervals and leave unmeasured time unattributed.
  Count delivery attempts, quiescent deliveries, rolled-back deliveries, durable deliveries, checkpoints
  and released syscalls separately.
  A quiescent delivery can later be rolled back, and a checkpoint can publish several deliveries.
  A guest job exception can occur in a quiescent delivery. Count failures to reach
  quiescence separately from guest exceptions and from later rollback of quiescent work.
  Reconcile indeterminate publication against the durable checkpoint before counting a
  commit. Count a recovered checkpoint once.
  Record outstanding work at cutoff and drain it or label incomplete outcomes.
  Report durable deliveries per elapsed time including drain, sample counts and latency
  distributions for quiescence, publication, syscall release and failures.
  Compare with a matched run with detailed tracing disabled.
- **PERF-LIFECYCLE-1** — Separate source compilation and trusted provisioning, creation of a
  fresh persistent compartment, cold resume to the first released syscall, and the next
  warm delivery. Vary admitted artifact size independently of executed code.
  Report artifact bytes read and verified, compiler invocations, peak and settled resident
  memory, and allocated on-disk space after close.
  Record setup already paid for, including reused processes and prepared state.
- **PERF-INPUT-1** — Vary guest input size, syscall payload size, object shape, array length,
  and shared backing-buffer size independently.
  Measure code units, logical elements and bytes processed, encodings and copies in each
  direction, descriptors visited, peak temporary allocation and guest fuel.
  Identify host validation and syscall encoding separately from guest execution.
  Exercise each published limit at the boundary and one unit beyond it. Classify the outcome,
  inspect the committed head, and run a valid follow-up.
- **PERF-HISTORY-1** — Vary reachable heap size, temporary allocation per delivery and prior
  delivery count independently. Include histories with transient distinct property names and
  equally sized reused names.
  Report temporary high-water memory, retained runtime metadata after quiescence, durable
  heap growth, and the cost of a subsequent fixed input.
  Identify guest roots, pending continuations, and consumer-retained outputs separately.
  Record maintenance frequency, duration and the delivery or checkpoint delayed by it.
  For native reclamation, apply the
  [slice accounting and retention checks](../registries/native-reclamation-checks.md).
- **PERF-PUBLICATION-1** — Hold logical dirty bytes fixed while increasing untouched durable
  state, then increase dirty bytes at fixed starting state.
  Count dirty records, staging writes, encoded bytes, bytes at the SQLite filesystem
  interface, syncs and peak temporary disk use.
  Label measured OS or device writes separately.
  Separate backend maintenance such as WAL checkpointing from logical publication.
  Compare immediate commit to grouped quiescent deliveries, including deliveries that reach
  quiescence without producing a syscall.
- **PERF-RECOVERY-1** — Compare clean reopen with interruption around publication.
  Vary committed history with a fixed working set.
  Measure recovery to the first useful syscall release and identify re-executed deliveries.
  Verify durable state, syscall ordering, and outcome after recovery using the recorded
  checkpoint and consumer output policy.
  Observe recovery of a suspended continuation and its saved, aliased byte views.
  If independent vats are supported, measure a healthy vat separately when another
  store fails to open.

## Vectors

- **PERF-RECEIPT-1** — Run a fixed sequence of inputs that each stage one fixed-width
  byte syscall encoding a scalar.
  Compare builds at matching checkpoints with the same checkpoint grouping and output policy.
  Report fuel, completed deliveries, checkpoints, released syscalls, elapsed time, percentile
  latencies and sample counts. For traced and untraced runs compare durable outcomes,
  syscall order and guest fuel.
- **PERF-LIFECYCLE-1** — Vary a nested callable body that is never invoked while holding
  instantiated bindings, executed instructions and fuel fixed. Provision and run each variant,
  reopen its checkpoint in a fresh runtime-only process, then repeat warm.
  Cold resume invokes the compiler zero times.
  The [one-key lookup](vat-wake.md) retains its independent bounds.
- **PERF-INPUT-1** — Compare a long string input emitting a fixed-width scalar payload
  with a small input emitting a previously stored string of the same length as the long
  input. Use an explicit UTF-16LE byte payload for the emitted string.
  Separately harden object graphs while varying descriptor count at fixed aggregate
  string length. Compare an ArrayBuffer copy through overlapping and disjoint Uint8Array
  views at fixed logical byte count. For a quota failure, verify the trap, original
  committed state, absence of rolled-back syscalls and a valid small follow-up.
- **PERF-INPUT-1** — Measure a delivery that hardens an existing fixed-length Uint8Array.
  Prepare the view, its backing buffer and a second overlapping view before measurement.
  Compare a small view with a large multi-page view at fixed ordinary descriptor graph.
  Also vary backing-buffer length at fixed view length and vary ordinary own properties
  at fixed view length. Record the sizes and whether backing pages were populated.
  Across warm execution and cold reopen, increasing either byte length alone must leave
  hardening fuel unchanged and require zero backing-payload reads or writes.
  Hardening must not enumerate indexed elements or create a property name per byte.
  Measure hardening separately from construction, input decoding, verification and commit.
  Report elapsed time as an observation alongside fuel, store operations and bytes.
  Verify the original view identity and nonextensibility, frozen ordinary children,
  and a write observed through the overlapping view. Use the empty view as a separate
  semantic control. Follow the [realm hardening policy](realm.md) for integer indices.
  The [native SQLite measurements](../registries/native-uint8array-hardening.md)
  record the exercised sizes and the scope of the counters.
- **PERF-HISTORY-1** — Build histories of equal length whose inputs allocate temporary
  objects, use computed property names and stage equal fixed-width byte syscalls.
  Keep the consumer retention policy fixed. Reuse a property name in one history and
  use a fresh name per delivery in the other.
  Run the same cheap read in each vat after quiescence, then repeat after cold reopen.
  Compare fuel and output. Report observed retained bytes and latency by history length.
  Label projections beyond the measured range separately.
- **PERF-PUBLICATION-1** — Change a scalar field while varying untouched siblings.
  Match WAL and checkpoint conditions. Compare one-delivery checkpoints with grouped deliveries
  that repeatedly update that field and stage distinct syscalls in order.
  Record peak allocated space across database, WAL and temporary files at a single instant,
  their individual high-water marks, and work deferred until the next delivery.
  Verify clean siblings stay outside the logical write set and no syscall escapes early.
- **PERF-RECOVERY-1** — Checkpoint at quiescence with an unresolved external promise and a
  continuation retaining two overlapping byte views. Close, reopen, and supply the resolution
  input. Update through one view and stage a syscall with the one-byte payload read
  through the alias.
  Interrupt before commit in one run and after durable commit but before syscall release in
  another. Confirm rollback and correct re-execution in the first run. In the second run
  reconcile from durable state and release output according to the consumer policy, without
  running the committed delivery again. Compare the restored bytes, syscall order, quiescence
  and fuel with a matched warm run. Record recovery reads and guest invocation counts.

## Decisions

Use the [project charter](../decisions/project-charter.md) for acceptance criteria,
the [commit boundary](../decisions/commit-boundary.md) for publication and recovery,
and the [cold-read budget](../decisions/cold-read-budget.md) for indexed lookup.
Record which working choices each run uses.

## Open questions

Which workloads justify a regression budget once comparable PigIron runs exist?
Record the workload, host, variance and measured operating range with any proposed budget.
