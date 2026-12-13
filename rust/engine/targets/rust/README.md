# Rust graph target

This target adapts the Rust target from the PigIron comparison.
It uses Rust 1.91.1 and stand-alone Cargo crates for generated units.
The generated crate names use the `ironhorse-` prefix.

Follow the [recovery walkthrough](../../spec/README.md#trace-the-crash-recovery-path)
to locate the implementation and tests for a requirement across crates and host packages.
The pinned workflow expands the graph and reads unit citations.
The [CLI adapter](../../spec/cli.ts) adds production callers and integration checks from
the audited recipes to requirement traces and impact reports.

The [checkpoint policy](../../spec/nodes/checkpoint-policy.md) is the first isolated unit.
When adding a unit, extend the scope of the graph's traceability and Rust unit constraints.
Use the target commands `rust-manifest`, `rust-lockfile` and `rust-inputs` to prepare it.
Use the pinned workflow's check and lock process and trace the production caller.
