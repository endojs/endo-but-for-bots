---
id: ephemeron-identity-boundaries
kind: hole
about: [EPHMARK-EPOCH-1, EPHMARK-ROOTS-1, EPHMARK-STRONG-1, EPHMARK-ACTIVATE-1, EPHMARK-COMPLETE-1, EPHMARK-RETRY-1, EPHMARK-BUDGET-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [ephemeron-mark]
evidence: [spec/holes/evidence/ephemeron-mark/identity-faults.json, spec/holes/evidence/ephemeron-mark/identity-checks.txt, gen/ephemeron-mark/check/adv-identity-boundaries.rs]
---

# Exact identity in incidence checks and atomic installs

Five faults survived the preceding 19-check suite.
N01 and N02 treated a row as incident when only half the owner or key identifier matched.
N03 skipped the distinct guard probe when the same half matched.
N07 rebuilt the snapshot identifier from its last byte before installing.
N12 replaced an all-zero snapshot identifier at installation.

## Resolution

The independent checks in `gen/ephemeron-mark/check/adv-identity-boundaries.rs`
exercise each boundary against the public marker contract.

- `adv-identity-boundaries::incidence_and_guard_deduplication_compare_all_node_octets`
  distinguishes nodes that differ in exactly one byte at every position.
  It checks rejection of a nonincident row and the required probe of a distinct guard,
  with both owner and key roles covered.
  This check kills N01, N02, and N03.
- `adv-identity-boundaries::full_width_identities_survive_every_transition`
  follows an indexed graph through all marker phases with patterned and all-zero snapshots.
  It verifies the full snapshot and update supplied to each install, the exact lookup and work
  sequence, and the final marked set.
  This check kills N07 and N12.
