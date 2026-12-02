---
id: switch-plan-validation-before-reservation
kind: hole
about: [SWITCH-PLAN-INPUT-1, SWITCH-PLAN-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [switch-plan]
---

# Duplicate validation before output reservation

S14 reserves linear staging storage before checking for duplicate defaults.
The [wide-only mutation replay](evidence/switch-plan/wide-port-replay.txt) accepted this behavior when
that reservation succeeded.

## Resolution

At 20 WebAssembly pages, the [paired probe](evidence/switch-plan/paired-replay.txt) verifies that
the original detects the second leading default at index 1 in a 65,536-clause input.
S14 first attempts to reserve staging storage and returns `Capacity`.
The retained check is
[`adv-switch-plan-resources::reports_duplicate_default_when_output_allocation_would_fail`](../../gen/switch-plan/check/adv-switch-plan-resources.rs).
