---
id: ecma262-regexp-modifier-grammar
kind: upstream
source: ecmascript:spec.html
section: Scoped RegExp modifier atom productions
lines: 36448-36456
sha256: 9dc7e8093fcc1578256dbd7c0fad61012d6cf873e997226a1c7459d5ef758f4e
affects: [REMOD-SYNTAX-1]
---

An atom opener has an addition list and a colon, or an addition list, a minus,
a removal list and a colon.
Each list is a possibly empty sequence of ASCII `i`, `m`, and `s`.
Both productions enclose a disjunction and end at its closing parenthesis.
[ECMA-262 16th edition](https://262.ecma-international.org/16.0/index.html#sec-patterns)
