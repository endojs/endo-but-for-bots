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
The original checks missed S03, and the first expanded suite still missed S13.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the results.

## Resolution

[check/adv-modifier-boundaries.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-boundaries.rs)
runs `adv-modifier-boundaries::global_only_flags_decline_without_charging`.
For each global-only letter followed by a colon, the test requires `Ok(None)` and zero charges.

[check/adv-modifier-contract.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-contract.rs)
runs `adv-modifier-contract::only_exact_ascii_modifier_starters_dispatch`.
It also checks all other ASCII elements, selected high-bit aliases, and ordinary group openers
for `Ok(None)` and zero charges.
