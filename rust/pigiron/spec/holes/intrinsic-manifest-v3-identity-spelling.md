---
id: intrinsic-manifest-v3-identity-spelling
kind: hole
about: [INTRINSIC-V3-ID-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v3]
evidence: [spec/holes/evidence/intrinsic-manifest-v3/before-port.json, spec/holes/evidence/intrinsic-manifest-v3/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v3/independent-verdicts.txt]
---

# Intrinsic lookup accepted unlisted spellings

V3S04 admitted a trailing ASCII space and V3S05 admitted a leading U+FEFF.
V3S46 admitted nonempty proper prefixes such as `Ma`.
The [v3 contract](../nodes/intrinsic-manifest-v3.md) specifies that lookup compares exact UTF-8 bytes and admits only the enumerated names.

## Resolution

The [independent check](evidence/intrinsic-manifest-v3/adv-exact-lookup.rs) passed against the
original manifest and rejected the listed alternatives with assertion verdicts under Rust 1.91.1.
The [retained check](../../gen/intrinsic-manifest-v3/check/adv-exact-lookup.rs)
`intrinsic_lookup_rejects_padding_and_unlisted_prefixes` applies the same assertions.
