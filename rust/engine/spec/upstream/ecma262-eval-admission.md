---
id: ecma262-eval-admission
kind: upstream
source: ecmascript:spec.html
section: PerformEval admission
lines: 29828-29843
sha256: f540095933590a35decbd0d72c61276a446c6a463be3277e7ecb000ee8e1dc11
affects: [IH-AOT-AUTHORITY-1]
---

PerformEval returns a non-String argument directly. String execution checks the host policy.
[Read the primary source.](https://262.ecma-international.org/16.0/#sec-performeval)
