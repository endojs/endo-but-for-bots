---
id: intrinsic-manifest-v4-own-lookup
kind: hole
about: [INTRINSIC-V4-SHAPE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v4]
evidence: [spec/holes/evidence/intrinsic-manifest-v4/before-port.json, spec/holes/evidence/intrinsic-manifest-v4/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v4/adv-exact-metadata-queries.rs]
---

# Own string and symbol key lookup

The shape requirement specifies exact UTF-16 and symbol identity lookup and returns None for inherited or absent keys.
The original suite accepted the following changes identified in the
[independent comparison](evidence/intrinsic-manifest-v4/report.md).

AV4S13, AV4S14, AV4S15, AV4S17, AV4S18, AV4S19, AV4S20, AV4S21, AV4S22, AV4S23, AV4S24.

## Ruling

Each change alters an observable query result required by the
[v4 public contract](../nodes/intrinsic-manifest-v4.md).
Retain the independent comparisons for these queries as executable checks.

## Resolution

The [ported checks](../../gen/intrinsic-manifest-v4/check/adv-exact-metadata-queries.rs)
passed on the original unit. The [full campaign](../../gen/intrinsic-manifest-v4/mutation.json)
rejected every listed alternative.
