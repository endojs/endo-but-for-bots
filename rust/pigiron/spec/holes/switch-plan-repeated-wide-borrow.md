---
id: switch-plan-repeated-wide-borrow
kind: hole
about: [SWITCH-PLAN-LAYOUT-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [switch-plan]
---

# Repeated borrows after the input is dropped

The [original mutation report](evidence/switch-plan/before-port.txt) recorded S46 as surviving.
S46 substitutes an empty slice on later large-plan borrows.

## Resolution

The [paired replay](evidence/switch-plan/paired-replay.txt) shows the independent assertion succeeding
on the original and failing on S46.
The retained check is
[`adv-wide-switch-plan::each_owned_plan_can_be_borrowed_repeatedly_after_its_input_drops`](../../gen/switch-plan/check/adv-wide-switch-plan.rs).
