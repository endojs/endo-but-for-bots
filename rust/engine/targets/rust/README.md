# Rust graph target

This target adapts the Rust target from the PigIron comparison.
It uses Rust 1.91.1 and stand-alone Cargo crates for any future generated units.
The generated crate names use the `ironhorse-` prefix.

Text requirement trace and reverse file trace also read the retained native ownership map
and recipe.
Those entries identify existing production paths and inherited checks.
The native integration gate validates and runs them under its own evidence rules.

Before adding a generated node, add the workflow's traceability constraint and the
[Rust unit constraint](constraints/rust-unit.md) to the spec graph and scope both to
the generated nodes.
Use the target commands `rust-manifest`, `rust-lockfile` and `rust-inputs` to prepare an
isolated unit.
Use the pinned workflow's check and lock process for its generated implementation and
checks.
