---
id: switch-plan-fallible-reservation
kind: hole
about: [SWITCH-PLAN-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [switch-plan]
---

# Reserve the full output before the first write

S13 relies on push-time growth after a zero-sized fallible reservation.
S43 writes the first step before reserving the full output.
Both survived the [wide-only mutation replay](evidence/switch-plan/wide-port-replay.txt).

## Resolution

The [paired probe](evidence/switch-plan/paired-replay.txt) verifies that the original returns `Capacity`
for 65,536 cases at 20 WebAssembly pages and for empty input at 18 pages.
Under the same limits S13 and S43 trap in the Rust allocation error handler.
The retained checks are
[`adv-switch-plan-resources::reservation_failure_returns_capacity_for_a_large_plan`](../../gen/switch-plan/check/adv-switch-plan-resources.rs)
and [`adv-switch-plan-resources::reserves_before_the_first_output_write`](../../gen/switch-plan/check/adv-switch-plan-resources.rs).
