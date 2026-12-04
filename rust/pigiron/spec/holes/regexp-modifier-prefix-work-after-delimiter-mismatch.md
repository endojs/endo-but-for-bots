---
id: regexp-modifier-prefix-work-after-delimiter-mismatch
kind: hole
about: [REMOD-SYNTAX-1, REMOD-WORK-1]
found-by: adversary-checks
class: check-gap
evidence: [spec/holes/evidence/regexp-modifier-prefix/replay.md]
status: resolved
applied: [regexp-modifier-prefix]
---

# A mismatching delimiter ends modifier recognition

S48 (audit F02) searched the remaining input for a colon after the required
delimiter had failed to match.
The 20-check suite missed the extra scan because the pattern error and charge count were unchanged.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the results.

## Resolution

[check/adv-modifier-work-states.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-work-states.rs)
runs `adv-modifier-work-states::mismatching_delimiter_ends_recognition_in_either_list`.
It compares short and long mismatching tails after additions, removals, and mixed lists.
Each case must return `Pattern` without charging the mismatch.
