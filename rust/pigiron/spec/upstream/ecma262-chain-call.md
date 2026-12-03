---
id: ecma262-chain-call
kind: upstream
source: ecmascript:spec.html
section: Function calls and EvaluateCall
lines: 19456-19518
sha256: eea81e3fdb9345b3ea6224692c97a80fcc8dafdfc3976eb1ca8ad68d4a7cbdc9
affects: [CHAIN-EVALUATE-1, LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, AOT-LOWERING-1]
---

EvaluateCall derives the receiver from the Reference Record and evaluates
arguments before validating the callable.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-function-calls)
