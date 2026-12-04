---
id: object-enumeration-manifest-compatibility
kind: decision
status: convention
affects: [INTRINSIC-OBJENUM-ID-1, INTRINSIC-OBJENUM-LIFT-1, INTRINSIC-OBJENUM-GRAPH-1, INTRINSIC-OBJENUM-OBJECT-1, INTRINSIC-OBJENUM-METHOD-1, INTRINSIC-OBJENUM-QUERY-1, INTRINSIC-OBJENUM-GLOBALS-1, INTRINSIC-OBJENUM-PROTECT-1]
sources: [upstream:ecma262-object-entries, upstream:ecma262-object-values, upstream:ecma262-object-built-in-metadata, upstream:hardenedjs]
---

# Object enumeration manifest compatibility

## Decision

Reserve a new manifest revision for the two frozen Object methods.
Keep each predecessor identity, descriptor, global recipe and protected-name result.
Both methods get canonical names so that a compatible reader can reconstruct their
identities from a checkpoint using the engine's intrinsic inventory.
Use the predecessor's ordering convention when inserting their descriptors.
The [development reservation](../registries/object-enumeration-qualification.md)
records the scope of this metadata change.

## Alternatives

Adding these methods to the existing manifest would change what a guest can observe
after reopening a checkpoint under the same profile identity.
