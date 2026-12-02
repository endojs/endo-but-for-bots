---
id: typed-iterator-exact-lookups
kind: hole
about: [INTRINSIC-V15-ID-1, INTRINSIC-V15-SHAPE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v15]
evidence: [spec/holes/evidence/intrinsic-manifest-v15/before-port.json, spec/holes/evidence/intrinsic-manifest-v15/adv-exact-lookups.rs, spec/holes/evidence/intrinsic-manifest-v15/exact-port.json, spec/holes/evidence/intrinsic-manifest-v15/post-port.md, spec/holes/evidence/intrinsic-manifest-v15/isolated-cargo.json, gen/intrinsic-manifest-v15/mutation.json]
---

# Exact native identity and property lookups

Thirteen mutations passed the initial six native checks while accepting an alternate
identity, symbol, own property or protected name.
The four [native checks](evidence/intrinsic-manifest-v15/adv-exact-lookups.rs) exercise
those names against the public v15 interface.
All four passed on the original manifest.
The [first mutation run](evidence/intrinsic-manifest-v15/before-port.json) records
all 47 inputs and distinguishes the three equivalent changes and one invalid result.

## Resolution

The four checks were ported byte for byte into the native manifest suite.
All ten checks passed against the original manifest.
The combined suite killed all thirteen original gaps across 47 semantic inputs.
Three equivalent mutants survived, and S11 was invalid because the Rust target
could not obtain completed verdicts from two baseline checks on the reversed catalog.
The [post-port record](evidence/intrinsic-manifest-v15/post-port.md) links the
mutation results and the materialized S11 tool evidence.
