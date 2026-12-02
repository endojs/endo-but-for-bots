---
id: fuel-word-boundaries
kind: hole
about: [BALANCE-DEBIT-1, BALANCE-REFUSE-1]
found-by: adversary-checks
class: check-gap
status: open
---

# Zero charges, refusal state and the 32-bit boundary

Five semantic changes survived the first blind checks.
Two changed success on a zero or word-sized charge.
Three changed a refusal on an empty balance, a charge just above a 32-bit balance,
or the preserved balance after a failed charge.
All five violate the existing debit/refusal requirements.

## Resolution

Accept the check-gap finding. Port the two adversarial boundary tests separately from
the blind suite and rerun the recorded semantic mutations.
The remaining six survivors produced equivalent behavior under the two requirements.
[Boundary tests](evidence/fuel-balance/adv-fuel-boundaries.rs)
and [semantic mutations](evidence/fuel-balance/semantic-mutants.json) record the exact cases.
