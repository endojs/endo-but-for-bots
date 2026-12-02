---
id: intrinsic-manifest-v9-exact-lookups
kind: hole
about: [INTRINSIC-V9-ID-1, INTRINSIC-V9-SHAPE-1, INTRINSIC-V9-GLOBALS-1]
class: check-gap
status: resolved
applied: [intrinsic-manifest-v9]
found-by: adversary-checks
evidence: [spec/holes/evidence/intrinsic-manifest-v9/qualification.json, spec/holes/evidence/intrinsic-manifest-v9/before-port.json, spec/holes/evidence/intrinsic-manifest-v9/semantic-mutants.json, gen/intrinsic-manifest-v9/check/adv-exact-lookups.rs, gen/intrinsic-manifest-v9/mutation.json]
---

# Exact v9 lookup spellings

Fourteen modifications accepted an extra intrinsic, own key, protected name or
well-known Symbol spelling. These violate the predecessor-preserving bridge and
exact lookup contracts even though the original five checks passed.

## Resolution

The [ported native checks](../../gen/intrinsic-manifest-v9/check/adv-exact-lookups.rs)
distinguish the affected lookup functions. The intrinsic check rejects unqualified,
percent-delimited, bracketed and whitespace variants (S05–S11). The own-key
check preserves significant trailing whitespace and a zero-width joiner (S38–S39).
The symbol and protected-name check rejects the extra aliases in S32–S34 and S36–S37.
The original five public metadata checks also passed in a linked Wasm consumer
running in Chrome. Its WASI imports were fd_write, environ_get, environ_sizes_get
and proc_exit.
