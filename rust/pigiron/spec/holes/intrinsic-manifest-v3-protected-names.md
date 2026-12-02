---
id: intrinsic-manifest-v3-protected-names
kind: hole
about: [INTRINSIC-V3-GLOBALS-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v3]
evidence: [spec/holes/evidence/intrinsic-manifest-v3/before-port.json, spec/holes/evidence/intrinsic-manifest-v3/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v3/independent-verdicts.txt]
---

# Protected-name lookup admitted extra names

V3S41 treated an initial global with a leading U+FEFF as protected.
V3S42 added `constructor` to the protected set.
The [v3 contract](../nodes/intrinsic-manifest-v3.md) specifies that protection compares exact UTF-16 code units against the initial globals plus `eval` and `Function`.

## Resolution

The [independent check](evidence/intrinsic-manifest-v3/adv-exact-lookup.rs) passed against the
original manifest and rejected the listed alternatives with assertion verdicts under Rust 1.91.1.
The [retained check](../../gen/intrinsic-manifest-v3/check/adv-exact-lookup.rs)
`protection_rejects_padding_and_legacy_aliases` applies the same assertions.
