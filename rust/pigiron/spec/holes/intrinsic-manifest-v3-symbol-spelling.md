---
id: intrinsic-manifest-v3-symbol-spelling
kind: hole
about: [INTRINSIC-V3-GLOBALS-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v3]
evidence: [spec/holes/evidence/intrinsic-manifest-v3/before-port.json, spec/holes/evidence/intrinsic-manifest-v3/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v3/independent-verdicts.txt]
---

# Well-known symbol lookup accepted unlisted spellings

V3S35 admitted guest descriptions such as `Symbol.iterator`.
V3S36 admitted proper prefixes and the empty string.
The [v3 contract](../nodes/intrinsic-manifest-v3.md) specifies that v3 inherits the exact case-sensitive v2 symbol lookup.

## Resolution

The [independent check](evidence/intrinsic-manifest-v3/adv-exact-lookup.rs) passed against the
original manifest and rejected the listed alternatives with assertion verdicts under Rust 1.91.1.
The [retained check](../../gen/intrinsic-manifest-v3/check/adv-exact-lookup.rs)
`well_known_symbol_lookup_rejects_unlisted_spellings` applies the same assertions.
