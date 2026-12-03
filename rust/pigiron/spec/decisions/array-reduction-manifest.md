---
id: array-reduction-manifest
kind: decision
target: rust
status: convention
affects: [INTRINSIC-ARRAY-REDUCTION-ID-1, INTRINSIC-ARRAY-REDUCTION-API-1]
sources: [upstream:ecma262-array-reduction, upstream:ecma262-string-built-in-metadata, upstream:ecma262-integrity]
---

# Keep Array reduction identities in manifest v23

## Decision

Use a successor revision for the two Array reduction callables, preserving the
ordered descriptors and canonical names of the existing manifest.
Use the inherited lock policy and exact canonical names for admitted references.
Place both descriptors after `push` and before `some` to preserve the established
order of the Array prototype's method keys.
This makes the new callables available through ordinary prototype lookup in the
profile that selects the new revision.

## Alternatives

Adding the identities to an older manifest would change its locked prototype
descriptors and which canonical references its checkpoints accept.
