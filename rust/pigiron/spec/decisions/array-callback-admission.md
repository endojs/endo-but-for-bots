---
id: array-callback-admission
kind: decision
target: rust
status: convention
affects: [ARRCB-VISIT-1, ARRCB-RESULT-1, ARRCB-SPECIES-1, ARRCB-DEFINE-1, ARRCB-WORK-1, ARRCB-RESTART-1, ARRCB-QUAL-1, INTRINSIC-ARRCB-ID-1, INTRINSIC-ARRCB-SHAPE-1, INTRINSIC-ARRCB-API-1]
sources: [upstream:ecma262-array-foreach, upstream:ecma262-array-map, upstream:ecma262-array-filter, upstream:ecma262-array-species-create, upstream:ecma262-array-species-getter, upstream:ecma262-integrity]
---

# Stage native Array callback traversal

## Decision

Use the [native profile 49 tuple](../registries/script-array-callback-methods.md)
and [locked manifest v21](../nodes/intrinsic-manifest-v21.md).
The existing forEach traversal supplies the common order and hole behavior.
Repair map in this tuple and add filter, some and every.
Add Array's species getter so custom construction and Array subclassing
follow the same specified result path. Species result definitions use live
own property definitions and inherited deterministic heap and failure rules.
Independently qualify native behavior before release selection.

## Alternatives

Changing map in a retained tuple would alter observed effects, scheduled work
and the meaning of saved callable references in authenticated checkpoints.
A permanently base-Array-only policy would require an ECMAScript deviation
for real Arrays with custom species, for which the admitted constructor,
symbol, accessor and own-definition mechanisms already exist.
