---
id: intrinsic-manifest-v3-own-key-spelling
kind: hole
about: [INTRINSIC-V3-SHAPE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v3]
evidence: [spec/holes/evidence/intrinsic-manifest-v3/before-port.json, spec/holes/evidence/intrinsic-manifest-v3/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v3/independent-verdicts.txt]
---

# Own string lookup admitted alternate keys

V3S39 discarded a trailing U+FEFF and V3S47 admitted a string one code unit short.
V3S38 exposed an own symbol descriptor through its description, such as `iterator` on `Map.prototype`.
The [v3 contract](../nodes/intrinsic-manifest-v3.md) specifies that own string lookup compares exact UTF-16 code units and searches only string keys.

## Resolution

The [independent check](evidence/intrinsic-manifest-v3/adv-exact-lookup.rs) passed against the
original manifest and rejected the listed alternatives with assertion verdicts under Rust 1.91.1.
The [retained check](../../gen/intrinsic-manifest-v3/check/adv-exact-lookup.rs)
`own_lookup_keeps_string_and_symbol_namespaces_distinct` applies the same assertions.
