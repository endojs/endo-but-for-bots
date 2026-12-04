---
id: regexp-modifier-prefix-work-after-colon
kind: hole
about: [REMOD-CHARGE-1, REMOD-WORK-1]
found-by: adversary-checks
class: check-gap
evidence: [spec/holes/evidence/regexp-modifier-prefix/replay.md]
status: resolved
applied: [regexp-modifier-prefix]
---

# Modifier prefix work stays independent of child length

S38 scanned the child suffix and S39 copied it into a scratch buffer.
Both passed the 18-check suite while doing work proportional to the child length.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the results.

## Resolution

[check/adv-modifier-work.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-work.rs)
runs `adv-modifier-work::child_suffix_length_does_not_affect_prefix_work`.
The check compares short and long opaque child suffixes following the same opener.
Both must return offset 2 after two charges. Repeated timing batches exercise whether
the work scales with the child length.
