---
id: ecma262-typed-array-set-from-array-like
kind: upstream
source: ecmascript:spec.html
section: SetTypedArrayFromArrayLike
lines: 42247-42276
sha256: 8e5a1a239482d1c63bc867ac7c49ef2fed7a206836f91b1963551a6147f02a67
affects: [TASET-LIVE-1]
---

The array-like branch captures length once, checks the fit, and performs each live Get and indexed write in order.
[ECMA-262 16th edition](https://262.ecma-international.org/16.0/#sec-settypedarrayfromarraylike)
