---
id: regexp-modifier-prefix-body-nul
kind: hole
about: [REMOD-SYNTAX-1, REMOD-CHARGE-1, REMOD-WORK-1]
found-by: adversary-checks
class: check-gap
evidence: [spec/holes/evidence/regexp-modifier-prefix/replay.md]
status: resolved
applied: [regexp-modifier-prefix]
---

# Modifier prefix parsing stops before the body

S08 scanned the child suffix and rejected an opener when the body contained a NUL.
The original checks missed that dependency on the body.
S33 rejected a valid opener when a slash followed the colon.
It passed the 16-check suite.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the results.

## Resolution

[check/adv-modifier-boundaries.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-boundaries.rs)
runs `adv-modifier-boundaries::opener_ends_before_a_nul_in_the_body`.
For `i:` followed by NUL, the test requires success with `body_start == 2` and two charges.

[check/adv-modifier-extended-boundaries.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-extended-boundaries.rs)
runs `adv-modifier-extended-boundaries::opener_accepts_a_slash_as_the_first_body_element`.
For `i:` followed by a slash, the test requires success with `body_start == 2`
and exactly two charges.
