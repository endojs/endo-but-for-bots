---
id: promise-transition-boundaries
kind: hole
about: [PROMISE-REGISTER-1, PROMISE-SETTLE-1, PROMISE-JOB-1, PROMISE-FANOUT-1, PROMISE-ENQUEUE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [promise-jobs]
---

# Retained reactions, selected branches and wide fanout

Eight changes survived the first round, despite preserving the registration or settlement
shape exercised by the original checks. The missed observations include crossed actions
sharing a compartment, replacement of a settled value, identity zero and script propagation,
and truncation of reaction counters. Each violates a current observable requirement.

## Resolution

Port the [boundary checks](evidence/promise-jobs/adv-promise-boundaries.rs) and the
[full-width fanout traversal](evidence/promise-jobs/adv-wide-fanout.rs).
The latter runs the public transition four billion times in an optimized checked-arithmetic
build. It distinguishes an exact u64 cursor from one clamped at the 32-bit maximum.
The [mutations](evidence/promise-jobs/semantic-mutants.json) identify the original probes.

The [initial and post-port outcomes](evidence/promise-jobs/first-boundary-results.md)
identify all eight mutations detected in the 56-mutant rerun.
