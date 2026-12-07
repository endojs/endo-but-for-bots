# IronHorse native integration

The [ownership inventory](ownership.json) covers workspace and toolchain files, production
`src/` and `csrc/` trees, `Cargo.toml` files and build scripts for IronHorse's engine crates,
XS oracle and SQLite adapter, plus the Endo adapter and its crate wiring.
It records each inherited production file at `372e6adc087e4ca66700caa6380001a5b6cffc73`.
An owned path names the responsible component and the requirements to review.
The audit checks the canonical baseline digest and fails for removed paths, unowned additions,
changed inherited files and missing smoke mappings.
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
python3 "$gate" impact rust/engine/ironhorse-vm/src/interp/property/integrity.rs
```

Impact combines the pinned graph's dependent traversal with the
[recipe](recipes/uint8array-harden.json) and ownership inventory.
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

## Record the native pilot

The pilot runs three opt-in release tests with deterministic consensus mode and
`native-view-harden`.
The SQLite small and large cases check guest observations, persistence and replay.
The VM library case checks indexed operations over the size and population matrix.
The observation retains successful test output and the hashes of both SQLite test source files.

```sh
out=$(mktemp -d)
python3 "$gate" run "$out/pilot" --pilot
python3 "$gate" verify "$out/pilot" --pilot
```

These runs record provisional pilot observations.
Independent review and the other open obligations still govern acceptance.

## Record native delivery controls

The [delivery recipe](recipes/native-delivery.json) maps the accounting, delivery and
publication requirements to candidate Endo, VM, memory-store and SQLite tests.
The evidence verifier checks the same source, toolchain, features, logs and executables
used during each test.
Among the delivery controls, only the consumer transaction crash test enables
`publication-test-hooks`.
It suspends a child on either side of a real SQLite commit and the parent kills it.
Ordinary delivery builds omit the hook.
The Map recipe enables it for the mutable writer fault and the cursor and reference
reply-loss controls.
The paired guest controls compare each input position, name, allowance and result between
memory and SQLite, including after closing and reopening the database.

The [Promise reaction vector](fixtures/native-reaction-work/worksheet.md) compares the
frozen raw and whole prices for one reaction after a script throws.
The test checks the exact and one-short budgets, silent publication and private replay
on both stores, including resume from the published seed and reopen after publication.
The checker binds the three strict scripts and the independent price predictions.

Seven checks cover the separate [S1 trial](../../spec/registries/native-sort-s1.md).
The checker binds the original [witness packet](fixtures/native-sort-s1/README.md)
and the independently submitted module.
Three VM tests inspect native prices, work and scratch occupancy, and four consumer checks
cover prices, coercions, catalog mismatch and private replay.
The [T1 TypedArray trial](evidence/m3/typed-sort/t1.md) adds five consumer
checks, five direct VM checks, and a lazy extent write check.
The checker pins the independent sort oracle and the trial schedule.
Use the archived revision of this workflow when rechecking historical evidence.

The delivery and Map control input fingerprints include the four generated XS bundles linked by Endo
and the tracked compartment-mapper fixtures embedded in the Endo library test binary.
Keep those fixture files in a reduced checkout for M3 or M4.
Preflight checks their presence before invoking Cargo, and verification checks their bytes.
Generate those bundles using the commands from the [CI workflow](../../../../.github/workflows/ironhorse-spec.yml).

```sh
out=$(mktemp -d)
python3 "$gate" impact IH-DLV-WORK-1
python3 "$gate" impact rust/endo/src/ironhorse_delivery.rs
python3 "$gate" impact rust/endo/tests/ironhorse_delivery/checks.rs
rust/engine/spec/specgraph trace IH-PUB-ATOMIC-1
rust/engine/spec/specgraph trace rust/endo/tests/ironhorse_delivery/checks.rs
python3 "$gate" run "$out/delivery" --m3
python3 "$gate" verify "$out/delivery" --m3
```

These controls produce provisional integration observations.
The [review inventory](../../spec/registries/native-delivery-review.md) still governs packet
isolation, independent evidence and qualification.

## Record native Map controls

The [M4 controls recipe](recipes/native-map-controls.json) registers 103 exact VM, SQLite and
Endo cases for record isolation, staged edits and retry, compatibility and retained-edge tracing.
The object Map extension adds 20 cases, including six [paired guest checks][refs].
The sixteen fresh-process probes compare reads, edits and alias-only reopen on
1,024 and 1,000,000 entries with distinct object keys and values.
The parent audits the closed seed and independently checks each process's returned marker,
body reads, kind projections and checkpoint pages.
The cursor extension adds 26 cases to the earlier 57.
Seven paired guest checks use a [frozen packet](fixtures/native-map-cursor/README.md).
The release matrix runs fourteen fresh processes across two scales.
It measures creation, live reads, staged and committed gaps, clear, retirement and exhaustion.
The verifier checks each case, including exact ordered attempts and returned rows.
The earlier nine standalone Number edit controls use an indexed test source.
Sixteen controls cover the mutable Number publication profile, including writer failure,
lost reply, process exit on both sides of commit and ten fresh-process edit probes.
These probes count Map reads, writes and encoded row bytes separately from ordinary slots.
The clear debit scales with logical size even when no entry rows change.
The indexed publication controls include six paired independent checks, transaction faults
and a release-mode matrix with fourteen fresh probe processes.
The matrix checks cross-scale slot counts, fuel and selected records through publication.
It cannot certify the independent startup, SQLite pager or allocation budgets.
Generate the same four XS bundles as for the delivery gate before running this recipe.

[refs]: fixtures/native-map-reference/README.md
The gate fingerprints the checked inputs, build configuration, executable digests and logs.
Use the [pilot observation interface](../../spec/registries/native-map-pilot-harness.md)
for independent checks and the [M4 review ledger](../../spec/registries/native-map-review.md)
for the affected surfaces and retained controls.
The ownership inventory marks retained review paths and prospective source paths explicitly.
Promote a prospective source to production ownership when adding it.

```sh
python3 "$gate" impact IH-WAKE-POINT-1
python3 "$gate" impact rust/engine/ironhorse-vm/src/value.rs
rust/engine/spec/specgraph trace IH-WAKE-POINT-1
out=$(mktemp -d)
python3 "$gate" run "$out/map-controls" --m4
python3 "$gate" verify "$out/map-controls" --m4
```

## Run the independent numeric matrix

The [numeric pilot recipe](recipes/native-map-numeric-pilot.json) tracks the separate two-scale,
fresh-process Number lookup through built-in Map dispatch.
Follow the [runner instructions](map/RUN.md) to build the native fixture driver, supply the
private oracle key and create or reuse the fixed seeds.
Run [the probe runner](map/run.py), then submit the traces to [the independent checker](map/pilot.py).

```sh
native=rust/engine/targets/native
python3 -B "$native/map/run.py" "$exe" "$matrix_out" --seeds "$seeds" --secret "$oracle_key"
python3 -B "$native/map/pilot.py" check --matrix "$oracle_key" "$matrix_out"/trace-*.jsonl
```

The numeric matrix remains red and the exact Rust controls record provisional observations.
The complete [selective wake contract](../../spec/nodes/native-selective-wake.md) also requires
consumer-routed identity keys, a marker verified from the committed outbox and a cold read
of the same guest identity through an ordinary persisted guest root.
Release the completed session and close its backend leases before an independent reopen.
The consumer schedules the follow-up read through the ordinary delivery path.
Compare identity against a rooted alias and account for the follow-up read separately.
The follow-up performs zero Map searches.
External object-handle IDs, pin publication and their host crash-recovery protocol belong
to the consumer or OCapN. Engine-internal pins and leases continue to follow the existing
VM and store lifetime rules.
[Durable Map](../../spec/nodes/native-durable-map.md) has separate edit, iteration, publication,
tracing and compatibility witnesses.

## M5 strict literal pilot

Run the locked producer and compiler-free loader in separate build directories.
Keep the output outside the repository and use the same checkout for replay.

```sh
out=$(mktemp -d)
python3 -B rust/engine/targets/native/aot.py run "$out/literal"
python3 -B rust/engine/targets/native/aot.py verify "$out/literal"
```

This pilot covers literal admission, execution, source lookup and cross-wiring.
The [full trial](../../spec/registries/native-code-restart-review.md) still needs
general instruction verification and an integrated restart.
