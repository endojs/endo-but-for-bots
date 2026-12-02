---
id: switch-plan-step-exhaustiveness
kind: hole
about: [switch-plan]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [switch-plan]
---

# Downstream exhaustive matching on the Step enum

The Contract defines a public, exhaustive `Step` enum.
S45 adds `Extension`, and the [wide-only mutation replay](evidence/switch-plan/wide-port-replay.txt)
records that the existing assertions pass.

## Resolution

The [downstream compiler witness](evidence/switch-plan/step-contract.rs) compiles against the
original and fails with E0004 for `Step::Extension` against the compiled mutant.
The [paired replay](evidence/switch-plan/paired-replay.txt) records both compiler exit statuses.
The retained check
[`adv-switch-plan-resources::step_enum_supports_downstream_exhaustive_matches`](../../gen/switch-plan/check/adv-switch-plan-resources.rs)
runs that consumer compilation in a subprocess.
The mutant library and the main suite compile, and the downstream E0004 becomes a
named assertion failure in the [port replay](evidence/switch-plan/port-replay.txt).
