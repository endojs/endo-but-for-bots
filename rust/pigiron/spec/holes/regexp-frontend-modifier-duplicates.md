---
id: regexp-frontend-modifier-duplicates
kind: hole
about: [REFRONT-CONTROL-1, REFRONT-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-frontend]
---

# Duplicate disabled modifiers are invalid

A change validated duplicate enable flags while accepting a repeated flag in the disabled list.
It passed the [initial native checks](evidence/regexp-frontend/initial-mutation.txt).

## Resolution

The held-out probe `duplicate_disabled_modifiers_fail_after_colon` now runs in the
[archived native Rust checks](evidence/regexp-frontend/adv-edges.rs).
The [native replay](evidence/regexp-frontend/final-mutation.txt) records its result.
The [Cargo receipt](evidence/regexp-frontend/native-cargo-receipt.json) identifies the
reviewed matcher, toolchain and featureless native build.
