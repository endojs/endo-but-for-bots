---
id: ecma262-chain-evaluation
kind: upstream
source: ecmascript:spec.html
section: Optional expression and chain evaluation
lines: 19667-19772
sha256: 566623b9d2092f17c00b0988676e432558aca8e661c2b07e6cc427d17f59041e
affects: [CHAIN-EVALUATE-1, LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, AOT-LOWERING-1]
---

Nullish optional evaluation returns undefined. A live final segment can return
a Reference Record, and subsequent ordinary segments perform GetValue.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-optional-chains)
