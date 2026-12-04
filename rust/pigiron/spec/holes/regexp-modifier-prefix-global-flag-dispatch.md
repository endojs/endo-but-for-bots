---
id: regexp-modifier-prefix-global-flag-dispatch
kind: hole
about: [REMOD-DISPATCH-1]
found-by: adversary-checks
class: check-gap
evidence: [spec/holes/evidence/regexp-modifier-prefix/replay.md]
status: resolved
applied: [regexp-modifier-prefix]
---

# Modifier dispatch accepts only exact ASCII starters

S03 extended modifier dispatch to the global-only letters `d`, `g`, `u`, `v` and `y`.
S13 accepted the negative-lookahead marker as a modifier candidate.
S19 stripped a decoded U+FEFF before an otherwise valid modifier opener.
The original checks missed S03, the first expanded suite missed S13, and the second
expanded suite missed S19.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the results.

## Resolution

[check/adv-modifier-boundaries.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-boundaries.rs)
runs `adv-modifier-boundaries::global_only_flags_decline_without_charging`.
For each global-only letter followed by a colon, the test requires `Ok(None)` and zero charges.

[check/adv-modifier-contract.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-contract.rs)
runs `adv-modifier-contract::only_exact_ascii_modifier_starters_dispatch`.
It also checks all other ASCII elements, selected high-bit aliases, and ordinary group openers
for `Ok(None)` and zero charges.

[check/adv-modifier-domain-and-list-limits.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-domain-and-list-limits.rs)
runs `adv-modifier-domain-and-list-limits::only_modifier_starters_dispatch_across_the_decoded_domain`.
It tests every element through U+10FFFF, including surrogates, and selected larger
`u32` values.
Each nonstarter precedes a valid modifier opener, so skipping the element changes the result.
