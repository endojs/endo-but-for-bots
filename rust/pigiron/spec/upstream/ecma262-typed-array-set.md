---
id: ecma262-typed-array-set
kind: upstream
source: ecmascript:spec.html
section: %TypedArray%.prototype.set
lines: 42173-42189
sha256: 50bf98dcc9494c32b132dc5aafe12e005698be1d44040222c2237ae165463d3e
affects: [TASET-ENTRY-1, INTRINSIC-TA-SET-SHAPE-1]
---

The method checks the receiver brand before offset coercion, rejects a negative offset, selects by the source brand, and returns undefined.
[ECMA-262 16th edition](https://262.ecma-international.org/16.0/#sec-%typedarray%.prototype.set)
