---
id: intrinsic-manifest-v30-exact-protection
kind: hole
about: [INTRINSIC-OBJENUM-PROTECT-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v30]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/original-mutation.json, gen/intrinsic-manifest-v30/check/adv-exact-inputs.rs]
---

# Protected names use their full UTF-16 spelling

S47 treated a leading space before `Proxy` as insignificant. S48 treated an
unpaired low surrogate following `Proxy` as insignificant. Both contradict the
predecessor protection predicate.

## Resolution

The accepted check `protection_preserves_space_and_low_surrogate` compares the
exact and decorated spellings. It passed on the original and failed on each
changed implementation.
