---
id: intrinsic-v18-protected-name-units
kind: hole
about: [INTRINSIC-V18-GLOBALS-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v18]
---

# Protected global lookup uses the complete spelling

A high-byte truncation treated a lookalike as the protected RegExp global.
See the [initial native mutations](evidence/intrinsic-manifest-v18/initial-mutation.txt).

## Resolution

A high-byte lookalike and a trailing-space query must both remain unprotected.
The [independent probes](evidence/intrinsic-manifest-v18/adv-query.rs),
[mutation definitions](evidence/intrinsic-manifest-v18/semantic-mutants.json),
[final rulings](evidence/intrinsic-manifest-v18/classification.txt) and
[native Cargo receipt](evidence/intrinsic-manifest-v18/native-cargo-receipt.json)
identify the observable queries and the reviewed native artifacts.
