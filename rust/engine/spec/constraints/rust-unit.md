---
id: rust-unit
kind: constraint
scope: [checkpoint-policy]
targets: [rust]
---

# Generated Rust units

- **RUST-UNIT-1** — Compile the generated library and independent Cargo test target with
  the recorded compiler and lockfile. Forbid unsafe code at the root of each crate.
  Allow only declared generated Rust path dependencies and the default, featureless profile.
- **RUST-UNIT-2** — Record the digest of the scoped graph inputs in the unit.
  Check the digest before accepting its evidence, including hashes of the implementation
  and reviewed lock of each generated dependency.
