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

# Modifier parsing stops work after a refused charge

S37 looked for the colon before charging the first constituent.
The 18-check suite missed the scan when the callback refused immediately.
S47 (audit F01) scanned the removal run before charging it.
It passed the 20-check suite, which tested work on refusal at the first constituent.
S55 and S56 scanned the tail after the callback refused the minus or colon charge.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the results.

## Resolution

[check/adv-modifier-work.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-work.rs)
runs `adv-modifier-work::a_refused_first_consume_does_not_scan_later_constituents`.
The check compares a short opener with 4,194,304 addition letters followed by a colon.
Both must stop after one charge and return the same refusal. Repeated timing batches
exercise whether the work scales with the unconsumed input.

[check/adv-modifier-work-states.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-work-states.rs)
runs `adv-modifier-work-states::refusal_stops_recognition_in_either_list`.
It compares short and long tails at the start and within additions and removals,
including refusal after a cross-list overlap.
Each call must return the refusal with exactly one failed charge.

[check/adv-modifier-terminal-work.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-terminal-work.rs)
runs `adv-modifier-terminal-work::refusing_minus_or_colon_leaves_the_rest_of_the_slice_unread`.
The check compares short and long tails after a refused minus or colon charge and
requires the same charge error and count.
