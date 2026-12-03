---
id: intrinsic-v21-query-exactness
kind: hole
about: [INTRINSIC-ARRCB-API-1, INTRINSIC-ARRCB-ID-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v21]
---

# Exact names in the Array callback intrinsic manifest

The 18 independent native checks passed three altered lookup policies that
disagree with the frozen predecessor. A fullwidth character could resolve an
ASCII intrinsic name, or distinct UTF-16 units with equal low bytes could
resolve the same own property or reserved global.
The [per-change results](evidence/intrinsic-manifest-v21/outcomes.tsv) record
all 55 outcomes. The [review](evidence/intrinsic-manifest-v21/adjudication.md)
identifies a distinguishing query for each policy.

## Resolution

The independent witnesses preserve the positive lookup alongside each miss.
Each detects its corresponding change when run against the modified library.

The [graph check](evidence/intrinsic-manifest-v21/native-graph-check.txt) ran all
21 tests. The [post-port mutation run](evidence/intrinsic-manifest-v21/final-mutation.txt)
reported 51 killed, four invalid runs and zero survivors. The separate single-test
driver compiled all 55 changes. A final independent review confirmed that the three
shorter test names preserved their frozen test bodies and accepted the lookup witnesses.
