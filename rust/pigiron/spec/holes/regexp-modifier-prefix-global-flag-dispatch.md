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

# Global-only flags decline modifier dispatch

S03 extended modifier dispatch to the global-only letters `d`, `g`, `u`, `v` and `y`.
The original checks missed the mistaken dispatch.
The [mutation replay](evidence/regexp-modifier-prefix/replay.md) records the failure.

## Resolution

[check/adv-modifier-boundaries.rs](../../gen/regexp-modifier-prefix/check/adv-modifier-boundaries.rs)
runs `adv-modifier-boundaries::global_only_flags_decline_without_charging`.
For each global-only letter followed by a colon, the test requires `Ok(None)` and zero charges.
