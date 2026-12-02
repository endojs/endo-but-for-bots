---
id: ecma262-typed-iterator-validate
kind: upstream
source: ecmascript:spec.html
section: ValidateTypedArray
lines: 42589-42605
sha256: 17ec4b002b544c56657070df9b3274ba05571e407b0d50db9a19ad3825972897
affects: [LANG-BINARY-1, INTRINSIC-LIBRARY-1]
---

Validation requires the actual typed-array internal brand and checks bounds using a witness.
Invalid receivers and out-of-bounds typed arrays throw TypeError.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-validatetypedarray)
