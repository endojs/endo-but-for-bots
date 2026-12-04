---
id: ecma262-weak-liveness
kind: upstream
source: ecmascript:spec.html
section: Liveness and weak-reference execution
lines: 12502-12564
sha256: 70f07b72a8e7529fc9d0248844bb8f0e7ba4b23e1028d12c3ab141f2bfeec20c
affects: [WEAK-LIVE-1, WEAK-COLLECT-1, HEAP-ROOTS-1]
---

Weak membership alone does not make a key live. The execution clause permits removing weak entries for nonlive keys.
[Read the primary source.](https://262.ecma-international.org/16.0/#sec-liveness)
