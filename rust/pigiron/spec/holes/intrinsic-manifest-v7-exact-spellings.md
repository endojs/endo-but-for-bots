---
id: intrinsic-manifest-v7-exact-spellings
kind: hole
about: [INTRINSIC-V7-ID-1, INTRINSIC-V7-SHAPE-1]
class: check-gap
status: resolved
applied: [intrinsic-manifest-v7]
found-by: adversary-checks
evidence: [spec/holes/evidence/intrinsic-manifest-v7/before-port.json, spec/holes/evidence/intrinsic-manifest-v7/semantic-mutants.json, gen/intrinsic-manifest-v7/check/adv-exact-spellings.rs, gen/intrinsic-manifest-v7/mutation.json]
---

# Exact intrinsic and own-property names

The manifest identifies an intrinsic by its exact name and an own string property
by its exact UTF-16 code units.
A trailing U+FEFF changes both lookups.
The first test suite accepted a modified implementation that stripped this character
from an intrinsic name (V7S02) and one that stripped it from an own key (V7S11).

## Resolution

The independent native probe checked the unmodified lookup functions.
Two regression tests keep the valid `Math` and `PI` controls and check the
corresponding names with U+FEFF appended.

- `adv-exact-spellings::rejects_trailing_bom_in_intrinsic_name` covers V7S02.
- `adv-exact-spellings::rejects_trailing_bom_in_own_string_key` covers V7S11.
