---
id: intrinsic-manifest-v5-own-keys
kind: hole
about: [INTRINSIC-V5-SHAPE-1]
class: check-gap
status: resolved
applied: [intrinsic-manifest-v5]
found-by: adversary-checks
evidence: [spec/holes/evidence/intrinsic-manifest-v5/before-port.json, spec/holes/evidence/intrinsic-manifest-v5/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v5/independent-verdicts.txt, spec/holes/evidence/intrinsic-manifest-v5/adv-exact-metadata-queries.rs]
---

# String and symbol own-key lookup

Own keys compare by exact UTF-16 or symbol identity, and inherited properties return None.
The original checks accepted V5S53, V5S54, V5S55, V5S57, V5S58, V5S62.
The [mutation definitions](evidence/intrinsic-manifest-v5/semantic-mutants.json) give
the lookup and changed result for each variant.

## Ruling

These cases change query results promised by the
[v5 manifest](../nodes/intrinsic-manifest-v5.md).
The [independent checks](evidence/intrinsic-manifest-v5/adv-exact-metadata-queries.rs)
passed against the original and failed the relevant assertions against each variant.

## Resolution

The ported test `own_string_lookup_rejects_non_exact_words_and_symbol_descriptions`
passed on the original implementation and failed for every variant listed above.
The [review record](evidence/intrinsic-manifest-v5/report.md) identifies the
campaign, its two equivalent variants and the independent adjudication.
