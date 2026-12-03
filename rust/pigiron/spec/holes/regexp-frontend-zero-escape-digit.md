---
id: regexp-frontend-zero-escape-digit
kind: hole
about: [REFRONT-ESCAPE-1, REFRONT-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-frontend]
---

# A zero escape rejects a following decimal digit

A change restricted the check to octal digits, accepting an illegal escape before 8.
It passed the [initial native checks](evidence/regexp-frontend/initial-mutation.txt).

## Resolution

The held-out probe `zero_escape_followed_by_eight_fails_after_zero` now runs in the
[archived native Rust checks](evidence/regexp-frontend/adv-edges.rs).
The [native replay](evidence/regexp-frontend/final-mutation.txt) records its result.
The [Cargo receipt](evidence/regexp-frontend/native-cargo-receipt.json) identifies the
reviewed matcher, toolchain and featureless native build.
