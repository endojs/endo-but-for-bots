---
id: regexp-frontend-largest-surrogate-pair
kind: hole
about: [REFRONT-ESCAPE-1, REFRONT-NORMAL-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-frontend]
---

# The highest escaped surrogate pair yields U+10FFFF

A changed bound excluded a valid endpoint while combining two four-digit escapes.
It passed the [initial native checks](evidence/regexp-frontend/initial-mutation.txt).

## Resolution

The held-out probe `highest_paired_surrogate_projects_as_one_literal` now runs in the
[archived native Rust checks](evidence/regexp-frontend/adv-edges.rs).
The [native replay](evidence/regexp-frontend/final-mutation.txt) records its result.
The [Cargo receipt](evidence/regexp-frontend/native-cargo-receipt.json) identifies the
reviewed matcher, toolchain and featureless native build.
