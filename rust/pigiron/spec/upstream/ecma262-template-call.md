---
id: ecma262-template-call
kind: upstream
source: ecmascript:spec.html
section: EvaluateCall
lines: 19490-19515
sha256: b4b097ab3c1c1b29eccdbdb9dc20a9f98c1b7ec7ee35dd5bdc65ac14ad517d26
affects: [LANG-PROFILE-1, AOT-LOWERING-1]
---

The ordinary Call receiver comes from the Reference. ArgumentListEvaluation precedes the
callable check. The existing proper-tail-call profile boundary still applies.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-evaluatecall)
