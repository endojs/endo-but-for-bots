---
id: regexp-modifier-prefix-work-before-first-charge
kind: hole
about: [REMOD-CHARGE-1, REMOD-WORK-1]
found-by: adversary-checks
class: check-gap
evidence: [spec/holes/evidence/regexp-modifier-prefix/replay.md]
status: resolved
applied: [regexp-modifier-prefix]
---

# Modifier parsing stops work after the first refused charge

S37 looked for the colon before charging the first constituent.
The 18-check suite missed the scan when the callback refused immediately.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the results.

## Resolution

[check/adv-modifier-work.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-work.rs)
runs `adv-modifier-work::a_refused_first_consume_does_not_scan_later_constituents`.
The check compares a short opener with 4,194,304 addition letters followed by a colon.
Both must stop after one charge and return the same refusal. Repeated timing batches
exercise whether the work scales with the unconsumed input.
