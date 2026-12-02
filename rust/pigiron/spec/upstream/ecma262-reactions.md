---
id: ecma262-reactions
kind: upstream
source: ecmascript:spec.html
section: PerformPromiseThen
lines: 49296-49342
sha256: 93b896044a55dcf645d097979a78f68f90a07e38e3d46fdc49862ecccadb984f
affects: [LANG-ASYNC-1, TURN-ORDER-1]
---

A pending Promise retains its reactions in order. A settled Promise schedules its selected
reaction immediately, preserving the argument and the capability when present.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-performpromisethen)
