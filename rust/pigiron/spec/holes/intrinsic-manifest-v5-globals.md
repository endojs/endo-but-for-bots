---
id: intrinsic-manifest-v5-globals
kind: hole
about: [INTRINSIC-V5-GLOBALS-1]
class: check-gap
status: resolved
applied: [intrinsic-manifest-v5]
found-by: adversary-checks
evidence: [spec/holes/evidence/intrinsic-manifest-v5/before-port.json, spec/holes/evidence/intrinsic-manifest-v5/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v5/independent-verdicts.txt, spec/holes/evidence/intrinsic-manifest-v5/adv-exact-metadata-queries.rs]
---

# Predecessor protection and symbol lookups

The global requirement preserves the predecessor protected names and well-known symbol identities.
The original checks accepted V5S38, V5S39, V5S40, V5S41, V5S43, V5S44, V5S45, V5S46, V5S48, V5S49.
The [mutation definitions](evidence/intrinsic-manifest-v5/semantic-mutants.json) give
the lookup and changed result for each variant.

## Ruling

These cases change query results promised by the
[v5 manifest](../nodes/intrinsic-manifest-v5.md).
The [independent checks](evidence/intrinsic-manifest-v5/adv-exact-metadata-queries.rs)
passed against the original and failed the relevant assertions against each variant.

## Resolution

The ported test `protected_name_and_symbol_variants_match_v4`
passed on the original implementation and failed for every variant listed above.
The [review record](evidence/intrinsic-manifest-v5/report.md) identifies the
campaign, its two equivalent variants and the independent adjudication.
