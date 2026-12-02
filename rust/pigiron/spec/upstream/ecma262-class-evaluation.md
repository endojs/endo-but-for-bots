---
id: ecma262-class-evaluation
kind: upstream
source: ecmascript:spec.html
section: Class definition and declaration evaluation
lines: 25151-25344
sha256: 5d4437ca1cebff130bed14074296801fcce5d64be92d72bcad79b6e6670b5b96
affects: [LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, AOT-LOWERING-1]
---

Class evaluation establishes distinct class bindings and prototypes, gives methods their home
objects, and runs the element algorithm in source order.
Static initialization follows element collection.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-runtime-semantics-classdefinitionevaluation)
