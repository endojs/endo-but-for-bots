# PigIron reclamation trial

December 6, 2026. Native PigIron at `efcc278d14db35747edaa42bb299a534eaf45c01`,
Script profile 69, SQLite layout 6, bundled SQLite 3.45.0.
The fixture uses the opt-in native finalization writer and its normal transaction and
publication paths.
Only a disposable database was modified.
[Trial 2](../pigiron/ENGINE-DECISION.md#how-to-decide-without-funding-two-complete-engines)
does not pass its replay gate.

**SQLite reused space for the identified garbage, but sweeping changed whether a subsequent
logical GC exhausted fuel.**
At the unswept checkpoint’s exact budget minus one, logical GC ran out of fuel in the
retained database and completed in the swept copy.
Both copies had the same guest input history and independently reached the same later
callback, resumed-await and next-delivery outputs when allowed enough fuel.

## Repeated removal and recovery

The two arms start from one checkpoint with a rooted Map, a live buffer and aliased view,
an await suspended on a resolver, a two-hop WeakMap chain and a finalization registration.
Each of eight deliveries allocates 16 two-object cycles, inserts and clears 16 primitive
Map entries and dirties 64 pages in a discarded buffer.
The scratch variables are reused and cleared to `undefined` before delivery completes.
No iterator survives these clears.

| After eight rounds | Retained | Swept |
| --- | ---: | ---: |
| Heap and collection rows | 2,762 | 314 |
| Heap and collection key + value bytes | 2,182,713 | 17,273 |
| SQLite pages, 4,096 bytes each | 638 | 107 |
| On SQLite freelist | 0 | 74 |
| Execution rows / key + value bytes | 50 / 2,308 | 50 / 2,308 |

The sweep deleted **306 rows and 270,680 key + value bytes per round**, including 192
ordinary object and property records, 48 obsolete Map records and 66 buffer/view records.
A raw SQLite query checked that precisely those rows disappeared and the remaining heap
and collection rows matched byte for byte.
The file stayed at 107 pages from round one, with the next delivery reusing the 74 free
pages, so neither vacuuming nor shrinking the file was necessary to reuse storage.
The same churn delivery consumed 6,459 guest credits in both arms in all eight rounds.

A quiet sweep wrote 308 adapter-counted records and about 6,056 counted bytes.
That byte counter includes delete keys and publication writes, while the WAL included
20 frames or 82,432 bytes per sweep.
This measures WAL payload and framing before checkpoint.
Filesystem and device write amplification were outside the measurement.
Wall time for six uninterrupted publications was about 5.4–10.4 ms apiece in the local
unoptimized run, including reopen and publication but excluding fixture census and plan
construction.
Plan construction took approximately 0.7 ms after reading both in-memory heap samples.
The child process received a 331,776-byte SQLite copy of the selected key/value plan.
The census copies complete heap samples, and the plan and staged edit vector are
proportional to the selected row set.
The whole test reached 29,474,816 bytes of maximum resident memory in a repeat run,
as reported by macOS child process resource accounting.
This includes guest execution, GC, both arms and fixture bookkeeping, without isolating
peak residency of sweep or GC.

The child exited after staging deletes and before submitting commit in round one.
After reopen, old head, row sample and empty new output batch matched the pre-sweep
state, and retry succeeded.
In round two the child exited after commit without reporting success to its caller.
Reconciliation returned the new revision, with the exact deletions visible on reopen.
Every maintenance publication preserved the input frontier, format, opaque consumer
bytes and old output record, and published no output of its own.
An obsolete revision supplied to a new writer was rejected.
These are process-boundary tests with a single driver, without a fault inside SQLite
commit or a substitute lineage with the same head.

## Fuel and pending obligations

| Actual logical input | Retained | Swept |
| --- | ---: | ---: |
| First GC, exact successful debit | 2,153,685 | 26,229 |
| First GC with common grant of 2,153,684 | Exhausted, 0 left | Completed, consumed 26,229 |
| Second GC after a successful first GC | 2,153,696 | 26,240 |
| One callback, own exact grant | 2,016 | 2,016 |
| Resume await / next delivery | 84 / 84 | 84 / 84 |

Both GCs were submitted via the consumer API.
The first GC took approximately 188 ms retained and 30 ms swept in this run.
The adapter point counters for that input omit inventory and scratch work, so they
cannot explain the timing or serve as a GC I/O measure.
Logical GC itself left the ordinary heap counts unchanged.
The second pass still differed by 2,127,456 credits, so completing one logical GC does
not eliminate the dependence on retained dead inventory.

The seven weak membership/value rows occupied 166 key + value bytes.
The first GC promoted one active finalizer from three rows and 90 bytes to five rows
and 139 bytes, including two eligibility indexes.
After the second GC, both arms dropped the registry’s last guest root and churned
again.
Only one arm swept at that point.
Direct cleanup after reopen exhausted at 2,015 credits and succeeded at 2,016 in both
arms, with the same output identity and bytes `[1, 23, 29]` proving the holding
remained a usable WeakSet member and WeakMap key, and the callback could read the
two-hop WeakMap chain.
The live alias and suspended job then emitted `[43, 1, 0]`, followed by the next
delivery’s Map and buffer probe `[9, 12, 43]` in the same order.
The test measures one small weak/finalizer case.
It does not estimate high-fanout fixed-point work, cell churn or cleanup cost with a
long pending queue.

## Scope of the experimental proof

The oracle uses the known Script workload and two coherent, quiescent SQLite samples.
It identifies new cycle owners by a unique property name, checks that the property
edges form closed reciprocal pairs, and selects their known property companion tags.
It checks the discarded buffer brand and length, finds its single newly allocated view
and verifies all 64 page positions and widths.
It selects only new rows for the known Map whose generation precedes the live header’s
first position.
Primitive Map endpoints and released scratch bindings give the fixture its confinement
argument.
It performs no general incoming-edge census and takes no deletion authority from a
positive mark or a row prefix alone.
It deliberately avoids lexical-scope churn. A trial with per-iteration bindings left
101 extra heap rows after this same family-specific sweep in its first round.

For general reclamation, the engine still needs exact coverage of heap and execution
roles, ownership and both directions of companion validation.
In a weak-capable profile it needs separate semantic liveness and physical retention,
including active weak evidence, held values, tokens, registrations, both eligibility
indexes and pending callbacks whose registries have lost guest roots.
The test preserves those rows and exercises one pending callback.
It does not certify their deletion, the alternative GC-before-cleanup branch, or
arbitrary mixed weak/strong dead components.
Comparing sizes and representative outputs cannot independently validate every weak,
execution and metadata record.
Profile 69 excludes transfer and destructive maintenance at its admission boundaries.

The all-at-once deletion transaction works for this small closed set.
A successor needs private, resumable inventory and graph work bound to the full
checkpoint instance and lineage, with bounded publication of valid snapshots even
for arbitrarily large linked components.
The trial has no allowance or publication-progress proof, no cross-process source
pin covering plan construction and no million-entry wake control.
The strong-only profile 61 transfer and publication candidate was not exercised here.
See the [reclamation requirements](../pigiron/spec/nodes/heap-reclamation.md) and
[weak deletion gap](../pigiron/spec/holes/weak-reclamation-certification.md).

The fuel result rules out retaining the profile 69 tariff for optional sweeping.
A new profile needs writer-side tracking debits with rolled-back edits and outstanding
obligations accounted for in both native stores, and a canonical logical GC debit
sequence independent of physical rows.
It must bound historical garbage overhead even when maintenance is disabled and keep
the foreground point path independent of unrelated durable state.
Those are changes to accounting, publication and both storage adapters.
This trial uses the existing tariff and changes no engine code.
See the [accounting decision](../pigiron/spec/decisions/reclamation-gc-accounting.md).

## Reproduce

From the repository root, copy the package and the
[reproduction test](pigiron-reclamation/reclamation_trial.rs) outside the checkout.
The package is standalone for this test and reuses the repository lockfile.
The test leaves two SQLite databases in its unique scratch subdirectory for inspection.
The ignored test entry is run by the parent fixture at the interruption points.

```sh
trial_root=$(mktemp -d)
cp -R rust/pigiron "$trial_root/pigiron"
cp Cargo.lock "$trial_root/pigiron/Cargo.lock"
cp rust/engine-trials/pigiron-reclamation/reclamation_trial.rs \
  "$trial_root/pigiron/tests/"
cd "$trial_root/pigiron"
PI_RECLAIM_SCRATCH="$trial_root" CARGO_BUILD_JOBS=2 CARGO_PROFILE_DEV_DEBUG=0 \
  cargo test --offline --features native-sqlite,native-finalization,conformance-cli \
  --test reclamation_trial -- --nocapture
```

The reproduction was run on arm64 macOS with Rust 1.91.1 and dependencies already cached.
`--offline` can be dropped if the Cargo dependency cache needs to be populated.
