---
id: ecma262-numeric-operator-unary-and-binary
kind: upstream
source: ecmascript:spec.html
section: Unary plus and minus, Multiplicative and Additive Operators
lines: 20206-20366
sha256: 8fcdd47cec55b1c80ca438531a3e79717fac0389ecdb86488c2e816b7903abcf
affects: [BIGINT-OPS-UNARY-1, BIGINT-OPS-BINARY-1, BIGINT-OPS-EXACT-1]
---

Unary plus uses ToNumber and unary minus uses ToNumeric.
Multiplicative and additive operations use the shared binary evaluation algorithm.
