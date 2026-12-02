---
id: rust-unit
kind: constraint
scope: all
targets: [rust]
---

# Isolated Rust units

- **RUST-UNIT-1** — Compile the generated leaf library and independent Cargo test target with
  the recorded compiler and lockfile. Forbid unsafe code at the root of each crate.
  The current profile has no dependencies or feature switches.
- **RUST-UNIT-2** — Record the digest of the scoped graph inputs in the unit.
  Check the digest before accepting its evidence.
