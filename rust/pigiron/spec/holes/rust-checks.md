---
id: rust-checks
kind: hole
about: [SPEC-TRACE-1, RUST-SAFE-1]
found-by: tool-builder
class: check-gap
status: open
---

# Rust graph checks cover isolated leaf units

The pinned workflow loads the project Rust target for generated leaf crates.
It compiles a featureless library and its independent Cargo integration test, reconciles
cited tests with the compiled inventory, and verifies a digest covering linked decisions,
applicable constraints, node text and dependency contracts.
The existing interface declarations remain readable using the TypeScript target.

## Resolution

Extend the Rust target before accepting graph units that depend on other Rust crates or
require more Cargo targets or feature configurations.
Record the exact dependency lock and every supported configuration.
Check each declared target and feature combination, with each cited test executed in at
least one configuration. Include an unsafe-code negative control behind an optional
feature when the profile supports it.

The leaf profile's controls exercise hand edits to locked source, removed, filtered and
ignored cited tests, aborts, unsafe Rust and changes to the text of linked decisions.
Broader PigIron integration still uses the crate's integration and safety checks.
