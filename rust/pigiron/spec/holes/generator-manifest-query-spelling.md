---
id: generator-manifest-query-spelling
kind: hole
about: [INTRINSIC-V13-ID-1, INTRINSIC-V13-SHAPE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v13]
evidence: [spec/holes/evidence/intrinsic-manifest-v13/before-port.tsv, spec/holes/evidence/intrinsic-manifest-v13/after-port-targeted.json, spec/holes/evidence/intrinsic-manifest-v13/isolated-cargo.json, gen/intrinsic-manifest-v13/check/adv-exact-query-boundaries.rs, gen/intrinsic-manifest-v13/mutation.json]
---

# Generator manifest query spellings

Seven executable mutants accepted alternate spellings for intrinsic IDs, string property
keys, well-known symbols or protected names.
Each variant survived the original eight checks.
The independent witness distinguished all seven from the implementation on native Rust
and WASI. Two other survivors preserve the fixed predecessor table.
Its own descriptors are all nonconfigurable and its global recipes are all nonwritable.
The [pre-port comparison](evidence/intrinsic-manifest-v13/before-port.tsv) records the
individual outcomes.

## Resolution

The [four ported checks](../../gen/intrinsic-manifest-v13/check/adv-exact-query-boundaries.rs)
rejected each alternate spelling on the native Rust target.
The [full replay](../../gen/intrinsic-manifest-v13/mutation.json) killed 48 of the 50 mutants.
The remaining two reproduce the fixed predecessor descriptors described above.
All twelve checks passed in the [isolated frozen Cargo build](evidence/intrinsic-manifest-v13/isolated-cargo.json).
