---
id: regexp-frontend-escaped-slash-delimiter
kind: hole
about: [REFRONT-LEX-1, REFRONT-GOAL-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-frontend]
---

# A backslash can escape another backslash

A scanner change kept escape mode after consuming an escaped backslash, hiding the actual closing slash.
It passed the [initial native checks](evidence/regexp-frontend/initial-mutation.txt).

## Resolution

The held-out probe `escaped_backslash_leaves_closing_slash_unescaped` now runs in the
[archived native Rust checks](evidence/regexp-frontend/adv-edges.rs).
The [native replay](evidence/regexp-frontend/final-mutation.txt) records its result.
The [Cargo receipt](evidence/regexp-frontend/native-cargo-receipt.json) identifies the
reviewed matcher, toolchain and featureless native build.
