---
id: policy-token-comparison
kind: hole
about: [IH-POLICY-REQUEST-1]
found-by: adversary-checks
class: check-gap
status: open
---

# Compare exact bytes across separate allocations

Two semantic mutations survived the initial seven checks.
The first compared pointer identities, and the second trimmed trailing ASCII spaces.
Both violate the complete string comparison required for a checkpoint.

## Resolution

Check a separately allocated equal token, one with an added trailing space and
one with an interior space for both values of close in every mode.
