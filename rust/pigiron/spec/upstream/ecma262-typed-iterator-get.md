---
id: ecma262-typed-iterator-get
kind: upstream
source: ecmascript:spec.html
section: TypedArrayGetElement
lines: 15118-15135
sha256: fb1b73ba1f6e149d3a1d3bf992c1313ed148b8ab7f5900894d43a88ae03eee80
affects: [LANG-BINARY-1, INTRINSIC-LIBRARY-1]
---

After the integer index test, derive the byte address from the view offset and element size.
Read the current backing data at that address.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-typedarraygetelement)
