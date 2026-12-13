# IronHorse native integration

The [ownership inventory](ownership.json) covers workspace and toolchain files, production
`src/` and `csrc/` trees, `Cargo.toml` files and build scripts for IronHorse's engine crates,
XS oracle and SQLite adapter.
It records each inherited production file at `372e6adc087e4ca66700caa6380001a5b6cffc73`.
An owned path names the responsible component and the requirements to review.
The audit checks the canonical baseline digest and fails for removed paths, unowned additions,
changed inherited files and missing witness mappings.
Adding ownership requires reviewing the exact file, its requirement, the recipe and its owner.
Changing the baseline or scope requires an explicit review.

Use Node 22.18 or later to set up the pinned graph workflow.
Run the following from the repository root with Python 3.11 or later.

```sh
rust/engine/spec/specgraph setup
gate=rust/engine/targets/native/workflow.py
python3 "$gate" audit
python3 -m unittest discover -s rust/engine/targets/native -p 'test_*.py'
python3 "$gate" impact IH-U8H-WORK-1
python3 "$gate" impact IH-NATIVE-CHECKPOINT-1
python3 "$gate" impact rust/engine/ironhorse-vm/src/interp/property/integrity.rs
```

Impact combines the pinned graph's dependent traversal with the
[hardening recipe](recipes/uint8array-harden.json),
[primitive recipe](recipes/native-primitives.json) and ownership inventory.
The work requirement has a pending independent witness and a restart dependent with inherited
SQLite smoke.
The VM integrity path maps directly to both semantics and work.
Use repository-relative paths for reverse queries.

## Record inherited smoke

Use the pinned Rust toolchain, initialized Moddable submodule and default Cargo features.
Start with an empty destination outside the repository.

```sh
out=$(mktemp -d)
python3 "$gate" run "$out/native"
python3 "$gate" verify "$out/native"
```

Each Cargo command must report one exact passing case and a matching test executable.
The observation records both workspace manifests and lock digests, input hashes, Rust and Cargo
versions, artifact feature sets, log digests and executable digests.
Verify on the same checkout and machine while those executables are still available.
The recipe fixes the case names and commands, and the evidence verifier checks that the local
inputs, logs and executables still match the observation.

A successful run records inherited semantic and SQLite lifecycle smoke.
Independent size and work-counter checks, fresh-process restart, adverse evidence and reviewed
acceptance remain open.
The [graph holes](../../spec/holes/) track those obligations.

## Record U1 hardening

The hardening matrix runs three release tests with deterministic native Math and the
ordinary U1 meter.
The SQLite small and large cases check guest observations, persistence and replay.
The VM library case checks indexed operations over the size and population matrix.
The observation retains successful test output and the hashes of both SQLite test source files.

```sh
out=$(mktemp -d)
python3 "$gate" run "$out/pilot" --pilot
python3 "$gate" verify "$out/pilot" --pilot
```

These runs record provisional hardening observations.
Independent review and the other open obligations still govern acceptance.

## Record single-delivery and ordinary checkpoint controls

The primitive mode uses the VM, snapshot and SQLite crates directly with deterministic
native Math and the ordinary U1 meter.
It checks strict Script execution, Promise-job draining, delivery-local fuel, copied
byte output and abort outcomes.
An internal test observes checkpoint eligibility during the Script, between runnable jobs
and during the last job.
The ordinary checkpoint acceptance suite runs against both MemoryStore and on-disk SQLite.
A SQLite test injects a failure after row mutation and verifies the previous committed image.
Both backends exercise caller-driven restore after an aborted delivery through the same test
helper.
The SQLite variant restores and continues in a fresh process.

```sh
out=$(mktemp -d)
python3 "$gate" run "$out/primitives" --primitives
python3 "$gate" verify "$out/primitives" --primitives
rust/engine/spec/specgraph trace IH-NATIVE-CHECKPOINT-1
python3 "$gate" impact rust/engine/ironhorse-vm/src/interp/delivery.rs
```

The [primitive vectors](../../spec/registries/native-primitive-vectors.md) define the
contract evidence.
These maintained controls produce provisional observations for independent review.

## Worker and boot bundle integration

The [recovery recipe](recipes/worker-recovery.json) supplements the engine inventory with
the supervised Rust executable and the host code that publishes and reopens its heap.
The audit checks every Rust source in the worker's `src/`, both generated bundle names,
and unique source and test anchors for every recovery requirement.
The [worker check](../../spec/README.md#trace-the-crash-recovery-path) additionally builds
and checks the bundle contents and exercises both sides of an interrupted publication.
The native inventory now also owns the buffer mutation paths and the worker dependency lock.
Its historical baseline is unchanged.
The recovery check records provisional observations under a single-writer crash model.
It compares numbered batches across repeated daemon restarts, injects host file
errors and reopens reconstructed SQLite images.
The [partial WAL write test](test_worker_io.py) sets a Unix file-size limit only in
the failing worker and reopens its heap in a fresh worker with ordinary limits.
The [test VFS](../../../thixotrope-ironhorse-worker/tests/sqlite-fault/sqlite-fault.c)
returns a sync error or exits the test worker after a complete WAL commit frame.
The file and directory syncs on resume have separate Rust error controls.
The same VFS counts reads in the [worker wake comparison](test_worker_reads.py).
The [resume checker](test_worker_resume.py) uses the regular release binary to compare
delivery and budget outcomes across the two readers and to trigger a missing extent
during execution.
Run the [virtual interruption test](virtual-power.md) separately to discard the
guest kernel's page cache and remount the same disk.
The ordinary suite covers initial rename, promotion and destination journal recovery.
The separate probe suite interrupts SQLite on both sides of WAL sync and after
the first main page write in both the initial fold and a fold following journal
trimming.
Use `rust/engine/spec/specgraph trace IH-RECOVERY-FOLD-1` to locate the latter path.
The [write comparison](device-writes.md) uses a dedicated guest volume to measure
quiet intervals and whole wake and sleep cycles at two retained heap sizes.
The [pending flush trial](virtual-power.md#pending-wal-flush) stops a guest
while the worker is blocked in WAL sync and compares it with a released control.
The [physical power loss check](../../spec/holes/worker-recovery-power-loss.md) remains open.
