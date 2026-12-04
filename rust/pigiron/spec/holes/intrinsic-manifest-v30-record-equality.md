---
id: intrinsic-manifest-v30-record-equality
kind: hole
about: [intrinsic-manifest-v30]
found-by: adversary-checks
class: decision
status: open
evidence: [spec/holes/evidence/intrinsic-manifest-v30/round42-faults.json]
---

# Equality of public Rust manifest records

The contract requires Eq and PartialEq for six public Rust record and value types.
It specifies the fields a caller can read, but leaves their participation in equality
implicit.
For example, two Data properties with the same value and different writable flags
can compare equal under a payload-only comparison, or unequal under fieldwise equality.
Fault variants R42S50 through R42S55 distinguish these readings for each type.

## Resolution

The owner can require fieldwise equality for the trusted Rust API, including ordered
slice contents, or leave the equality relation outside the promised observations.
Both choices preserve the guest's property descriptors.
