---
id: intrinsic-manifest-v27-protection
kind: hole
about: [INTRINSIC-OBJECT-DESCRIPTORS-GLOBALS-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v27]
evidence: [spec/holes/evidence/intrinsic-manifest-v27/original-mutation.json, spec/holes/evidence/intrinsic-manifest-v27/semantic-mutants.json, gen/intrinsic-manifest-v27/check/checks.rs, gen/intrinsic-manifest-v27/mutation.json]
---

# Single-code-unit global name protection

The original checks accepted a manifest that additionally protected the guest name `A`.
The predecessor's protected-name predicate must be preserved for every UTF-16 spelling.

## Resolution

The revised check compares all 65,536 single-code-unit names with the predecessor,
including isolated surrogates, alongside the existing multi-unit probes.
