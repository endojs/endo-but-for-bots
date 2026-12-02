---
id: promise-queue-boundaries
kind: hole
about: [PROMISE-SETTLE-1, PROMISE-REGISTER-1, PROMISE-ENQUEUE-1, PROMISE-FANOUT-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [promise-jobs]
---

# Queue occupancy, repeat settlement and script preservation

A repeated settlement has no effect even when both the value and the polarity are identical.
Registration and enqueue accept counts on both sides of the 32-bit boundary.
A reaction or thenable job preserves its optional Script association at every identity width.
All seven mutants Q01, Q03–Q06, Q08 and Q09 compiled and failed a proposed additional check.

## Resolution

Port the [queue and settlement checks](evidence/promise-jobs/adv-additional-boundaries.rs)
and the [extended wide-index traversal](evidence/promise-jobs/adv-wide-fanout.rs).
The latter reaches the first index above the largest u32 and then checks exhaustion.
The [mutant definitions](evidence/promise-jobs/semantic-mutants.json) preserve the edits.
The 66-mutant rerun detected all seven changes.
The additional target runs `identical_settlement_retry_returns_no_fanout`,
`queue_crosses_the_low_word_capacity_boundary`, `enqueue_preserves_script_on_both_job_kinds`
and `retain_same_compartment_branches_at_wide_boundary`.
The wide target runs `fanout_includes_the_first_index_past_the_low_word_limit`.
