---
id: intrinsic-manifest-v29-identity-near-misses
kind: hole
about: [INTRINSIC-PROXY-QUERY-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v29]
evidence: [spec/holes/evidence/intrinsic-manifest-v29/original-mutation.json, spec/holes/evidence/intrinsic-manifest-v29/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v29/baseline-adv-queries.rs, spec/holes/evidence/intrinsic-manifest-v29/baseline-mutation.json]
---

# Exact intrinsic lookups on inherited names

The original suite accepted a mutant that resolved `Map\0` to the inherited `Map` identity.
INTRINSIC-PROXY-QUERY-1 requires complete UTF-8 spellings and retention of inherited answers.

## Resolution

Insert NUL, BOM and whitespace at every character boundary of all 246 canonical identities.
Require every result outside the canonical inventory to miss.
The `adv-queries::adversary_intrinsic_names_reject_inserted_bytes` check passes against the v29
leaf.
The final mutation report records the rejection of `PROXY-alias-inherited-id`.
