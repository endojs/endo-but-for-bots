---
id: regexp-modifier-prefix-callback-reentry
kind: hole
about: [REMOD-DISPATCH-1, REMOD-SYNTAX-1, REMOD-CHARGE-1, REMOD-EARLY-1, REMOD-SCOPE-1]
found-by: adversary-checks
class: check-gap
evidence: [spec/holes/evidence/regexp-modifier-prefix/replay.md]
status: resolved
applied: [regexp-modifier-prefix]
---

# Charge callbacks can parse an independent modifier opener

S27 reserved thread-local parser state until the outer call returned.
The 13-check suite missed that a nested call from its callback returned a pattern error.
S49 allowed reentry but lost an in-progress flag mask across a callback.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the results.

## Resolution

[check/adv-modifier-state-and-callback.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-state-and-callback.rs)
runs `adv-modifier-state-and-callback::callback_can_parse_an_independent_prefix_before_returning`.
Each charge for `m:` parses `-s:` in three nested charges.
The outer parse either succeeds after two charges or stops after the first refusal with
the borrowed error payload.

[check/adv-modifier-reentrant-scope.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-reentrant-scope.rs)
runs `adv-modifier-reentrant-scope::nesting_a_parse_does_not_change_either_flag_update`.
A nested `-si:` parse runs at each charge of `im-s:`. The check compares each
returned update and verifies both offsets and charge counts.
