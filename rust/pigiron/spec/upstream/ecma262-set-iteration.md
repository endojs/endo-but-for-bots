---
id: ecma262-set-iteration
kind: upstream
source: ecmascript:spec.html
section: GetIteratorDirect through IteratorClose
lines: 7158-7358
sha256: a88296d2b9b9d2e88c466f881c6d693b141e45345ee9abdc1e0fc9dde8f57eee
affects: [language]
---

The pinned direct iterator operations specify one next Get, repeated next Calls
with IteratorResult processing and IteratorClose completion precedence.
Set composition calls the captured keys method through GetIteratorFromMethod.
It does not use the iterable protocol to obtain an iterator from its result.
[Read the primary source.](https://262.ecma-international.org/16.0/#sec-getiteratorfrommethod)
