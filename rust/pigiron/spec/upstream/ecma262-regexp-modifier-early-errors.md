---
id: ecma262-regexp-modifier-early-errors
kind: upstream
source: ecmascript:spec.html
section: Scoped RegExp modifier early errors
lines: 36701-36720
sha256: 2ce34e88765379d859644f7e5f2189778c5bc1cd03a3783adfa5788e5b5bec1d
affects: [REMOD-EARLY-1]
---

Each modifier list must have distinct code points.
When a minus separates the two lists, at least one list is nonempty and no
code point occurs in both lists.
[ECMA-262 16th edition](https://262.ecma-international.org/16.0/index.html#sec-patterns-static-semantics-early-errors)
