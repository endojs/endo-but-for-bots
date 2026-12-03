---
id: intrinsic-v18-exact-id-spacing
kind: hole
about: [INTRINSIC-V18-ID-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v18]
---

# Whitespace inside canonical intrinsic names

The initial native checks accepted an implementation that collapsed interior spaces in getter identities.
See the [initial native mutations](evidence/intrinsic-manifest-v18/initial-mutation.txt).

## Resolution

The retained probe doubles or replaces the one required space and expects the query to be absent.
The [independent probes](evidence/intrinsic-manifest-v18/adv-query.rs),
[mutation definitions](evidence/intrinsic-manifest-v18/semantic-mutants.json),
[final rulings](evidence/intrinsic-manifest-v18/classification.txt) and
[native Cargo receipt](evidence/intrinsic-manifest-v18/native-cargo-receipt.json)
identify the observable queries and the reviewed native artifacts.
