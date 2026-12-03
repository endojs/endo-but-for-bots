---
id: ecma262-numeric-operator-coercion
kind: upstream
source: ecmascript:spec.html
section: ToPrimitive, OrdinaryToPrimitive, ToNumeric and ToNumber
lines: 5039-5153
sha256: 18b3f303301117c12b8806eaa93916b1fef0827df4dff5638d4e25432de5c47d
affects: [BIGINT-OPS-UNARY-1, BIGINT-OPS-BINARY-1, BIGINT-OPS-REFERENCE-1]
---

ToNumeric first applies ToPrimitive with number hint and preserves BigInt primitives.
ToNumber on a BigInt throws TypeError. ToPrimitive without a preferred type passes
the default hint to the exotic method.
