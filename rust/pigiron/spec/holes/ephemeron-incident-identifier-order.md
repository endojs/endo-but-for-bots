---
id: ephemeron-incident-identifier-order
kind: hole
about: [EPHMARK-RETRY-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [ephemeron-mark]
evidence: [spec/holes/evidence/ephemeron-mark/incident-order-faults.json, gen/ephemeron-mark/check/adv-phase-boundaries.rs]
---

# Incident row order across the high bit

Ordering test fixtures with the candidate's own identifier comparison allowed a
signed-byte comparison and a comparison starting at the final byte to pass.
Both faults change which incident row can succeed a saved cursor.

## Resolution

The independent fixture fixes the ordering of two identifiers that begin with
`0x7f` and `0x80` and end in the opposite order.
It offers them as cursor and successor in both directions and checks the result,
charged work, and installation effects against unsigned lexicographic order.
The reference implementation passed and the two faulty comparisons each failed this check.
