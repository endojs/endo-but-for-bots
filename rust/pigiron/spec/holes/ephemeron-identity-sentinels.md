---
id: ephemeron-identity-sentinels
kind: hole
about: [EPHMARK-EPOCH-1, EPHMARK-ROOTS-1, EPHMARK-STRONG-1, EPHMARK-ACTIVATE-1, EPHMARK-RETRY-1, EPHMARK-BUDGET-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [ephemeron-mark]
evidence: [spec/holes/evidence/ephemeron-mark/identity-sentinel-faults.json, spec/holes/evidence/ephemeron-mark/identity-sentinel-checks.txt, gen/ephemeron-mark/check/adv-identity-sentinels.rs]
---

# Minimum and maximum identities in marking ranges and installs

Seven faults survived the preceding 21-check suite.
X01, X02, and X03 treated the largest root, edge target, and incident row as exhaustion.
X05 reserved the all-ones snapshot identifier during install.
X06, X07, and X08 discarded the exclusive bound in each range when it was the largest identifier.

## Resolution

`adv-identity-sentinels::boundary_identifiers_are_records_and_exclusive_bounds`
in `gen/ephemeron-mark/check/adv-identity-sentinels.rs` uses the smallest and largest
identifiers to verify root, edge, incidence, and pending selection and the resulting installs.
A faulty adapter then returns the bound itself as a successor in each ordered range.
The check verifies rejection before any mark probe or install and the exact charged work.
It catches all seven missed faults.
