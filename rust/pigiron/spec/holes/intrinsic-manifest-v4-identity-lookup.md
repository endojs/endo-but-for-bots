---
id: intrinsic-manifest-v4-identity-lookup
kind: hole
about: [INTRINSIC-V4-ID-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v4]
evidence: [spec/holes/evidence/intrinsic-manifest-v4/before-port.json, spec/holes/evidence/intrinsic-manifest-v4/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v4/adv-exact-metadata-queries.rs]
---

# Canonical intrinsic names

The ID requirement compares UTF-8 names exactly.
The original suite accepted the following changes identified in the
[independent comparison](evidence/intrinsic-manifest-v4/report.md).

AV4S02, AV4S03, AV4S06, AV4S08.

## Ruling

Each change alters an observable query result required by the
[v4 public contract](../nodes/intrinsic-manifest-v4.md).
Retain the independent comparisons for these queries as executable checks.

## Resolution

The [ported checks](../../gen/intrinsic-manifest-v4/check/adv-exact-metadata-queries.rs)
passed on the original unit. The [full campaign](../../gen/intrinsic-manifest-v4/mutation.json)
rejected every listed alternative.
