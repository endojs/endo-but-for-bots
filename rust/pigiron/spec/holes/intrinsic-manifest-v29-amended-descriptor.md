---
id: intrinsic-manifest-v29-amended-descriptor
kind: hole
about: [INTRINSIC-PROXY-QUERY-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v29]
evidence: [spec/holes/evidence/intrinsic-manifest-v29-amended/initial-mutation-classified.json, spec/holes/evidence/intrinsic-manifest-v29-amended/retained-baseline-mutation-classified.json, gen/intrinsic-manifest-v29/check/adv-amended-query-boundaries.rs, spec/holes/evidence/intrinsic-manifest-v29-amended/final-mutation.json]
---

# Exact amended manifest own-descriptor lookup

The amended suite accepted incorrect own-descriptor results from malformed UTF-16
keys and from keys that belong to a different owner.
The surviving cases cover Object, Proxy, Reflect and inherited objects.
QUERY-1 matches the complete code-unit sequence against only the requested owner.

Surviving mutations were `P249S086`, `P249S087`, `P249S088`, `P249S089`, `P249S090`,
`P249S091`, `P249S092`, `P249S093`, `P249S094`, `P249S100`, `P249S101`, `P249S102`, `P249S104`,
`P249S107`.

## Resolution

Require no own descriptor for each wrong-owner pair and malformed spelling.
The ported check is
`adv-amended-query-boundaries::descriptor_lookup_uses_exact_units_and_requested_owner`.
The final mutation record shows that this check kills all listed mutants.
