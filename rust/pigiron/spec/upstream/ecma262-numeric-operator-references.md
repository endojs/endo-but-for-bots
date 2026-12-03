---
id: ecma262-numeric-operator-references
kind: upstream
source: ecmascript:spec.html
section: GetValue and PutValue
lines: 4482-4543
sha256: bc4dbf6eb08513e33f02628df7c4f857967ddff742b02b172d3df65889f3ba8c
affects: [BIGINT-OPS-REFERENCE-1]
---

The property reference retains the key produced by GetValue.
PutValue reuses the same Reference, preserving the original receiver and strictness.
