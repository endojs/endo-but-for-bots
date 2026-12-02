---
id: intrinsic-manifest-v5-identity
kind: hole
about: [INTRINSIC-V5-ID-1]
class: check-gap
status: resolved
applied: [intrinsic-manifest-v5]
found-by: adversary-checks
evidence: [spec/holes/evidence/intrinsic-manifest-v5/before-port.json, spec/holes/evidence/intrinsic-manifest-v5/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v5/independent-verdicts.txt, spec/holes/evidence/intrinsic-manifest-v5/adv-exact-metadata-queries.rs]
---

# Admission of intrinsic names

The contract requires exact UTF-8 names.
The original checks accepted V5S03, V5S05, V5S06, V5S07, V5S08, V5S15.
The [mutation definitions](evidence/intrinsic-manifest-v5/semantic-mutants.json) give
the lookup and changed result for each variant.

## Ruling

These cases change query results promised by the
[v5 manifest](../nodes/intrinsic-manifest-v5.md).
The [independent checks](evidence/intrinsic-manifest-v5/adv-exact-metadata-queries.rs)
passed against the original and failed the relevant assertions against each variant.

## Resolution

The ported test `intrinsic_names_reject_byte_variants`
passed on the original implementation and failed for every variant listed above.
The [review record](evidence/intrinsic-manifest-v5/report.md) identifies the
campaign, its two equivalent variants and the independent adjudication.
