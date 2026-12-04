---
id: ephemeron-full-width-boundaries
kind: hole
about: [EPHMARK-EPOCH-1, EPHMARK-ROOTS-1, EPHMARK-STRONG-1, EPHMARK-ACTIVATE-1, EPHMARK-COMPLETE-1, EPHMARK-RETRY-1, EPHMARK-BUDGET-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [ephemeron-mark]
evidence: [spec/holes/evidence/ephemeron-mark/full-width-faults.json, gen/ephemeron-mark/check/adv-full-width-boundaries.rs]
---

# Full-width successor ordering, grants, and snapshot bindings

Fifteen faults survived the preceding marker suite.
Five used incomplete, signed, or reversed successor comparisons.
Six converted a grant to a type with a smaller nonnegative range before comparing it to the minimum.
Four compared only half of a source or scratch snapshot identifier.

## Resolution

The independent checks in `gen/ephemeron-mark/check/adv-full-width-boundaries.rs`
exercise each boundary against the public marker contract.

- `adv-full-width-boundaries::successor_order_compares_every_unsigned_octet`
  compares identifiers above and below the bound at each byte in the root,
  edge, and incidence phases.
  It checks the result, charged work, and adapter calls, including installs on success.
  This check kills O07, O25, O28, O30, and O32.
- `adv-full-width-boundaries::large_grants_are_compared_at_their_declared_width`
  exercises independent grants at the 16-bit and 32-bit overflow boundaries
  and at the maximum unsigned 64-bit value.
  This check kills O33 through O38.
- `adv-full-width-boundaries::each_binding_compares_all_snapshot_octets`
  changes each byte of each binding independently and checks for a stale
  result with a single charged binding read.
  This check kills O39 through O42.
