# PigIron roadmap

**Development is paused after native logical GC and FinalizationRegistry.**
This snapshot covers the implementation through `b59a15621` on 2026-12-06.
The [project charter](spec/decisions/project-charter.md) defines the release target.
The [spec graph](README.md#read-the-graph) defines behavior and dependencies.

**The main gap for long-running vats is heap reclamation.**
The VM can identify unreachable targets and make finalizers eligible.
It still retains unreachable ordinary objects, cycles and backing pages.
An explicit GC walks the stored inventory, so accumulated garbage can also make later GC
calls more expensive.
An ordinary cold wake can still read just the data needed for a lookup.

The 2026-12-06 [reclamation review](spec/registries/native-reclamation-checks.md)
added acceptance criteria for the native stores.
The consumer runs one operation at a time and can fund reclamation to completion
before the next delivery.
[Progress across unrelated edits](spec/decisions/incremental-gc-reuse.md) is optional.
A future combined profile will [charge for tracking changes as they happen](spec/decisions/reclamation-gc-accounting.md)
and bill remaining deterministic work at logical GC.
The review leaves profile 69 and its fuel schedule unchanged.

## Workflow repair

On 2026-12-06 the [integration protocol](spec/registries/native-integration-protocol.md)
extended change tracking to the consuming crate without changing engine behavior.
The [inventory](targets/native/ownership.json) assigns 574 source paths to behavior nodes.
The [native workflow](targets/native/README.md) reports 842 behavior requirements
and nine cross-cutting constraints at requirement level.
The first [SQLite layout 3 recipe](targets/native/cold-map.json) maps 15 of them
to two historical Rust tests for profile 47 cold lookup and separate adapter rollback.
These mappings establish a limited scope for review.
They provide no independent acceptance of the profile.

The native Darwin arm64 run reproduced both witnesses on 2026-12-06.
The middle-key hit took 134 logical reads, 7,143 logical bytes and 68 fuel credits
at both sizes, with 117 SQLite records and 7,371 SQLite bytes read.
The current adapter recorded 9,290 tracked SQLite VM steps at each size.
This run did not repeat the older physical pager probe.
The observation input digest was
`82ffb2c8d5d0b0365c53590291f9bfbdf332755f490c16af7478bca1b1c9bf9b`.
All 13 protocol tests passed.
Seven additional altered reports failed verification, including changes to build output,
commands, fuel, binary identity, input digest, blockers and the witness roster.
The acceptance command rejected the original observation for the expected gaps.

Before expanding engine scope, finish independent qualification of the pilot,
resolve the [nine pending generated locks](targets/native/baseline.json) and close
the blocking wire registry work for the claims that depend on it.
Extend the same process to other integrated behavior incrementally.
Keep the separate pager measurements and the remaining wake vectors visible.

## Latest milestone

Native development profile 69 is available with `native-finalization` on memory and,
with `native-sqlite`, on SQLite layout 6.
The consumer calls `run_collection` to completion, then chooses when to submit
`run_cleanup_delivery`.
GC never calls the guest.
The consumer can publish and reopen between calls, or stage both in one group.
Exhaustion rolls back the failed input and preserves earlier successful inputs.

Follow the [VM entry points](src/vm.rs) into the [collection driver](src/store/finalization_inventory/trace/projection/measurement.rs)
and [finalizer dispatch](src/vm/finalizer_job.rs).
The [memory](src/store/memory.rs) and [SQLite](src/sqlite.rs) writers own the pending
registrations and publish them with the heap.

The [public API tests](tests/native_finalization.rs) cover both stores, including
unregister after collection and exact-budget replay.
The [process-loss tests](src/vm/finalizer_job/tests/successor/process.rs) cover a crash
before commit and a lost acknowledgement after commit.
The selected native regression run passed 1,008 tests with six ignored.
The overlapping memory-only run passed 646 with one ignored.
These are development results for the [native contract](spec/nodes/finalization-native69-cleanup.md).
Profile 69 excludes browser execution, checkpoint transfer, generic consumer invocation
and automatic conversion of older stores.

## Capability tracker

**Verified** means the linked checks cover the stated scenario on the named profile.
**Partial** means working paths exist and the release scope still has gaps.
**Open** means the stated end-to-end behavior remains to be delivered.
Results from different development profiles cannot be combined into a release claim.

| Capability                                | Status and evidence                                                                                                                      | Remaining work                                                                                                |
| ----------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| Strict Script, portable bytecode and fuel | Verified for [compiled closures](tests/closure_checkpoint_vectors.rs) and [metered deliveries](tests/promise_execution.rs)               | Complete the [instruction, record and cost registries](spec/holes/wire-registries.md).                        |
| Memory and SQLite persistence             | Verified for [publication and recovery](tests/sqlite.rs) and [cross-compartment restart](tests/cross_compartment_restart.rs)             | Qualify the same guarantees on a common release profile.                                                      |
| Promises and async/await                  | Verified for [suspension](tests/async_execution.rs) and [cold consumer replies](tests/consumer_sqlite.rs)                                | Exercise the combined consumer, GC and restart paths on that profile.                                         |
| Native Map point access                   | Verified for [million-entry cold lookups](tests/vat_wake.rs)                                                                             | Preserve selective reads through publication and maintenance.                                                 |
| Arrays and binary data                    | Partial. [100 MiB views](spec/registries/native-uint8array-hardening.md) have native hardening and restart evidence.                     | Close [Array gaps](spec/holes/array-compatibility-frontier.md) and remaining typed array and buffer behavior. |
| WeakMap, WeakSet and finalizers           | Verified for [weak collections](tests/weak_collections.rs) and [profile 69 logical GC](tests/native_finalization.rs)                     | Qualify interactions with reclamation and release checkpoint formats.                                         |
| Incremental GC                            | Partial. [Indexed queries](spec/registries/gc-query-qualification.md) and [marking](spec/registries/native-ephemeron-workspace.md) work. | Prove finite completion in bounded slices and measure reuse across guest edits.                               |
| General heap reclamation                  | Open                                                                                                                                     | Remove dead records safely under the [reclamation contract](spec/nodes/heap-reclamation.md).                  |
| Lockdown and compartments                 | Partial. [Compartment execution](tests/compartment_execution.rs) and shared intrinsics work on development profiles.                     | Audit the full [release intrinsic inventory](spec/registries/intrinsic-release.md) and authority boundaries.  |
| Broad strict ES2025 compatibility         | Partial. See [Test262 results](#test262-baselines).                                                                                      | Review exclusions, unblock the harness and close language and library gaps.                                   |
| Browser Wasm and IndexedDB                | Partial. [Cold browser wake](README.md#cold-browser-wake) and selected cross-target restarts work.                                       | Establish [browser parity](spec/nodes/browser.md) on the release profile after native verification.           |
| Unified release profile                   | Open                                                                                                                                     | Qualify one compatible set of bytecode, intrinsics, heap format and fuel rules across supported adapters.     |

## Proposed order after the pause

These milestones describe what would count as done.
The order is a planning recommendation and work has not resumed.

1. **Reclaim unreachable heap storage on native stores.**
   Start with the [strong-only SQLite layout 3 candidate](spec/registries/native-reclamation-profile-61.md)
   on `61+consumer-invoke-1`.
   Demonstrate bounded removal of dead cycles, execution records, indexes and buffer
   pages while preserving live aliases and suspended jobs.
   Compare interrupted and uninterrupted runs, including stale checkpoint rejection.
   Measure reclaimed records and bytes separately from SQLite file size.
   Separately qualify a successor with weak references and finalizers on memory and SQLite.
   Resolve the [weak-reference deletion proof](spec/holes/weak-reclamation-certification.md)
   and preserve pending callbacks and identical fuel outcomes with and without sweeping.
2. **Bound GC costs over long vat lifetimes.**
   Measure repeated collections with a fixed live set and increasing allocation history.
   Track records and bytes visited, scratch space, latency and fuel.
   Compare incremental approaches against the full inventory walk and recheck the
   [cold-wake budget](spec/decisions/cold-read-budget.md).
   Preserve identical weak-reference outcomes and replay under different maintenance schedules.
   Qualify any claim of [incremental reuse](spec/registries/native-reclamation-checks.md#incremental-work-across-publications)
   by reclaiming a small cycle beside a million-entry Map while unrelated edits continue.
3. **Close native compatibility gaps.**
   Review the [Test262 selection](spec/nodes/test262.md) and harness assumptions against
   the [locked realm](spec/decisions/realm-capabilities.md).
   Prioritize failures by affected cases, starting with common harness helpers and
   Array and String behavior.
   Require original-harness results for release and report diagnostics separately.
4. **Qualify one release profile.**
   Close the blocking wire registry work and verify exact bytes and fuel independently.
   Run the applicable native suite, restart and performance checks on that same profile.
   Then verify browser execution and transfer in both directions, comparing guest-visible
   state, outputs and fuel with uninterrupted execution.

Modules, runtime compilation of new source and native machine-code generation remain
[deferred](README.md#release-scope-and-consumer-control).

## Test262 baselines

| Native run                                                   | Selected | Passed | Harness errors | Unimplemented | Failed |
| ------------------------------------------------------------ | -------: | -----: | -------------: | ------------: | -----: |
| Profile 68, full selection, original harness                 |   38,207 |  3,547 |         34,017 |           620 |     23 |
| Profile 68, full selection, own-method diagnostic            |   38,207 | 24,966 |          6,672 |           669 |  5,900 |
| Profile 69, FinalizationRegistry only, original harness      |       44 |      0 |             44 |             0 |      0 |
| Profile 69, FinalizationRegistry only, own-method diagnostic |       44 |     31 |             12 |             0 |      1 |

The [full selection](conformance/README.md#native-profile-68-full-run) is provisional.
The original harness tries to override an inherited frozen `toString` by assignment.
The diagnostic defines an own property while preserving lockdown.
On the [profile 69 shard](spec/registries/finalization-registry-qualification.md#native-profile-69-development-shard),
the remaining 13 diagnostic cases encounter the absent global `Function`.
The shard exercises guest APIs. Rust tests exercise consumer-driven GC and cleanup.

## Performance baselines

| Scenario                                                                                                               | Smaller fixture | Larger fixture          | What was measured                                                                                                                       |
| ---------------------------------------------------------------------------------------------------------------------- | --------------- | ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| [Cold bound Map lookup](tests/support/README.md#cold-bound-map-lookup-in-native-profile-47), profile 47                | 1,024 keys      | 1,000,000 keys          | Both read one entry and one value body in 134 logical reads and 68 fuel credits. SQLite page acquisitions rose from 36 to 41.           |
| [Uint8Array hardening](spec/registries/native-uint8array-hardening.md#native-finalization-cell-profile-68), profile 68 | 8 bytes         | 100 MiB fully populated | Both used 22 fuel credits and zero backing-page operations, including after reopen. Allocation and population were measured separately. |
| [Indexed WeakMap lookup](spec/registries/gc-query-qualification.md), SQLite layout 4                                   | 1,024 pairs     | 1,000,000 pairs         | Both late hits used 80 SQLite VM instructions. This measures one query, excluding setup and full GC.                                    |

## Keeping this roadmap current

Update this file in the same change as a milestone, material scope change, new blocker
or new qualification baseline.
Record the date, profile, backend, evidence link and remaining gap.
Keep comparable measurements together and retain earlier results in the linked registries.
Use the [graph commands](README.md#inspect-the-graph) to review dependencies and open issues.

At this snapshot the graph reported 11 open issues, including one blocking
[wire registry issue](spec/holes/wire-registries.md).
It reported 54 fresh generated units, 71 missing generated units and no stale units or drift.
These counts track generated artifacts.
Much of the VM integration lives in [src](src/) with separate [tests](tests/), so those
counts cannot be used as an implementation completion percentage.
