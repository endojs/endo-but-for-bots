---
id: regexp-matcher-parse-and-repeat-bound
kind: hole
about: [REMATCH-PARSE-1, REMATCH-LIMIT-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-matcher]
---

# Deferred features and incomplete or wide programs

`adv-rm-defer-before-missing` and `adv-rm-defer-min-only` survived the original native suite.
See the [initial mutation results](evidence/regexp-matcher/initial-mutation.txt).

## Resolution

`visited_deferral_does_not_hide_a_missing_child` checks that a Deferred term cannot mask a missing right subtree.
`oversized_finite_maximum_defers_with_small_valid_minimum` checks the upper bound independently of the lower bound.
The [retained checks](../../gen/regexp-matcher/check/adv-public.rs) run in native Rust qualification.
