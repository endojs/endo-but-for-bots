# PigIron Rust target

Use this target with the pinned graph workflow in [PigIron's README](../../README.md).
It covers generated Rust libraries and their declared generated Rust dependencies.
The target builds the default, featureless configuration with Rust 1.91.1 in a temporary
copy of the unit and its transitive dependency crates.
Cargo verifies the recorded lockfiles in frozen mode.

| Unit path | Purpose |
| --- | --- |
| `Cargo.toml` | Write the output of `rust-manifest <unit>` |
| `Cargo.lock`, `compiler.txt` | Cargo dependency resolution and `rustc -vV` with its host line removed |
| `src/lib.rs` | Implementation with `// req: ID, ID` immediately above the implementing item or statement |
| `check/checks.rs` | Independent integration tests with literal citations |
| `check/adv-<topic>.rs` | Ported adversarial checks kept separate from blind checks |
| `check/inputs.sha256` | Reviewed graph-input digest |
| `lock.json`, `mutation.json` | Records written by the workflow |

The implementation and check crate roots both start with `#![forbid(unsafe_code)]`.
Each test has the following form.

```rust
// check: EXAMPLE-1
#[test]
fn returns_the_expected_value() -> Result<(), &'static str> {
    // Call the public unit contract and evaluate the specified behavior.
    let satisfied = actual_value == expected_value;
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
```

Use a top-level function and place its citation, attribute and signature on consecutive
lines.
Use the designated error only for a false behavioral verdict.
The target registers each `adv-*.rs` file as a separate Cargo integration-test target in
the scratch manifest. It matches each compiled artifact by target and source path, then
runs each exact cited test individually. The regular files use Cargo's default test
profile. Files named `adv-wide-*.rs` use a separate scratch profile at optimization level
2 with debug assertions disabled and integer overflow checks enabled.
Use this opt-in when a specified wide-domain boundary requires a bounded but long run.
Adversarial outcomes use the Cargo target and test
name (for example, `adv-boundary::refuses_excess`). The same function name may occur
in multiple files. Every check file starts with `#![forbid(unsafe_code)]`.
Ignored checks, missing tests, unexpected compiled tests, panics, aborts and incomplete
runs fail the evidence gate.
In `src/lib.rs`, `// req-none: ID — reason` records a requirement without an implementing
item.
Reviewers confirm that each citation attaches to the relevant item and that each test
actually decides the cited behavior.

## Path dependencies

List each directly imported generated Rust unit in the node's `depends:`.
`rust-manifest <unit>` emits the [manifest template](Cargo.toml.template) and exactly
those sibling path dependencies, in sorted order. A leaf has no dependency table.
The package name is `pigiron-<unit>`; Rust imports convert hyphens to underscores.
Write the output of `rust-lockfile <unit>` to the unit's `Cargo.lock` after its
generated source, manifest and reviewed dependency crates exist. The command resolves
Cargo's standalone lock offline in a temporary directory.
Review and lock dependencies in graph build order. The verifier stages only the declared
closure and requires each dependency's reviewed lock and matching files.

To consume a generated library from the outer Cargo workspace, add the generated crate
as a path dependency of the consumer. The outer workspace resolves its own lockfile.
The canonical generated manifests omit `[workspace]` so Cargo can resolve these nested
path packages from the outer workspace. The graph still accepts an exact legacy manifest
with its empty `[workspace]` section for an unconsumed unit. Regenerate that manifest
before wiring the unit into the outer workspace.

## Roles

Combine these addenda with the pinned [generic briefs](../../.specgraph/workflow/briefs/README.md).

| Role | Addendum |
| --- | --- |
| Coordinator | [coordinator](briefs/coordinator.md) |
| Spec author and reviser | [spec author](briefs/spec-author.md) |
| Implementer and selective implementer | [implementer](briefs/implementer.md) |
| Check writer and selective check writer | [check writer](briefs/check-writer.md) |
| Test porter | [test porter](briefs/port-tests.md) |
| Code and check adversaries | [adversaries](briefs/adversary-checks.md) |
| Adjudication reviewer | [adjudication](briefs/adjudication-review.md) |

## Evidence scope

The core records the generated source, checks, native node and dependency hashes in
`lock.json`. The target separately checks `check/inputs.sha256` against the current node,
applicable constraints, transitive node dependencies, linked decisions and upstream
records, associated source pins and the target implementation.
For every transitive generated dependency, the digest also includes its exact implementation
hash and reviewed `lock.json` hash. Changing only dependency source bytes invalidates the
dependency lock. Re-locking a regenerated dependency invalidates its consumers' old stamps.
Run the workflow's named `recheck <unit>` to detect the mismatched evidence, then review,
refresh `check/inputs.sha256` and re-lock the affected consumers in graph order, recording
the evidence refresh with `lock --regenerated "<reason>" <unit>` when the node is unchanged.
A dependency lock may be written successfully while the same command exits nonzero for
consumer evidence that still needs this refresh. The generic
workflow recheck writes dependency node hashes. The Rust stamp carries the additional
implementation and reviewed-lock hashes.
A digest mismatch appears in status notes and fails `check` and `lock`.
The pinned core can still label that unit `fresh` in its main status column when the only
change is a decision record. Read the Rust note and run the Rust check when auditing locks.
A decision is in scope when its typed `affects:` includes the unit, a relevant dependency or
an applicable constraint or requirement. Keep those links current.

The mutation capability changes simple comparison, assignment and boolean expressions.
It records genuine false test verdicts as kills. Reviewers inspect the generated mutations
and supply semantic alternatives to exercise behavior the mechanical operators cannot
reach. The target has no cross-generation comparison cases or benchmark runner.
Extending the profile to external dependencies, more Cargo target kinds, or feature matrices
requires corresponding Cargo isolation, test enumeration and evidence.
The rest of PigIron's crate remains subject to its own integration tests and safety review.

For direct Cargo diagnostics, set `CARGO_TARGET_DIR` to a scratch directory outside
`gen/`. The graph commands manage their own temporary build directories.
