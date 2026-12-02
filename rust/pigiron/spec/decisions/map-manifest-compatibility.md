---
id: map-manifest-compatibility
kind: decision
status: decided
affects: [INTRINSIC-V3-ID-1, INTRINSIC-V3-SHAPE-1, INTRINSIC-V3-CLOSED-1, INTRINSIC-V3-GLOBALS-1]
sources:
  - upstream:ecma262
  - upstream:ecma262-integrity
---

# Indexed Map manifest compatibility

## Decision

Use a separate v3 manifest for the Indexed Map execution profile.
Extend the v2 graph through an identity bridge and preserve the v2 artifacts and checkpoints
under their original profile.
The Map prototype's named entries method and iterator symbol property share a single canonical
function reference.
Keep the ordered property table locked and reuse the v2 well-known symbol identities,
global recipes and protected names.
Keep lookup and graph metadata independent of the VM that supplies native dispatch.

## Alternatives

- Replace the v2 Map descriptors in place, changing the behavior of already issued artifacts
  and checkpoints.
- Give the Symbol.iterator property its own canonical function, breaking observable function
  identity.
