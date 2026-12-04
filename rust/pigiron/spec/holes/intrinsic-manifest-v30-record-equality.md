---
id: intrinsic-manifest-v30-record-equality
kind: hole
about: [INTRINSIC-OBJENUM-EQUALITY-1]
found-by: adversary-checks
class: decision
status: resolved
applied: [intrinsic-manifest-v30]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/round42-faults.json, gen/intrinsic-manifest-v30/check/adv-record-equality.rs]
---

# Equality of public Rust manifest records

The original contract required Eq and PartialEq for six public Rust record and value
types and left their participation in equality implicit.
Fault variants R42S50 through R42S55 distinguished the readings for each type.

## Resolution

The owner requires every field to match.
The [v30 contract](../nodes/intrinsic-manifest-v30.md) now specifies structural equality
for all six types, including enum payloads, descriptor flags and ordered slice contents.
Six independent Rust checks pass against the derived equality implementations.
Each of R42S50 through R42S55 compiled and failed the check for its corresponding type.
