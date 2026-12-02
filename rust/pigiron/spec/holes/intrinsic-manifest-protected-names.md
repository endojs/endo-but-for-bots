---
id: intrinsic-manifest-protected-names
kind: hole
about: [INTRINSIC-GLOBALS-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest]
evidence: [spec/holes/evidence/intrinsic-manifest/before-port.json, spec/holes/evidence/intrinsic-manifest/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest/independent-verdicts.txt]
---

# Protected-name lookup accepted unlisted names

S28 and S42 survived when both protected-name lookups admitted `global` or `constructor`
in addition to the exact protection set.

## Resolution

The [independent check](evidence/intrinsic-manifest/adv-exact-lookup.rs) passed on the original
manifest and rejected the listed mutants with the designated assertion verdict under Rust 1.91.1.
The [retained check](../../gen/intrinsic-manifest/check/adv-exact-lookup.rs)
`protection_rejects_unlisted_aliases_and_proper_prefixes` applies the same assertions to both views.
