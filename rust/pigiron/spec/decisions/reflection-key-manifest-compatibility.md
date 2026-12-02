---
id: reflection-key-manifest-compatibility
kind: decision
status: convention
affects: [INTRINSIC-V6-ID-1, INTRINSIC-V6-SHAPE-1, INTRINSIC-V6-CLOSED-1, INTRINSIC-V6-HOST-1, INTRINSIC-V6-GLOBALS-1]
sources: [upstream:ecma262]
---

# Reflection key manifest compatibility

## Decision

Use the established versioned manifest bridge for the profile 12 Object methods.
The closed v6 graph derives predecessor metadata from v5 using canonical identities
and uses the same metadata-only query boundary, global recipes and symbol order.
The Object constructor's two new keys follow getOwnPropertyDescriptor in ES2025
clause order. This fixes a deterministic order for these initial keys while
preserving the order of all inherited keys.

## Alternatives

- Editing v5 in place would make the new keys observable to predecessor programs
  and would admit new native calls under the predecessor work schedule.
- Rebuilding the complete graph as an independent table would duplicate unchanged
  metadata and require a separate equivalence mechanism for every predecessor row.
