---
id: array-method-manifest-compatibility
kind: decision
status: convention
affects: [INTRINSIC-V8-ID-1, INTRINSIC-V8-SHAPE-1, INTRINSIC-V8-GRAPH-1, INTRINSIC-V8-GLOBALS-1, INTRINSIC-V8-HOST-1]
sources: [upstream:ecma262, upstream:hardenedjs]
---

# Array method manifest compatibility

## Decision

Use the established immutable versioned manifest bridge for the four Array methods.
Insert the new keys in clause order among the existing respective method keys,
preserving every earlier key's relative order and the values/iterator alias.
Reuse the canonical constructors, prototypes, global recipes and native-name
encoding. The existing Realm decision governs the locked descriptors.

## Alternatives

- Extend v7 in place, making the new descriptor keys and methods visible to
  predecessor programs and admitting calls under their former schedules.
- Allocate per-compartment wrappers, changing shared intrinsic identity and
  requiring extra metadata points.
