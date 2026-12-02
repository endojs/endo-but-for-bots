---
id: intrinsic-manifest-symbol-spelling
kind: hole
about: [INTRINSIC-SYMBOL-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest]
evidence: [spec/holes/evidence/intrinsic-manifest/before-port.json, spec/holes/evidence/intrinsic-manifest/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest/independent-verdicts.txt]
---

# Well-known symbol lookup accepted prefixes and padding

S33 and S44 survived when both symbol lookups accepted proper prefixes such as `async`
or accepted names with a leading ASCII space.
Well-known symbol lookup requires an exact name.

## Resolution

The [independent check](evidence/intrinsic-manifest/adv-exact-lookup.rs) passed on the original
manifest and rejected the listed mutants with the designated assertion verdict under Rust 1.91.1.
The [retained check](../../gen/intrinsic-manifest/check/adv-exact-lookup.rs)
`symbol_lookup_rejects_case_variants_proper_prefixes_and_padding` applies the same assertions to both views.
