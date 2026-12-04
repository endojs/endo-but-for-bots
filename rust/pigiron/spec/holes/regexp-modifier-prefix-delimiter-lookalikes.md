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

# Modifier letters and delimiters require exact ASCII

S04 accepted U+2212 as a minus and S05 accepted U+FF1A as a colon.
Both mutants passed the original checks despite charging for a mismatching element.
S25 narrowed a removal-list input element to 16 bits, and S26 skipped a space before a delimiter.
Both passed the 13-check suite.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the results.

## Resolution

[check/adv-modifier-boundaries.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-boundaries.rs)
runs `adv-modifier-boundaries::delimiter_lookalikes_are_left_unconsumed`.
For each lookalike after `i`, the test requires `Pattern` and exactly one charge.

[check/adv-modifier-state-and-callback.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-state-and-callback.rs)
runs `adv-modifier-state-and-callback::exact_terminals_at_each_list_and_delimiter_state`.
It checks decoded elements at seven parser states for every charge budget through the
constituent count, including the removal alias `[002D 00010069 003A]` and the space in `i :`.
