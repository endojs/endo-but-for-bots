---
id: intrinsic-v18-absent-scalar-slot
kind: hole
about: [INTRINSIC-V18-SHAPE-1]
found-by: adversary-checks
class: clarification
status: resolved
applied: [intrinsic-manifest-v18]
---

# Absence of a scalar slot is observable

The altered RegExp.prototype query obtains the scalar slot of the historical String.prototype identity.
See the [initial native mutations](evidence/intrinsic-manifest-v18/initial-mutation.txt).

## Resolution

The shape contract requires an absent scalar slot on each added identity.
The predecessor query returns None for String.prototype.
Using that lookup yields the required absence for RegExp.prototype, and every other ID
follows the original branch.
The original substitution is equivalent on the promised query.
Substituting Number.prototype exposes its +0 slot and fails the native checks.
The [independent probes](evidence/intrinsic-manifest-v18/adv-query.rs),
[mutation definitions](evidence/intrinsic-manifest-v18/semantic-mutants.json),
[final rulings](evidence/intrinsic-manifest-v18/classification.txt) and
[native Cargo receipt](evidence/intrinsic-manifest-v18/native-cargo-receipt.json)
identify the observable queries and the reviewed native artifacts.
