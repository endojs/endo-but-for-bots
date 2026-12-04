---
id: regexp-modifier-prefix-delimiter-lookalikes
kind: hole
about: [REMOD-SYNTAX-1, REMOD-CHARGE-1]
found-by: adversary-checks
class: check-gap
evidence: [spec/holes/evidence/regexp-modifier-prefix/replay.md]
status: resolved
applied: [regexp-modifier-prefix]
---

# Modifier delimiters require exact ASCII

S04 accepted U+2212 as a minus and S05 accepted U+FF1A as a colon.
Both mutants passed the original checks despite charging for a mismatching element.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the failure.

## Resolution

[check/adv-modifier-boundaries.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-boundaries.rs)
runs `adv-modifier-boundaries::delimiter_lookalikes_are_left_unconsumed`.
For each lookalike after `i`, the test requires `Pattern` and exactly one charge.
