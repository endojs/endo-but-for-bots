---
id: promise-job-field-preservation
kind: hole
about: [PROMISE-JOB-1, PROMISE-REGISTER-2, PROMISE-ENQUEUE-1, PROMISE-SETTLE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [promise-jobs]
---

# Independent identity fields retain their values through every job variant

Five alternatives revealed a shared weakness in the original fixtures.
A zero identity in one typed field could be mistaken for absence, rejection could be
mistaken for fulfillment, or a thenable compartment could lose its high word.

## Resolution

Use the [field-preservation matrix](evidence/promise-jobs/adv-job-field-preservation.rs)
to cover every job, action, option and completion variant.
The check varies identities independently over zero, one, the 32-bit boundary and the
largest u64. It checks the result against values constructed from the public contract.
Mutants T07, T08, T09, T11 and T12 each fail an assertion in the matrix.
All three tests in the `adv-job-field-preservation` integration target passed on the
unmodified code. The full 80-mutant run detected all five changes.
