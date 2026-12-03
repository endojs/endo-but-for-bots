---
id: regexp-frontend-equal-class-range
kind: hole
about: [REFRONT-CLASS-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-frontend]
---

# Equal range endpoints are valid

A changed endpoint comparison rejected the singleton range `[a-a]`.
It passed the [initial native checks](evidence/regexp-frontend/initial-mutation.txt).

## Resolution

The held-out probe `equal_class_range_is_admitted` now runs in the
[archived native Rust checks](evidence/regexp-frontend/adv-edges.rs).
The [native replay](evidence/regexp-frontend/final-mutation.txt) records its result.
The [Cargo receipt](evidence/regexp-frontend/native-cargo-receipt.json) identifies the
reviewed matcher, toolchain and featureless native build.
