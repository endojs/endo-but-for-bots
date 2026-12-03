---
id: intrinsic-v19-exact-query-boundaries
kind: hole
about: [INTRINSIC-STRING-ID-1, INTRINSIC-STRING-SHAPE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v19]
---

# Exact queries for the v19 manifest

The independently frozen observer missed six semantic changes that widened public
queries for canonical IDs, own keys, symbols or protected names.
The [initial ledger](evidence/intrinsic-manifest-v19/initial-mutation.json)
records the surviving changes and rulings.

## Resolution

The ported assertion cases exercise record-adjacent control characters, trailing
BOM, display spellings for intrinsic IDs, qualified symbol aliases, interior NUL
in UTF-16 own keys and canonical method paths used as protected-name queries.
The evidence includes the [semantic changes](evidence/intrinsic-manifest-v19/semantic-mutants.json),
the [full run](evidence/intrinsic-manifest-v19/final-mutation.txt) and its
[serial retry](evidence/intrinsic-manifest-v19/final-mutation-serial-retry.txt),
the [equivalence rulings](evidence/intrinsic-manifest-v19/classification.txt), and
the [isolated Cargo receipt](evidence/intrinsic-manifest-v19/native-cargo-receipt.json).
