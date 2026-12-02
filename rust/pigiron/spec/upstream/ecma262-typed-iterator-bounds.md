---
id: ecma262-typed-iterator-bounds
kind: upstream
source: ecmascript:spec.html
section: IsTypedArrayOutOfBounds
lines: 15053-15078
sha256: edcc03bedfb0bc04539976949cd90076e14d9b68bb646f8b1d3e40679ee91366
affects: [LANG-BINARY-1, UINT8ITER-CREATE-1, UINT8ITER-NEXT-1]
---

A detached buffer is always out of bounds. Otherwise check whether either byte endpoint
exceeds the witnessed extent. A zero-length view with an in-bounds offset is valid.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-istypedarrayoutofbounds)
