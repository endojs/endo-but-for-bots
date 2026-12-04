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

# Mixed modifier lists have order-independent equality

S06 retained the first removal and S07 retained the first addition in the owned update.
Both mutants passed the original checks despite exposing authored list order through equality.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the failure.

## Resolution

[check/adv-modifier-boundaries.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-boundaries.rs)
runs `adv-modifier-boundaries::equivalent_mixed_lists_have_equal_updates`.
The test compares the updates from `i-ms:` and `i-sm:`, then from `im-s:` and `mi-s:`.
