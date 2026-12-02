---
id: intrinsic-manifest-identity-spelling
kind: hole
about: [INTRINSIC-ID-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest]
evidence: [spec/holes/evidence/intrinsic-manifest/before-port.json, spec/holes/evidence/intrinsic-manifest/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest/independent-verdicts.txt]
---

# Intrinsic lookup accepted trailing padding

S39 and S40 survived when both intrinsic lookups accepted `Map` with a trailing ASCII space or U+FEFF.
The canonical identity lookup requires an exact name.

## Resolution

The [independent check](evidence/intrinsic-manifest/adv-exact-lookup.rs) passed on the original
manifest and rejected the listed mutants with the designated assertion verdict under Rust 1.91.1.
The [retained check](../../gen/intrinsic-manifest/check/adv-exact-lookup.rs)
`intrinsic_lookup_rejects_trailing_space_and_bom` applies the same assertions to both views.
