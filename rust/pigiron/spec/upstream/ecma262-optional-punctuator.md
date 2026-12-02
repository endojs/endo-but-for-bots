---
id: ecma262-optional-punctuator
kind: upstream
source: ecmascript:spec.html
section: Decimal lookahead on the optional chaining punctuator
lines: 16938-16947
sha256: 42fab245393fa5dd6ccb49b2075a99b2dfa22c9ec576b0406b15bced4e534d20
affects: [LANG-PROFILE-1, AOT-LOWERING-1]
---

A decimal digit immediately after `?.` forces separate conditional and numeric tokens.
The lookahead applies throughout a Script, including a tag expression and its substitutions.
[ECMAScript 2025 punctuators](https://262.ecma-international.org/16.0/#sec-punctuators)
