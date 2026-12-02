---
id: power-manifest-compatibility
kind: decision
status: convention
affects: [INTRINSIC-V9-ID-1, INTRINSIC-V9-SHAPE-1, INTRINSIC-V9-GRAPH-1, INTRINSIC-V9-GLOBALS-1, INTRINSIC-V9-HOST-1]
sources: [upstream:ecma262, upstream:hardenedjs]
---

# Math.pow manifest compatibility

## Decision

Use the immutable versioned manifest bridge to add the shared Math.pow
identity and its frozen Math edge. Preserve all predecessor identities and
relative key orders. Insert pow in the Math clause order between min and round.
Reuse the existing canonical native name representation and Realm policy
for locked descriptors.

## Alternatives

- Add the property to v8, exposing the new native identity to predecessor images.
- Allocate separate Math.pow functions per compartment, losing the shared identity.
