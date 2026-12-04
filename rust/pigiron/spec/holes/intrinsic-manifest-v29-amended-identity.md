---
id: intrinsic-manifest-v29-amended-identity
kind: hole
about: [INTRINSIC-PROXY-QUERY-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v29]
evidence: [spec/holes/evidence/intrinsic-manifest-v29-amended/initial-mutation-classified.json, spec/holes/evidence/intrinsic-manifest-v29-amended/retained-baseline-mutation-classified.json, gen/intrinsic-manifest-v29/check/adv-amended-query-boundaries.rs, spec/holes/evidence/intrinsic-manifest-v29-amended/final-mutation.json]
---

# Exact amended manifest identity lookup

The amended suite accepted noncanonical intrinsic UTF-8 spellings.
The survivors alter the case of an individual segment, add a BOM or whitespace, or
append NUL to the inherited `Map` identity.
QUERY-1 requires canonical UTF-8 matching and preserves exact inherited answers.

Surviving mutations were `P249S077`, `P249S078`, `P249S079`, `P249S080`, `P249S081`,
`P249S082`, `P249S083`, `P249S084`, `P249S085`, `P249S106`.

## Resolution

Query the distinct spellings independently and compare each answer with lifted v28.
The ported check is
`adv-amended-query-boundaries::identity_lookup_rejects_partial_casing_and_suffix_bom`.
The final mutation record shows that this check kills all listed mutants.
