---
id: ecma262-chain-super-reference
kind: upstream
source: ecmascript:spec.html
section: SuperProperty evaluation and super Reference formation
lines: 19520-19592
sha256: 69720612c87d19f380e09fe19c84c3b88990283f443ddc916b286124ac564af0
affects: [CHAIN-ASSIGN-1, LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, AOT-LOWERING-1]
---

SuperProperty first obtains the effective receiver and then evaluates any
computed key before selecting the base from the lexical home.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-super-keyword)
