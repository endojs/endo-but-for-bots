---
id: ecma262-logical-member-assignment
kind: upstream
source: ecmascript:spec.html
section: Logical assignment early errors and evaluation
lines: 20773-20899
sha256: 7151a4bd0497f91e96d728e0635d8d952f9b6e629e02ff16359e76a81cb7bf35
affects: [CHAIN-ASSIGN-1, LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, AOT-LOWERING-1]
---

Logical assignment gets the old value before choosing between returning it
and evaluating and assigning the RHS.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-assignment-operators)
