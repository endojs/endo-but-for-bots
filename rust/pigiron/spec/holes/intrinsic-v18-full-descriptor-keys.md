---
id: intrinsic-v18-full-descriptor-keys
kind: hole
about: [INTRINSIC-V18-SHAPE-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v18]
---

# Descriptor queries inspect every UTF-16 unit

Two mutations returned a descriptor after truncating units to eight bits or dropping an embedded NUL.
See the [initial native mutations](evidence/intrinsic-manifest-v18/initial-mutation.txt).

## Resolution

The retained probe changes the high byte, inserts a NUL, and appends a space to each prototype key. Every query must be absent.
The [independent probes](evidence/intrinsic-manifest-v18/adv-query.rs),
[mutation definitions](evidence/intrinsic-manifest-v18/semantic-mutants.json),
[final rulings](evidence/intrinsic-manifest-v18/classification.txt) and
[native Cargo receipt](evidence/intrinsic-manifest-v18/native-cargo-receipt.json)
identify the observable queries and the reviewed native artifacts.
