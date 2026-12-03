---
id: intrinsic-manifest-v28-inherited-queries
kind: hole
about: [INTRINSIC-JSON-LIFT-1, INTRINSIC-JSON-QUERY-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v28]
evidence: [spec/holes/evidence/intrinsic-manifest-v28/original-mutation.json, spec/holes/evidence/intrinsic-manifest-v28/semantic-mutants.json, gen/intrinsic-manifest-v28/check/checks.rs, gen/intrinsic-manifest-v28/mutation.json]
---

# Own descriptor queries on lifted identities

The original checks compared the ordered own descriptor lists on all 231 lifted
objects, but only required positive own lookups on the three new objects.
Two separate mutations kept the lists intact and returned no descriptors from
either String or Symbol lookup on a lifted identity.

## Resolution

The new check queries every inherited own row on the corresponding v28 identity.
It compares the complete descriptor, including data and accessor references.
It also checks every well-known Symbol on every inherited object against v27,
including absent rows.
Each of the two materialized mutations fails the new check.
