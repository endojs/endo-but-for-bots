---
id: switch-plan-wide-mixed-addresses
kind: hole
about: [SWITCH-PLAN-WORK-1, SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-BODY-1, SWITCH-PLAN-LAYOUT-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [switch-plan]
---

# Full-width switch addresses with a default

The [original mutation report](evidence/switch-plan/before-port.txt) recorded S06, S07, S08, S18,
S19, S20, S24, S26, S35, S40, S44 and S46 as surviving.
These variants truncate validation, cap supported input, alter clause or target indices,
or omit required steps when the mixed plan is large.

## Resolution

The [paired replay](evidence/switch-plan/paired-replay.txt) shows the independent assertion succeeding
on the original and failing on all twelve variants.
The retained check is
[`adv-wide-switch-plan::keeps_full_width_mixed_addresses`](../../gen/switch-plan/check/adv-wide-switch-plan.rs).
