# Baseline, hardening pilot and release evidence

## Native controls

Use a clean target checkout with the repository's pinned toolchains, submodules and locks.
Record the build environment and both Cargo workspace identities.
Start with the following inherited controls from the repository root.
Confirm the named tests actually ran and retain their individual verdicts.
For the last command, check the engine's `benches/README.md` and pinned Moddable setup.

```sh
cargo test --manifest-path rust/engine/Cargo.toml --locked -p ironhorse-snapshot \
  --test iterator_carry --test async_carry --test full_collection
cargo test --locked -p ironhorse-store-sqlite --test engine_lifecycle
CARGO_INCREMENTAL=0 RUST_MIN_STACK=33554432 cargo test \
  --manifest-path rust/engine/Cargo.toml --locked --release -p ironhorse-262 \
  --test hardened_closures_bench -- --ignored --nocapture --test-threads=1
```

Reproduce the [paired SQLite workloads](../sqlite-performance.md#reproduction),
[rollback](../rollback.md), [Map](../ironhorse-map.md) and
[strict conformance](../conformance.md#reproduction) at the new base.
Use the historical PigIron pins in each report.
The [PigIron reclamation experiment](../pigiron-reclamation.md) supplies an accounting
counterexample and churn vectors for M6.
Its prototype and cost model belong to that experiment alone.

For each arm report seed cost, cold open, first operation, warm execution, commit, close and
recovery separately, plus the complete end-to-end distribution.
Record raw samples, sample counts, median, tails where supported, work charges, allocations,
peak memory, store and WAL bytes, reads, writes and decoded bodies.
Measure the application worker separately from bare VM execution and the host's journal,
transport and batching.
Include small durable pings, many sends, increasing program sizes and long-lived vats.
Vary live heap size independently of per-delivery work and explicit collection frequency.
Establish variance with a repeated unmodified control.
Set regression limits before evaluating changes and explain any accepted trade-off.

## Native hardening pilot

Freeze the [three proposed requirements](spec-graph.md#pilot-native-large-uint8array-hardening)
and their independent checks before changing the VM.
Test direct native `harden(view)` at 8 bytes, 1 MiB and 100 MiB, with and without an ordinary
property referencing a nested object.
Preseed a marker in each 4 KiB page and an overlapping view with a nonzero offset.
Test a short subview of a large buffer as well as a full view.
Keep the one-million-slot and 256 MiB chunk settings of the paired byte trial.
The million-entry Map trial separately used 16 million slots and 512 MiB of chunks.
Record the actual dispatch and receipt limits for each run.

At the inspected revision, `harden_freeze_and_traverse` in
[the VM](../../engine/ironhorse-vm/src/interp/property/integrity.rs) filters indexed
descriptors after requesting the full key set, then requests keys again for traversal.
If reproduced, specialize those two internal passes for directly verified fixed, attached
Uint8Arrays, walking only the ordinary property metadata and required graph edges.
Keep ordinary and Proxy behavior, including both observable trap sequences.
Preserve prototype traversal, symbols, cycles, descriptor flags, accessor functions without
invoking getters, reentrancy and error recovery.
Use the existing general path for other cases until separately specified.
Check detached and resizable views where admitted.
Leave observable own-key enumeration and ordinary freeze semantics intact.

Count key materializations, name-table growth, byte reads, scratch allocation and fuel during
hardening separately from ingestion, copying, population and publication.
For a fixed descriptor graph, require no per-index work or backing-data traversal during
hardening, including the second pass.
Add an increasing expando count as a positive control for real traversal charges.
Verify alias writes, object identity, nonextensibility, frozen descendants and repeated harden
before and after reopen.
Check exact-budget success and one-short rollback, including a retry after partial traversal.
Use a versioned schedule for changed charges.
Keep the SES worker control in `ironhorse-vm/tests/harden_large_bytes.rs` and the XS
prelude comparison in `ironhorse-262/tests/harden_large_bytes_parity.rs` separate from
native hardening evidence.
A passing SES control alone leaves the pilot open.

## Language and application coverage

Use the [paired selector and harness](../conformance.md#inputs-and-execution) at Test262
`380d42b73e4b386bdd4364655ca130b03c3ba735` for the historical comparison.
Reconcile all 38,181 strict Script variants by path, mode, source and harness digests.
Report the 26 raw variants separately, along with exclusions and unclassified cases.
Maintain a second inventory for IronHorse's full declared profile.
Keep the engine's own Test262 ratchets running as independent regression controls.

Separate original locked helpers, the own-method harness diagnostic, unlocked controls and
the engine's pre-lockdown harness.
Keep strict inherited writes such as `T.prototype.toString = fn` rejected under lockdown.
Record parse, harness, assertion, async signal, resource, timeout and runner failures separately.
Recheck the historical 317 PigIron-only passes in the locked own-method comparison.
Triage each remaining discrepancy against the pinned standard and explicit profile decisions.
Require a reason and a reviewed requirement for each changed expectation or exclusion.

Retain broad strict ES2025 coverage including closures, classes, iteration, arrays,
ArrayBuffer, Uint8Array, Map, Set, promises, async functions, WeakMap, WeakSet and
FinalizationRegistry.
Test shared frozen intrinsics and separate compartment globals and authority.
Document deviations, unavailable dynamic evaluation and any nondeterministic facilities
removed or supplied through deterministic inputs.
Exercise the [real application bundles](../conformance.md#application-bundles) in both
formats and the actual worker boot, including the counter and byte codec.
Separate compilation, initialization and checked calls, including required endowments.

## Release matrix

Bind every verdict to one commit, feature set, deterministic math mode, compiler and artifact
version, meter, snapshot and store format, limits and harness digest.
The historical paired language run used platform Math and the SQLite trial used software Math.
Rerun the combined gates with the same deterministic configuration.

1. Run native memory and SQLite against identical input histories.
   Combine an aliased view, a million-entry Map, an awaiting closure and a weak key.
   Stage A, exhaust B, retry B, publish, lose the acknowledgement, recover and continue.
   Run explicit GC, reopen, then request cleanup.
   Compare with an uninterrupted run and with physical reclamation disabled.
   Require identical guest observations, state relationships, ordered system calls and fuel.
   Check the cold point operation in isolation from explicitly requested GC and iteration.
2. Exercise old stores, migrations, unsupported versions and fault injection at publication.
   Keep an unmodified reader and disposable source copy for recovery tests.
   Preserve legacy callers, existing language ratchets and warm performance within the
   reviewed limits.
   Record any remaining holes by affected profile and withhold the corresponding claim.
3. After native qualification, run the same portable vectors in an actual browser worker.
   Use the VM's store contract and test transactional IndexedDB, worker loss and reopen.
   Review the [PigIron worker](../../pigiron/browser/vm-worker.mjs) for bridge test cases.
   Keep new Rust safe and measure framing, copies, host memory and asynchronous storage waits.
   Test declared browser limits explicitly, including large views created inside the guest.
   Require interoperable export and import only where claimed and reject incompatible inputs
   before changing state.
   Report native and browser verdicts separately.
