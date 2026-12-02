---
id: switch-plan-constant-auxiliary-storage
kind: hole
about: [SWITCH-PLAN-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [switch-plan]
---

# Constant auxiliary storage during plan construction

S15 clones the clause slice, and S16 stages case indices in a separate vector.
Both variants survived the [wide-only mutation replay](evidence/switch-plan/wide-port-replay.txt).

## Resolution

The [paired probe](evidence/switch-plan/paired-replay.txt) verifies that the original succeeds
for 131,072 cases at 70 WebAssembly pages and for 65,536 cases at 45 pages.
S15 and S16 respectively trap in the Rust allocation error handler under those limits.
The retained checks are
[`adv-switch-plan-resources::plans_within_a_budget_that_cannot_hold_an_input_clone`](../../gen/switch-plan/check/adv-switch-plan-resources.rs)
and [`adv-switch-plan-resources::plans_within_a_budget_that_cannot_hold_staged_case_indices`](../../gen/switch-plan/check/adv-switch-plan-resources.rs).
