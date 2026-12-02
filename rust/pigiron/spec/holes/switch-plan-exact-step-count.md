---
id: switch-plan-exact-step-count
kind: hole
about: [SWITCH-PLAN-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [switch-plan]
---

# Exact output count before reservation

S12 computes a reservation count one too large for inputs with a default.
The [wide-only mutation replay](evidence/switch-plan/wide-port-replay.txt) accepted the resulting plan.

## Resolution

At 19 WebAssembly pages, the [paired probe](evidence/switch-plan/paired-replay.txt) verifies that
the original succeeds for 2,614 tags with a leading default and 72 live padding bytes.
S12 returns `Capacity` under the same conditions.
The retained check is
[`adv-switch-plan-resources::reserves_the_actual_step_count_with_a_default`](../../gen/switch-plan/check/adv-switch-plan-resources.rs).
