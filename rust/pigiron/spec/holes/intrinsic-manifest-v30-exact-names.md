---
id: intrinsic-manifest-v30-exact-names
kind: hole
about: [INTRINSIC-OBJENUM-ID-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v30]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/original-mutation.json, gen/intrinsic-manifest-v30/check/adv-exact-inputs.rs]
---

# Exact lookup of intrinsic names

S07 accepted an ASCII space after a canonical name. S08 accepted an extra
`globalThis.` prefix. Both map an absent spelling to an existing identity.

## Resolution

The accepted check `intrinsic_rejects_decorated_names` compares both misses with
positive controls for the canonical names. It passed on the original and failed
on each changed implementation.
