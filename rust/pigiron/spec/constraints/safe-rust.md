---
id: safe-rust
kind: constraint
scope: all
targets: [ts, rust]
---

# Rust safety boundary

- **RUST-SAFE-1** — Every PigIron Rust target, including adapters, generated Rust, build
  scripts, examples and tests, must forbid unsafe code at crate level or through workspace
  lint settings that the target inherits.
  The future build check compiles every supported target and feature configuration.
  A negative fixture adding an unsafe block must fail even when placed behind an optional feature.
- **RUST-BOUNDARY-1** — Record the origin and safety boundary of every dependency that will
  ship with the engine, including SQLite access, native linkage, and macro-generated code.
  Apply the reviewed in-process native SQLite exception in the dependency decision.
  A safe method signature alone supplies no evidence about its implementation.

The [dependency boundary](../decisions/dependency-safety.md) records the approval scope and required integration evidence.
