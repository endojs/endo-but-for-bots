---
id: switch-plan-wide-duplicate-default
kind: hole
about: [SWITCH-PLAN-INPUT-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [switch-plan]
---

# Second default beyond the small-index boundary

The [original mutation report](evidence/switch-plan/before-port.txt) recorded S06 and S08 as surviving.
S06 stops validation before the second default, and S08 returns `Capacity` before
duplicate validation at this length.

## Resolution

The [paired replay](evidence/switch-plan/paired-replay.txt) shows the independent assertion succeeding
on the original and failing on both variants.
The retained check is
[`adv-wide-switch-plan::reports_second_default_past_the_small_index_boundary`](../../gen/switch-plan/check/adv-wide-switch-plan.rs).
