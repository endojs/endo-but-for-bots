---
id: fuel-word-boundaries
kind: hole
about: [BALANCE-DEBIT-1, BALANCE-REFUSE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [fuel-balance]
---

# Zero charges, refusal state and the 32-bit boundary

Five semantic changes survived the first blind checks.
Two changed success on a zero or word-sized charge.
Three changed a refusal on an empty balance, a charge just above a 32-bit balance,
or the preserved balance after a failed charge.
All five violate the existing debit/refusal requirements.

## Resolution

The separate adversarial test target covers all five missed observations.
The second round also exercised omitted word borrow and a rounded floating-point comparator.
The remaining six survivors produced equivalent behavior under the two requirements.
[Boundary tests](evidence/fuel-balance/adv-fuel-boundaries.rs)
and [semantic mutations](evidence/fuel-balance/semantic-mutants.json) record the exact cases.
