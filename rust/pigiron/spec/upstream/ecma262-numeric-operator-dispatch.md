---
id: ecma262-numeric-operator-dispatch
kind: upstream
source: ecmascript:spec.html
section: Assignment Operators and binary dispatch
lines: 20753-20997
sha256: adb45636442a84daeaa8185f5dc0e94407483442c54ba0fee512aa424494f281
affects: [BIGINT-OPS-BINARY-1, BIGINT-OPS-EXACT-1, BIGINT-OPS-REFERENCE-1]
---

Compound assignment retains the reference and reads the left value before the right.
Ordinary binary expressions get both operands before operator conversion.
Addition can select concatenation after both default-hint conversions, and
only same-type numeric operands reach the numeric operation.
