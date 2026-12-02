---
id: intrinsic-manifest-v4-global-lookup
kind: hole
about: [INTRINSIC-V4-GLOBALS-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v4]
evidence: [spec/holes/evidence/intrinsic-manifest-v4/before-port.json, spec/holes/evidence/intrinsic-manifest-v4/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v4/adv-exact-metadata-queries.rs]
---

# Inherited symbol and protected name queries

The globals requirement preserves all v3 protected names and well-known symbol identities. The predecessor contract specifies exact symbol names.
The original suite accepted the following changes identified in the
[independent comparison](evidence/intrinsic-manifest-v4/report.md).

AV4S35, AV4S36, AV4S37, AV4S38, AV4S39, AV4S42.

## Ruling

Each change alters an observable query result required by the
[v4 public contract](../nodes/intrinsic-manifest-v4.md).
Retain the independent comparisons for these queries as executable checks.

## Resolution

The [ported checks](../../gen/intrinsic-manifest-v4/check/adv-exact-metadata-queries.rs)
passed on the original unit. The [full campaign](../../gen/intrinsic-manifest-v4/mutation.json)
rejected every listed alternative.
