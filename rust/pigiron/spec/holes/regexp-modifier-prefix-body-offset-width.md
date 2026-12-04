---
id: regexp-modifier-prefix-body-offset-width
kind: hole
about: [REMOD-SYNTAX-1, REMOD-EARLY-1, REMOD-CHARGE-1, REMOD-WORK-1]
found-by: adversary-checks
class: check-gap
evidence: [spec/holes/evidence/regexp-modifier-prefix/replay.md]
status: resolved
applied: [regexp-modifier-prefix]
---

# The child offset stays relative to the modifier opener

S30 narrowed both slice lengths to 16 bits before subtracting them.
It passed the 13-check suite while reporting the wrong offset at a length boundary.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the results.

## Resolution

[check/adv-modifier-state-and-callback.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-state-and-callback.rs)
runs `adv-modifier-state-and-callback::offset_is_relative_to_the_opener_across_compact_word_boundaries`.
Two valid openers are followed by opaque suffixes around the 8- and 16-bit length boundaries.
The test checks the exact opener-relative body offset and charge outcomes at every budget.
