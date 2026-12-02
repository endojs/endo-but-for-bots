---
id: intrinsic-manifest-own-key-bom
kind: hole
about: [INTRINSIC-SHAPE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest]
evidence: [spec/holes/evidence/intrinsic-manifest/before-port.json, spec/holes/evidence/intrinsic-manifest/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest/independent-verdicts.txt]
---

# Own string lookup accepted a trailing BOM

S41 survived when both own-string lookups discarded a trailing U+FEFF.
String queries must compare exact UTF-16 code units.

## Resolution

The [independent check](evidence/intrinsic-manifest/adv-exact-lookup.rs) passed on the original
manifest and rejected the listed mutants with the designated assertion verdict under Rust 1.91.1.
The [retained check](../../gen/intrinsic-manifest/check/adv-exact-lookup.rs)
`own_string_lookup_rejects_case_variants_and_bom` applies the same assertions to both views.
