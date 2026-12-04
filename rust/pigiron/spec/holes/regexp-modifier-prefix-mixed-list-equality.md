---
id: regexp-modifier-prefix-mixed-list-equality
kind: hole
about: [REMOD-SCOPE-1]
found-by: adversary-checks
class: check-gap
evidence: [spec/holes/evidence/regexp-modifier-prefix/replay.md]
status: resolved
applied: [regexp-modifier-prefix]
---

# Modifier equality follows the logical flag update

S06 retained the first removal and S07 retained the first addition in the owned update.
Both mutants passed the original checks despite exposing authored list order through equality.
S11 discarded update direction, and S12 retained ordering in removal-only lists.
Both passed the first expanded suite.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the results.

## Resolution

[check/adv-modifier-boundaries.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-boundaries.rs)
runs `adv-modifier-boundaries::equivalent_mixed_lists_have_equal_updates`.
The test compares the updates from `i-ms:` and `i-sm:`, then from `im-s:` and `mi-s:`.

[check/adv-modifier-contract.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-contract.rs)
runs `adv-modifier-contract::logical_updates_and_prefix_offsets_determine_equality`.
Across 63 authored spellings, it checks modifier equality against the updates on all eight
inherited flag triples and prefix equality against those updates and the body offset.
