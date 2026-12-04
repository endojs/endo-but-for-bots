---
id: intrinsic-manifest-v29-descriptor-near-misses
kind: hole
about: [INTRINSIC-PROXY-QUERY-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v29]
evidence: [spec/holes/evidence/intrinsic-manifest-v29/original-mutation.json, spec/holes/evidence/intrinsic-manifest-v29/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v29/baseline-adv-queries.rs, spec/holes/evidence/intrinsic-manifest-v29/baseline-mutation.json]
---

# Exact own-descriptor lookups on inherited keys

The original suite accepted a mutant that resolved a BOM-prefixed `constructor` key on
objects owning `constructor`.
INTRINSIC-PROXY-QUERY-1 requires complete UTF-16 code-unit comparisons and retention of
inherited answers.

## Resolution

Insert NUL, BOM, whitespace, and lone surrogates at every boundary of every string own key.
Require a miss when the result is outside that owner’s exact own-key inventory.
The `adv-queries::adversary_retained_own_descriptors_reject_lookalikes` check passes against
the v29 leaf.
The final mutation report records the rejection of `PROXY-own-inherited-bom`.
