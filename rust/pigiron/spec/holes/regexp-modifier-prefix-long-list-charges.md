---
id: regexp-modifier-prefix-long-list-charges
kind: hole
about: [REMOD-SYNTAX-1, REMOD-EARLY-1, REMOD-CHARGE-1, REMOD-WORK-1]
found-by: adversary-checks
class: check-gap
evidence: [spec/holes/evidence/regexp-modifier-prefix/replay.md]
status: resolved
applied: [regexp-modifier-prefix]
---

# Long modifier lists pay every constituent before a pattern error

S22 capped the removal count at the eight-bit limit and reported a pattern error
before charging the colon.
It passed the 11-check suite, whose long-list vector exercised repeated additions.
S31 capped additions at 131,072 elements and returned a pattern error before the
colon charge for a longer list. It passed the 16-check suite.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the results.

## Resolution

[check/adv-modifier-domain-and-list-limits.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-domain-and-list-limits.rs)
runs `adv-modifier-domain-and-list-limits::long_lists_charge_all_constituents_before_pattern_error`.
It checks repeated additions and removals, alone and in mixed lists, at 255–257
and 65,535–65,537 letters.
For EOF, a mismatch, and a colon, it checks the exact charge count and that
a refused charge takes precedence over the pattern error.

[check/adv-modifier-extended-boundaries.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-extended-boundaries.rs)
runs `adv-modifier-extended-boundaries::long_additions_still_charge_the_colon_before_rejecting_repeats`.
After 131,073 repeated additions, refusal of the colon charge must return
`Charge(131_074)` on the 131,074th call.
