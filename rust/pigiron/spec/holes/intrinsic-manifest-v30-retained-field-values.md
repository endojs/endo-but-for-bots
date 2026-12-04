---
id: intrinsic-manifest-v30-retained-field-values
kind: hole
about: [INTRINSIC-OBJENUM-GRAPH-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v30]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/round42-followups.json, spec/holes/evidence/intrinsic-manifest-v30/round42-field-proof.txt, gen/intrinsic-manifest-v30/check/adv-retained-field-values.rs]
---

# Retained descriptors preserve each field and reference target

R42S57 flipped enumerability while keeping descriptor keys equal.
R42S58 changed a retained reference from Array.prototype.entries to Object.entries while
treating all object-valued descriptors as equal.
Comparing retained records with the candidate’s own equality operation missed both changes.

## Resolution

The test `adv-retained-field-values::retained_descriptors_preserve_each_public_field`
projects each descriptor and its reference targets to independent comparison data.
The original passed and both mutations failed.
