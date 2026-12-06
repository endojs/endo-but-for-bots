---
id: ecma262-promise-resolve
kind: upstream
source: ecmascript:spec.html
section: PromiseResolve
lines: 49161-49180
sha256: 5098eda6c89b677c8f29cd390cb3d62851d322f0bed0263cee3b09c8114fd292
affects: [IH-RSM-JOBS-1]
---

PromiseResolve reads the constructor of a branded Promise. A matching constructor
reuses that Promise, and a throwing constructor read propagates the exception.
[Read the primary source.](https://262.ecma-international.org/16.0/#sec-promise-resolve)
