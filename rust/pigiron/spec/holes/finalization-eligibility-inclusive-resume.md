---
id: finalization-eligibility-inclusive-resume
kind: hole
about: [ELIGORDER-RESUME-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [finalization-eligibility-order]
evidence: [gen/finalization-eligibility-order/check/checks.rs, gen/finalization-eligibility-order/mutation.json]
---

# Resume at the inclusive order boundary

The original vectors selected a cell exactly at the admission boundary but did not decode
the continuation for that hit.
Changing the decoder's boundary to exclusive survived the initial mutation run.

## Resolution

The independent check round-trips a continuation with its cursor equal to the admission
boundary and tests the next lookup from the restored state.
