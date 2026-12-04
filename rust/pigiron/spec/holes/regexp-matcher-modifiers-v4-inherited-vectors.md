---
id: regexp-matcher-modifiers-v4-inherited-vectors
kind: hole
about: [regexp-matcher-modifiers-v4]
found-by: spec-author
class: clarification
status: resolved
applied: [regexp-matcher-modifiers-v4]
---

# Independent checks of programs without scope terms

The scoped matcher directed the check writer to vectors outside the dependency
Contract sections available during independent generation.

## Resolution

Vectors V34–V74 state the predecessor's 40 table rows and accompanying
exact-trace witness as direct v4 inputs and outcomes.
The contract includes the shared provider signature, and the vectors specify
the provider data exercised by their calls.
The predecessor specification remains the provenance for these vectors.
