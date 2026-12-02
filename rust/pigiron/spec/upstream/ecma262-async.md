---
id: ecma262-async
kind: upstream
source: ecmascript:spec.html
section: Async Functions Abstract Operations
lines: 50488-50582
sha256: 860a50f2b35d7011d21053393417a58fac2cf0c3749b3d58ff9ef133608d8055
affects: [LANG-ASYNC-1, AOT-RESTART-1]
---

An async body starts synchronously in its own execution context.
Await registers reactions and later resumes that context with a normal or throw completion.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-async-functions-abstract-operations)
