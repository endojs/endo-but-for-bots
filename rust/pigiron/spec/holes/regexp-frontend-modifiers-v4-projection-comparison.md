---
id: regexp-frontend-modifiers-v4-projection-comparison
kind: hole
about: [REFSCOPE-PROJECT-1]
found-by: checker
class: clarification
status: resolved
applied: [regexp-frontend-modifiers-v4]
---

# Compare the predecessor's projected terms through its public types

The v3 frontend returns terms defined by the v3 property matcher.
The initial successor contract called for a structural comparison while its Cargo
dependency list left the predecessor term type outside the check crate's imports.

## Resolution

The [frontend contract](../nodes/regexp-frontend-modifiers-v4.md) declares the
v3 property matcher as a direct dependency for the differential checks.
The check writer can now match the term variants and compare their operands.
