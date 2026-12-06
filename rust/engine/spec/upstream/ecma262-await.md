---
id: ecma262-await
kind: upstream
source: ecmascript:spec.html
section: Await
lines: 50547-50581
sha256: 073990a44c4382e38237c8092b628e1cbc5bb2dc402b44babb903af42a1efbb8
affects: [IH-RSM-FRAME-1, IH-RSM-JOBS-1]
---

Await captures its async execution context and resumes it through a fulfillment or
rejection reaction. A failed PromiseResolve becomes an abrupt completion at the await.
[Read the primary source.](https://262.ecma-international.org/16.0/#await)
