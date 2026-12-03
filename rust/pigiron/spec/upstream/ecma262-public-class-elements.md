---
id: ecma262-public-class-elements
kind: upstream
source: ecmascript:spec.html
section: Evaluation of field definitions and static blocks
lines: 25043-25109
sha256: ccc70821f02d5107b0b2cd302751755703feee93168aae08838132795259a3fd
affects: [LANG-PROFILE-1, LANG-FUNCTIONS-1, AOT-LOWERING-1]
---

Class element evaluation retains the property key, initializer home and lexical environment.
A static block has its own function environment and its body returns undefined.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-runtime-semantics-classfielddefinitionevaluation)
